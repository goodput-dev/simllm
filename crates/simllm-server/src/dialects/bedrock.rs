//! Amazon Bedrock Runtime: Converse, ConverseStream, InvokeModel and
//! InvokeModelWithResponseStream, with AWS event-stream framing. SigV4
//! `Authorization` headers are accepted without being verified.

use axum::{
    body::Bytes,
    extract::{Path, Query, State},
    http::HeaderMap,
    response::Response,
};
use base64::Engine as _;
use futures_util::{Stream, StreamExt};
use serde_json::{json, Value};

use super::common::*;
use super::openai::{admit_simple, prepare, Q};
use crate::engine::util::count_tokens;
use crate::engine::{
    embed, events, parse_json, Dialect, Effort, Ev, Fault, Finish, GenSpec, Msg, Prepared, ToolDef,
    ToolMode, Usage,
};
use crate::state::AppState;

// ---------------------------------------------------------------------------
// AWS event-stream framing (application/vnd.amazon.eventstream)
// ---------------------------------------------------------------------------

/// Encode one event-stream message: prelude (total length, header length,
/// prelude CRC32), string headers, payload, message CRC32.
pub fn frame(headers: &[(&str, &str)], payload: &[u8]) -> Bytes {
    let mut hdr = Vec::new();
    for (k, v) in headers {
        hdr.push(k.len() as u8);
        hdr.extend_from_slice(k.as_bytes());
        hdr.push(7); // string
        hdr.extend_from_slice(&(v.len() as u16).to_be_bytes());
        hdr.extend_from_slice(v.as_bytes());
    }
    let total = 12 + hdr.len() + payload.len() + 4;
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&(total as u32).to_be_bytes());
    out.extend_from_slice(&(hdr.len() as u32).to_be_bytes());
    let prelude_crc = crc32fast::hash(&out);
    out.extend_from_slice(&prelude_crc.to_be_bytes());
    out.extend_from_slice(&hdr);
    out.extend_from_slice(payload);
    let crc = crc32fast::hash(&out);
    out.extend_from_slice(&crc.to_be_bytes());
    Bytes::from(out)
}

pub fn event_frame(event_type: &str, payload: &Value) -> Bytes {
    frame(
        &[
            (":event-type", event_type),
            (":content-type", "application/json"),
            (":message-type", "event"),
        ],
        payload.to_string().as_bytes(),
    )
}

pub fn exception_frame(exception_type: &str, message: &str) -> Bytes {
    frame(
        &[
            (":exception-type", exception_type),
            (":content-type", "application/json"),
            (":message-type", "exception"),
        ],
        json!({"message": message}).to_string().as_bytes(),
    )
}

fn err(f: Fault) -> Response {
    f.render(Dialect::Bedrock, "")
}

// ---------------------------------------------------------------------------
// Converse
// ---------------------------------------------------------------------------

fn blocks_text(blocks: &[Value]) -> (String, u32, bool, bool) {
    let mut text = String::new();
    let mut extra = 0;
    let mut cache = false;
    let mut tool_result = false;
    for bl in blocks {
        if let Some(t) = s(bl, "text") {
            text.push_str(t);
        } else if bl.get("image").is_some()
            || bl.get("document").is_some()
            || bl.get("video").is_some()
        {
            extra += 1000;
        } else if let Some(tu) = bl.get("toolUse") {
            text.push_str(&format!(
                "{} {}",
                s(tu, "name").unwrap_or(""),
                tu.get("input").cloned().unwrap_or_default()
            ));
        } else if let Some(tr) = bl.get("toolResult") {
            tool_result = true;
            for c in arr(tr, "content") {
                match (s(c, "text"), c.get("json")) {
                    (Some(t), _) => text.push_str(t),
                    (_, Some(j)) => text.push_str(&j.to_string()),
                    _ => {}
                }
            }
        } else if bl.get("cachePoint").is_some() {
            cache = true;
        }
        text.push('\n');
    }
    (text.trim_end().to_string(), extra, cache, tool_result)
}

