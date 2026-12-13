//! Cohere: Chat v2 (`/v2/chat`, streaming SSE events), Chat v1 (`/v1/chat`,
//! NDJSON streaming) and Embed (`/v1/embed`, `/v2/embed`). Rerank lives in
//! `rerank.rs`.

use axum::{
    body::Bytes,
    extract::{Query, State},
    http::HeaderMap,
    response::Response,
};
use futures_util::StreamExt;
use serde_json::{json, Value};

use super::common::*;
use super::openai::{admit_simple, prepare, Q};
use crate::engine::util::count_tokens;
use crate::engine::{
    embed, events, parse_json, Dialect, Ev, Fault, Finish, Format, GenSpec, Msg, Prepared, ToolDef,
    ToolMode, Usage,
};
use crate::state::AppState;

fn content_text(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|p| s(p, "text").or_else(|| p.get("document").and_then(|d| s(d, "text"))))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn finish(f: Finish) -> &'static str {
    match f {
        Finish::Stop => "COMPLETE",
        Finish::Length => "MAX_TOKENS",
        Finish::ToolCalls => "TOOL_CALL",
        Finish::StopSequence => "STOP_SEQUENCE",
    }
}

fn usage(p: &Prepared, output: u32) -> Value {
    let u = p.usage();
    json!({
        "billed_units": {"input_tokens": u.input, "output_tokens": output},
        "tokens": {"input_tokens": u.input + 7, "output_tokens": output + 2},
        "cached_tokens": u.cached,
    })
}

fn v2_spec(model: String, body: &Value) -> Result<GenSpec, Fault> {
    let msgs = body
        .get("messages")
        .and_then(Value::as_array)
        .filter(|m| !m.is_empty())
        .ok_or_else(|| {
            Fault::bad_request("invalid request: messages is required and must not be empty")
        })?;
    let mut spec = GenSpec::new("chat", Dialect::Cohere, model);
    for m in msgs {
        let role = s(m, "role").unwrap_or("user");
        let mut text = content_text(m.get("content"));
        for tc in arr(m, "tool_calls") {
            if let Some(f) = tc.get("function") {
                text.push_str(&format!(
                    " {} {}",
                    s(f, "name").unwrap_or(""),
                    s(f, "arguments").unwrap_or("")
                ));
            }
        }
        spec.messages.push(Msg::new(role, text));
    }
    spec.max_tokens = u32_of(body, "max_tokens");
    spec.seed = body.get("seed").and_then(Value::as_u64);
    spec.stop = string_list(body.get("stop_sequences"));
    spec.stream = b(body, "stream").unwrap_or(false);
    for t in arr(body, "tools") {
        if let Some(f) = t.get("function") {
            spec.tools.push(ToolDef {
                name: s(f, "name").unwrap_or("tool").to_string(),
                parameters: f.get("parameters").cloned().unwrap_or(json!({})),
            });
        }
    }
    spec.extra_input_tokens += spec
        .tools
        .iter()
        .map(|t| count_tokens(&t.parameters.to_string()) + 8)
        .sum::<u32>();
    spec.tool_mode = match s(body, "tool_choice") {
        Some("REQUIRED") => ToolMode::Required,
        Some("NONE") => ToolMode::None,
        _ => ToolMode::Auto,
    };
    if let Some(rf) = body.get("response_format") {
        if s(rf, "type") == Some("json_object") {
            spec.format = match rf.get("json_schema").or(rf.get("schema")) {
                Some(sc) => Format::JsonSchema(sc.clone()),
                None => Format::JsonObject,
            };
        }
    }
    if b(body, "logprobs").unwrap_or(false) {
        spec.logprobs = Some(0);
    }
    Ok(spec)
}

fn tool_plan(p: &Prepared) -> String {
    let names: Vec<&str> = p.choices[0]
        .tool_calls
        .iter()
        .map(|t| t.name.as_str())
        .collect();
    format!("I will call {} to answer this.", names.join(" and "))
}