fn converse_spec(model: &str, body: &Value) -> Result<GenSpec, Fault> {
    let msgs = body
        .get("messages")
        .and_then(Value::as_array)
        .filter(|m| !m.is_empty())
        .ok_or_else(|| {
            Fault::bad_request(
                "The messages field is required and must contain at least one message.",
            )
        })?;
    let mut spec = GenSpec::new("chat", Dialect::Bedrock, model);
    if !arr(body, "system").is_empty() {
        let (t, e, cache, _) = blocks_text(arr(body, "system"));
        spec.extra_input_tokens += e;
        let mut m = Msg::new("system", t);
        m.cache_mark = cache;
        spec.messages.push(m);
    }
    for m in msgs {
        let role = s(m, "role").unwrap_or("");
        if role != "user" && role != "assistant" {
            return Err(Fault::bad_request(format!(
                "Invalid role '{role}': expected user or assistant."
            )));
        }
        let (t, e, cache, tool_result) = blocks_text(arr(m, "content"));
        spec.extra_input_tokens += e;
        let mut msg = Msg::new(if tool_result { "tool" } else { role }, t);
        msg.cache_mark = cache;
        spec.messages.push(msg);
    }
    let inf = body.get("inferenceConfig").cloned().unwrap_or(json!({}));
    spec.max_tokens = u32_of(&inf, "maxTokens");
    spec.stop = string_list(inf.get("stopSequences"));
    if let Some(tc) = body.get("toolConfig") {
        for t in arr(tc, "tools") {
            if let Some(ts) = t.get("toolSpec") {
                spec.tools.push(ToolDef {
                    name: s(ts, "name").unwrap_or("tool").to_string(),
                    parameters: ts
                        .get("inputSchema")
                        .and_then(|i| i.get("json"))
                        .cloned()
                        .unwrap_or(json!({})),
                });
            }
        }
        if let Some(choice) = tc.get("toolChoice") {
            spec.tool_mode = if choice.get("any").is_some() {
                ToolMode::Required
            } else if let Some(t) = choice.get("tool") {
                ToolMode::Named(s(t, "name").unwrap_or("").to_string())
            } else {
                ToolMode::Auto
            };
        }
    }
    spec.extra_input_tokens += spec
        .tools
        .iter()
        .map(|t| count_tokens(&t.parameters.to_string()) + 8)
        .sum::<u32>();
    if let Some(extra) = body.get("additionalModelRequestFields") {
        if let Some(th) = extra.get("thinking").or(extra.get("reasoning_config")) {
            if s(th, "type") == Some("enabled") {
                spec.reasoning = Some(Effort::Medium);
                spec.reasoning_budget = u32_of(th, "budget_tokens");
            }
        }
    }
    Ok(spec)
}

fn stop_reason(p: &Prepared) -> &'static str {
    match p.choices[0].finish {
        Finish::Stop => "end_turn",
        Finish::Length => "max_tokens",
        Finish::ToolCalls => "tool_use",
        Finish::StopSequence => "stop_sequence",
    }
}

fn usage_json(p: &Prepared, output: u32) -> Value {
    let u = p.usage();
    let mut v = json!({"inputTokens": u.input.saturating_sub(u.cached + u.cache_write), "outputTokens": output,
        "totalTokens": u.input + output});
    if u.cached > 0 || u.cache_write > 0 {
        v["cacheReadInputTokens"] = json!(u.cached);
        v["cacheWriteInputTokens"] = json!(u.cache_write);
    }
    v
}

fn tool_use_id(id: &str) -> String {
    format!("tooluse_{}", id.trim_start_matches("call_"))
}

pub async fn converse(
    State(state): State<AppState>,
    Path(model): Path<String>,
    headers: HeaderMap,
    Query(q): Q,
    body: Bytes,
) -> Response {
    converse_impl(
        state,
        Ctx::new(Dialect::Bedrock, headers, q).with_model(&model),
        model,
        body,
        false,
    )
    .await
}

pub async fn converse_stream(
    State(state): State<AppState>,
    Path(model): Path<String>,
    headers: HeaderMap,
    Query(q): Q,
    body: Bytes,
) -> Response {
    converse_impl(
        state,
        Ctx::new(Dialect::Bedrock, headers, q).with_model(&model),
        model,
        body,
        true,
    )
    .await
}

async fn converse_impl(
    state: AppState,
    ctx: Ctx,
    model: String,
    body: Bytes,
    stream: bool,
) -> Response {
    let body = match parse_json(Dialect::Bedrock, &body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let mut spec = match converse_spec(&model, &body) {
        Ok(s) => s,
        Err(f) => return err(f),
    };
    spec.stream = stream;
    let mut p = match prepare(&state, &ctx, spec).await {
        Ok(p) => p,
        Err(r) => return r,
    };
    if !stream {
        p.wait_generation().await;
        let c = &p.choices[0];
        let mut content = Vec::new();
        if !c.reasoning.is_empty() {
            content.push(json!({"reasoningContent": {"reasoningText": {"text": c.reasoning_string(), "signature": "simllm"}}}));
        }
        if let Some(r) = &c.refusal {
            content.push(json!({"text": r}));
        } else if !c.text.is_empty() || c.tool_calls.is_empty() {
            content.push(json!({"text": c.text_string()}));
        }
        for t in &c.tool_calls {
            content.push(json!({"toolUse": {"toolUseId": tool_use_id(&t.id), "name": t.name, "input": t.args_value()}}));
        }
        let latency = p.adm.tracker.start.elapsed().as_millis() as u64;
        let out = json!({
            "output": {"message": {"role": "assistant", "content": content}},
            "stopReason": stop_reason(&p),
            "usage": usage_json(&p, p.usage().completion()),
            "metrics": {"latencyMs": latency},
        });
        let u = p.usage();
        p.complete(u, false);
        let mut r = json(out);
        p.decorate(&mut r);
        return r;
    }
    let mut hdr = Response::new(axum::body::Body::empty());
    p.decorate(&mut hdr);
    let mut r = bytes_stream(converse_events(p), "application/vnd.amazon.eventstream");
    copy_headers(&hdr, &mut r);
    r
}

fn converse_events(p: Prepared) -> impl Stream<Item = Bytes> + Send {
    async_stream::stream! {
        let mut p = p;
        yield event_frame("messageStart", &json!({"role": "assistant"}));
        let mut index: i64 = -1;
        let mut open: Option<&'static str> = None;
        let mut emitted = 0usize;
        let mut buf: Vec<Bytes> = Vec::new();
        macro_rules! close {
            () => {
                if let Some(kind) = open.take() {
                    if kind == "reasoning" {
                        buf.push(event_frame("contentBlockDelta", &json!({"contentBlockIndex": index, "delta": {"reasoningContent": {"signature": "simllm"}}})));
                    }
                    buf.push(event_frame("contentBlockStop", &json!({"contentBlockIndex": index})));
                }
            };
        }
        if let Some(r) = p.choices[0].refusal.clone() {
            index += 1;
            open = Some("text");
            buf.push(event_frame("contentBlockDelta", &json!({"contentBlockIndex": index, "delta": {"text": r}})));
        }
        for b in buf.drain(..) { yield b; }
        let mut evs = std::pin::pin!(events(&p, 0));
        while let Some(ev) = evs.next().await {
            match ev {
                Ev::Reasoning(t) => {
                    if open != Some("reasoning") {
                        close!();
                        index += 1;
                        open = Some("reasoning");
                    }
                    buf.push(event_frame("contentBlockDelta", &json!({"contentBlockIndex": index, "delta": {"reasoningContent": {"text": t}}})));
                }
                Ev::Text { token, .. } => {
                    if open != Some("text") {
                        close!();
                        index += 1;
                        open = Some("text");
                    }
                    emitted += 1;
                    buf.push(event_frame("contentBlockDelta", &json!({"contentBlockIndex": index, "delta": {"text": token}})));
                }
                Ev::ToolStart { id, name, .. } => {
                    close!();
                    index += 1;
                    open = Some("tool");
                    buf.push(event_frame("contentBlockStart", &json!({"contentBlockIndex": index, "start": {"toolUse": {"toolUseId": tool_use_id(&id), "name": name}}})));
                }
                Ev::ToolArgs { delta, .. } => {
                    buf.push(event_frame("contentBlockDelta", &json!({"contentBlockIndex": index, "delta": {"toolUse": {"input": delta}}})));
                }
                Ev::ToolEnd { .. } => {}
            }
            for b in buf.drain(..) { yield b; }
        }
        if p.choices[0].abort_after.is_some() {
            yield exception_frame("modelStreamErrorException", "The model stream was interrupted.");
            let u = p.usage_emitted(emitted);
            p.complete(u, true);
            return;
        }
        if open.is_none() && index < 0 {
            index += 1;
            open = Some("text");
            buf.push(event_frame("contentBlockDelta", &json!({"contentBlockIndex": index, "delta": {"text": ""}})));
        }
        close!();
        let u = p.usage();
        buf.push(event_frame("messageStop", &json!({"stopReason": stop_reason(&p)})));
        let latency = p.adm.tracker.start.elapsed().as_millis() as u64;
        buf.push(event_frame("metadata", &json!({"usage": usage_json(&p, u.completion()), "metrics": {"latencyMs": latency}})));
        for b in buf.drain(..) { yield b; }
        p.complete(u, false);
    }
}

// ---------------------------------------------------------------------------
// InvokeModel
// ---------------------------------------------------------------------------

pub async fn invoke(
    State(state): State<AppState>,
    Path(model): Path<String>,
    headers: HeaderMap,
    Query(q): Q,
    body: Bytes,
) -> Response {
    invoke_impl(
        state,
        Ctx::new(Dialect::Bedrock, headers, q).with_model(&model),
        model,
        body,
        false,
    )
    .await
}

pub async fn invoke_stream(
    State(state): State<AppState>,
    Path(model): Path<String>,
    headers: HeaderMap,
    Query(q): Q,
    body: Bytes,
) -> Response {
    invoke_impl(
        state,
        Ctx::new(Dialect::Bedrock, headers, q).with_model(&model),
        model,
        body,
        true,
    )
    .await
}

fn chunk_frame(v: &Value) -> Bytes {
    let b64 = base64::engine::general_purpose::STANDARD.encode(v.to_string());
    event_frame("chunk", &json!({"bytes": b64}))
}

async fn invoke_impl(
    state: AppState,
    ctx: Ctx,
    model: String,
    raw: Bytes,
    stream: bool,
) -> Response {
    let body = match parse_json(Dialect::Bedrock, &raw) {
        Ok(b) => b,
        Err(r) => return r,
    };
    // Anthropic Messages body
    if body.get("messages").is_some() && body.get("anthropic_version").is_some() {
        let mut v = body.clone();
        v["stream"] = json!(stream);
        let (mut p, id) =
            match super::anthropic::prepare_messages(&state, &ctx, &Bytes::from(v.to_string()))
                .await
            {
                Ok(x) => x,
                Err(r) => return r,
            };
        if !stream {
            p.wait_generation().await;
            let out = super::anthropic::message_json(&p, &id);
            let u = p.usage();
            p.complete(u, false);
            let mut r = json(out);
            p.decorate(&mut r);
            set_header(
                &mut r,
                "x-amzn-bedrock-input-token-count",
                &u.input.to_string(),
            );
            set_header(
                &mut r,
                "x-amzn-bedrock-output-token-count",
                &u.completion().to_string(),
            );
            return r;
        }
        let mut hdr = Response::new(axum::body::Body::empty());
        p.decorate(&mut hdr);
        let input = p.usage().input;
        let start = p.adm.tracker.start;
        let ttft = p.ttft_ms;
        let frames = super::anthropic::event_stream(p, id).map(move |(name, mut v)| {
            if name == "message_stop" {
                v["amazon-bedrock-invocationMetrics"] = json!({
                    "inputTokenCount": input,
                    "invocationLatency": start.elapsed().as_millis() as u64,
                    "firstByteLatency": ttft as u64,
                });
            }
            if name == "error" {
                return exception_frame(
                    "modelStreamErrorException",
                    "The model stream was interrupted.",
                );
            }
            chunk_frame(&v)
        });
        let mut r = bytes_stream(frames, "application/vnd.amazon.eventstream");
        copy_headers(&hdr, &mut r);
        return r;
    }
    // Embeddings: Titan (`inputText`) and Cohere (`texts`)
    if body.get("inputText").is_some() || body.get("texts").is_some() {
        if stream {
            return err(Fault::bad_request(
                "Embedding models do not support response streaming.",
            ));
        }
        let titan = body.get("inputText").is_some();
        let texts: Vec<String> = if titan {
            vec![s(&body, "inputText").unwrap_or("").to_string()]
        } else {
            arr(&body, "texts")
                .iter()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect()
        };
        let tokens: u32 = texts.iter().map(|t| count_tokens(t)).sum();
        let mut adm =
            match admit_simple(&state, &ctx, "embeddings", &model, tokens, &texts.concat()).await {
                Ok(a) => a,
                Err(r) => return r,
            };
        let dims = u32_of(&body, "dimensions")
            .or(adm.profile.embedding_dimensions)
            .unwrap_or(1024) as usize;
        adm.tracker.complete(
            Usage {
                input: tokens,
                ..Default::default()
            },
            false,
        );
        let out = if titan {
            json!({"embedding": embed::embed(&texts[0], dims), "inputTextTokenCount": tokens})
        } else {
            json!({"id": adm.request_id, "embeddings": texts.iter().map(|t| embed::embed(t, dims)).collect::<Vec<_>>(),
                "texts": texts, "response_type": "embeddings_floats"})
        };
        let mut r = json(out);
        adm.decorate(&mut r);
        return r;
    }
    // Plain prompt models (Llama, Mistral, Titan Text): Llama response shape.
    if let Some(prompt) = s(&body, "prompt") {
        let mut spec = GenSpec::new("text_completion", Dialect::Bedrock, model.clone());
        spec.raw_prompt = Some(prompt.to_string());
        spec.max_tokens = u32_of(&body, "max_gen_len").or(u32_of(&body, "max_tokens"));
        spec.stream = stream;
        let mut p = match prepare(&state, &ctx, spec).await {
            Ok(p) => p,
            Err(r) => return r,
        };
        let reason = |p: &Prepared| {
            if p.choices[0].finish == Finish::Length {
                "length"
            } else {
                "stop"
            }
        };
        if !stream {
            p.wait_generation().await;
            let u = p.usage();
            let out = json!({"generation": p.choices[0].text_string(), "prompt_token_count": u.input,
                "generation_token_count": u.output, "stop_reason": reason(&p)});
            p.complete(u, false);
            let mut r = json(out);
            p.decorate(&mut r);
            return r;
        }
        let mut hdr = Response::new(axum::body::Body::empty());
        p.decorate(&mut hdr);
        let frames = async_stream::stream! {
            let mut p = p;
            let mut n = 0u32;
            let mut evs = std::pin::pin!(events(&p, 0));
            while let Some(ev) = evs.next().await {
                if let Ev::Text { token, .. } = ev {
                    n += 1;
                    yield chunk_frame(&json!({"generation": token, "prompt_token_count": null, "generation_token_count": n, "stop_reason": null}));
                }
            }
            let u = p.usage();
            yield chunk_frame(&json!({"generation": "", "prompt_token_count": u.input, "generation_token_count": n, "stop_reason": reason(&p)}));
            p.complete(u, p.choices[0].abort_after.is_some());
        };
        let mut r = bytes_stream(frames, "application/vnd.amazon.eventstream");
        copy_headers(&hdr, &mut r);
        return r;
    }
    err(Fault::bad_request(
        "Malformed input request: simllm's InvokeModel accepts Anthropic Messages, Titan/Cohere embedding and prompt-style (Llama) bodies.",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_layout_and_crcs() {
        let f = frame(&[(":event-type", "chunk")], b"{}");
        let total = u32::from_be_bytes(f[0..4].try_into().unwrap()) as usize;
        let hlen = u32::from_be_bytes(f[4..8].try_into().unwrap()) as usize;
        assert_eq!(total, f.len());
        assert_eq!(hlen, 1 + 11 + 1 + 2 + 5);
        assert_eq!(
            u32::from_be_bytes(f[8..12].try_into().unwrap()),
            crc32fast::hash(&f[..8])
        );
        assert_eq!(
            u32::from_be_bytes(f[total - 4..].try_into().unwrap()),
            crc32fast::hash(&f[..total - 4])
        );
        assert_eq!(&f[12 + hlen..total - 4], b"{}");
    }
}