pub async fn chat_v2(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Q,
    body: Bytes,
) -> Response {
    let ctx = Ctx::new(Dialect::Cohere, headers, q);
    let body = match parse_json(Dialect::Cohere, &body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let Some(model) = ctx.model(&body) else {
        return Fault::bad_request("invalid request: model is required")
            .render(Dialect::Cohere, "");
    };
    let spec = match v2_spec(model, &body) {
        Ok(s) => s,
        Err(f) => return f.render(Dialect::Cohere, ""),
    };
    let mut p = match prepare(&state, &ctx, spec).await {
        Ok(p) => p,
        Err(r) => return r,
    };
    let id = p.adm.request_id.clone();
    if !p.spec.stream {
        p.wait_generation().await;
        let c = &p.choices[0];
        let mut message = json!({"role": "assistant"});
        if let Some(r) = &c.refusal {
            message["content"] = json!([{"type": "text", "text": r}]);
        } else if !c.text.is_empty() || c.tool_calls.is_empty() {
            message["content"] = json!([{"type": "text", "text": c.text_string()}]);
        }
        if !c.tool_calls.is_empty() {
            message["tool_plan"] = json!(tool_plan(&p));
            message["tool_calls"] = c
                .tool_calls
                .iter()
                .map(|t| json!({"id": t.id, "type": "function", "function": {"name": t.name, "arguments": t.arguments}}))
                .collect();
        }
        let mut out = json!({"id": id, "finish_reason": finish(c.finish), "message": message, "usage": usage(&p, p.usage().completion())});
        if let Some(lps) = &c.logprobs {
            out["logprobs"] = lps
                .iter()
                .map(|l| json!({"token_ids": [crate::engine::util::hash_str(&l.token) % 100_000], "text": l.token, "logprobs": [l.logprob]}))
                .collect();
        }
        let u = p.usage();
        p.complete(u, false);
        let mut r = json(out);
        p.decorate(&mut r);
        return r;
    }
    let mut hdr = Response::new(axum::body::Body::empty());
    p.decorate(&mut hdr);
    let stream = async_stream::stream! {
        let mut p = p;
        let mut buf: Vec<(&'static str, Value)> = Vec::new();
        buf.push(("message-start", json!({"id": id, "type": "message-start", "delta": {"message": {"role": "assistant", "content": [], "tool_plan": "", "tool_calls": [], "citations": []}}})));
        let mut open_text = false;
        let mut emitted = 0usize;
        if !p.choices[0].tool_calls.is_empty() {
            buf.push(("tool-plan-delta", json!({"type": "tool-plan-delta", "delta": {"message": {"tool_plan": tool_plan(&p)}}})));
        }
        if let Some(r) = p.choices[0].refusal.clone() {
            buf.push(("content-start", json!({"type": "content-start", "index": 0, "delta": {"message": {"content": {"type": "text", "text": ""}}}})));
            buf.push(("content-delta", json!({"type": "content-delta", "index": 0, "delta": {"message": {"content": {"text": r}}}})));
            open_text = true;
        }
        for e in buf.drain(..) { yield e; }
        let mut evs = std::pin::pin!(events(&p, 0));
        while let Some(ev) = evs.next().await {
            match ev {
                Ev::Text { token, logprob, .. } => {
                    if !open_text {
                        open_text = true;
                        buf.push(("content-start", json!({"type": "content-start", "index": 0, "delta": {"message": {"content": {"type": "text", "text": ""}}}})));
                    }
                    emitted += 1;
                    let mut d = json!({"type": "content-delta", "index": 0, "delta": {"message": {"content": {"text": token}}}});
                    if let Some(l) = logprob {
                        d["logprobs"] = json!({"token_ids": [crate::engine::util::hash_str(&l.token) % 100_000], "text": l.token, "logprobs": [l.logprob]});
                    }
                    buf.push(("content-delta", d));
                }
                Ev::ToolStart { index, id, name } => {
                    buf.push(("tool-call-start", json!({"type": "tool-call-start", "index": index, "delta": {"message": {"tool_calls": {"id": id, "type": "function", "function": {"name": name, "arguments": ""}}}}})));
                }
                Ev::ToolArgs { index, delta } => {
                    buf.push(("tool-call-delta", json!({"type": "tool-call-delta", "index": index, "delta": {"message": {"tool_calls": {"function": {"arguments": delta}}}}})));
                }
                Ev::ToolEnd { index } => buf.push(("tool-call-end", json!({"type": "tool-call-end", "index": index}))),
                Ev::Reasoning(_) => {}
            }
            for e in buf.drain(..) { yield e; }
        }
        if p.choices[0].abort_after.is_some() {
            let u = p.usage_emitted(emitted);
            p.complete(u, true);
            return;
        }
        if open_text {
            yield ("content-end", json!({"type": "content-end", "index": 0}));
        }
        let u = p.usage();
        yield ("message-end", json!({"type": "message-end", "id": id, "delta": {"finish_reason": finish(p.choices[0].finish), "usage": usage(&p, u.completion())}}));
        p.complete(u, false);
    };
    let mut r = sse(stream.map(|(name, v)| event(Some(name), &v)));
    copy_headers(&hdr, &mut r);
    r
}

/// Cohere Chat v1: `message` + `chat_history` + `preamble`; streams NDJSON.
pub async fn chat_v1(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Q,
    body: Bytes,
) -> Response {
    let ctx = Ctx::new(Dialect::Cohere, headers, q);
    let body = match parse_json(Dialect::Cohere, &body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let Some(message) = s(&body, "message") else {
        return Fault::bad_request("invalid request: message must be a non-empty string")
            .render(Dialect::Cohere, "");
    };
    let model = ctx.model(&body).unwrap_or_else(|| "command-r-plus".into());
    let mut spec = GenSpec::new("chat", Dialect::Cohere, model);
    if let Some(pre) = s(&body, "preamble") {
        spec.messages.push(Msg::new("system", pre));
    }
    for h in arr(&body, "chat_history") {
        let role = match s(h, "role") {
            Some("CHATBOT") => "assistant",
            Some("SYSTEM") => "system",
            _ => "user",
        };
        spec.messages
            .push(Msg::new(role, s(h, "message").unwrap_or("")));
    }
    spec.messages.push(Msg::new("user", message));
    spec.max_tokens = u32_of(&body, "max_tokens");
    spec.seed = body.get("seed").and_then(Value::as_u64);
    spec.stop = string_list(body.get("stop_sequences"));
    spec.stream = b(&body, "stream").unwrap_or(false);
    let mut p = match prepare(&state, &ctx, spec).await {
        Ok(p) => p,
        Err(r) => return r,
    };
    let gen_id = p.adm.request_id.clone();
    let history: Vec<Value> = arr(&body, "chat_history").to_vec();
    let message = message.to_string();
    let full = move |p: &Prepared, text: String| v1_response(p, text, &history, &message);
    if !p.spec.stream {
        p.wait_generation().await;
        let text = p.choices[0]
            .refusal
            .clone()
            .unwrap_or_else(|| p.choices[0].text_string());
        let out = full(&p, text);
        let u = p.usage();
        p.complete(u, false);
        let mut r = json(out);
        p.decorate(&mut r);
        return r;
    }
    let mut hdr = Response::new(axum::body::Body::empty());
    p.decorate(&mut hdr);
    let lines = async_stream::stream! {
        let mut p = p;
        yield json!({"is_finished": false, "event_type": "stream-start", "generation_id": gen_id.clone()});
        let mut text = String::new();
        let mut evs = std::pin::pin!(events(&p, 0));
        while let Some(ev) = evs.next().await {
            if let Ev::Text { token, .. } = ev {
                text.push_str(&token);
                yield json!({"is_finished": false, "event_type": "text-generation", "text": token});
            }
        }
        let aborted = p.choices[0].abort_after.is_some();
        let u = p.usage();
        if !aborted {
            yield json!({"is_finished": true, "event_type": "stream-end", "finish_reason": finish(p.choices[0].finish), "response": full(&p, text)});
        }
        p.complete(u, aborted);
    };
    let mut r = ndjson(lines, "application/stream+json");
    copy_headers(&hdr, &mut r);
    r
}

fn v1_response(p: &Prepared, text: String, history: &[Value], message: &str) -> Value {
    let mut history = history.to_vec();
    history.push(json!({"role": "USER", "message": message}));
    history.push(json!({"role": "CHATBOT", "message": text}));
    let out = p.usage().completion();
    json!({"response_id": p.adm.request_id, "text": text, "generation_id": p.adm.request_id, "chat_history": history,
        "finish_reason": finish(p.choices[0].finish),
        "meta": {"api_version": {"version": "1"}, "billed_units": {"input_tokens": p.usage().input, "output_tokens": out},
            "tokens": {"input_tokens": p.usage().input, "output_tokens": out}}})
}

async fn embed_impl(state: AppState, ctx: Ctx, body: Bytes, v2: bool) -> Response {
    let body = match parse_json(Dialect::Cohere, &body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let texts: Vec<String> = if let Some(a) = body.get("texts").and_then(Value::as_array) {
        a.iter()
            .filter_map(Value::as_str)
            .map(String::from)
            .collect()
    } else {
        arr(&body, "inputs")
            .iter()
            .map(|i| content_text(i.get("content")))
            .collect()
    };
    if texts.is_empty() {
        return Fault::bad_request("invalid request: texts must not be empty")
            .render(Dialect::Cohere, "");
    }
    let model = ctx
        .model(&body)
        .unwrap_or_else(|| "embed-english-v3.0".into());
    let tokens: u32 = texts.iter().map(|t| count_tokens(t)).sum();
    let mut adm =
        match admit_simple(&state, &ctx, "embeddings", &model, tokens, &texts.concat()).await {
            Ok(a) => a,
            Err(r) => return r,
        };
    let dims = u32_of(&body, "output_dimension")
        .or(adm.profile.embedding_dimensions)
        .unwrap_or(1024) as usize;
    let vecs: Vec<Vec<f32>> = texts.iter().map(|t| embed::embed(t, dims)).collect();
    let types: Vec<String> = arr(&body, "embedding_types")
        .iter()
        .filter_map(Value::as_str)
        .map(String::from)
        .collect();
    let meta = json!({"api_version": {"version": if v2 { "2" } else { "1" }}, "billed_units": {"input_tokens": tokens}});
    let out = if v2 || !types.is_empty() {
        let mut by_type = serde_json::Map::new();
        let types = if types.is_empty() {
            vec!["float".to_string()]
        } else {
            types
        };
        for t in &types {
            let v: Vec<Value> = vecs
                .iter()
                .map(|v| match t.as_str() {
                    "int8" => json!(v
                        .iter()
                        .map(|x| (x * 127.0).round() as i8)
                        .collect::<Vec<_>>()),
                    "uint8" => json!(v
                        .iter()
                        .map(|x| ((x + 1.0) * 127.5).round() as u8)
                        .collect::<Vec<_>>()),
                    "binary" | "ubinary" => json!(v
                        .chunks(8)
                        .map(|c| c
                            .iter()
                            .enumerate()
                            .fold(0u8, |a, (i, x)| a | (((*x > 0.0) as u8) << (7 - i))))
                        .collect::<Vec<_>>()),
                    _ => json!(v),
                })
                .collect();
            by_type.insert(t.clone(), Value::Array(v));
        }
        json!({"id": adm.request_id, "embeddings": by_type, "texts": texts, "meta": meta, "response_type": "embeddings_by_type"})
    } else {
        json!({"id": adm.request_id, "embeddings": vecs, "texts": texts, "meta": meta, "response_type": "embeddings_floats"})
    };
    adm.tracker.complete(
        Usage {
            input: tokens,
            ..Default::default()
        },
        false,
    );
    let mut r = json(out);
    adm.decorate(&mut r);
    r
}

pub async fn embed_v1(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Q,
    body: Bytes,
) -> Response {
    embed_impl(state, Ctx::new(Dialect::Cohere, headers, q), body, false).await
}

pub async fn embed_v2(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Q,
    body: Bytes,
) -> Response {
    embed_impl(state, Ctx::new(Dialect::Cohere, headers, q), body, true).await
}
