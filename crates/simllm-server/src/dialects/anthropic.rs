//! Anthropic Messages API: `/v1/messages` (streaming and not), tool use,
//! extended thinking, prompt caching and `/v1/messages/count_tokens`. The same
//! bodies are served for Vertex AI `rawPredict` and Bedrock `invoke`.

use axum::{
    body::Bytes,
    extract::{Query, State},
    http::HeaderMap,
    response::Response,
};
use futures_util::{Stream, StreamExt};
use serde_json::{json, Value};

use super::common::*;
use super::openai::{prepare, Q};
use crate::engine::util::{count_tokens, hash_str};
use crate::engine::{
    count_messages, events, parse_json, Dialect, Effort, Ev, Fault, Finish, Format, GenSpec, Msg,
    Prepared, ToolDef, ToolMode,
};
use crate::state::AppState;

fn has_cache_control(v: &Value) -> bool {
    v.get("cache_control").is_some()
}

/// Text of Anthropic content (string or blocks) plus image cost and cache mark.
fn content_text(v: Option<&Value>) -> (String, u32, bool, bool) {
    match v {
        Some(Value::String(s)) => (s.clone(), 0, false, false),
        Some(Value::Array(blocks)) => {
            let mut text = String::new();
            let mut extra = 0;
            let mut mark = false;
            let mut all_tool_results = !blocks.is_empty();
            for bl in blocks {
                mark |= has_cache_control(bl);
                let ty = s(bl, "type").unwrap_or("");
                if ty != "tool_result" {
                    all_tool_results = false;
                }
                match ty {
                    "text" => text.push_str(s(bl, "text").unwrap_or("")),
                    "image" | "document" => extra += 1000,
                    "tool_use" => {
                        text.push_str(s(bl, "name").unwrap_or(""));
                        text.push(' ');
                        text.push_str(&bl.get("input").map(|i| i.to_string()).unwrap_or_default());
                    }
                    "tool_result" => {
                        let (t, e, m, _) = content_text(bl.get("content"));
                        text.push_str(&t);
                        extra += e;
                        mark |= m;
                    }
                    _ => {}
                }
                text.push('\n');
            }
            (text.trim_end().to_string(), extra, mark, all_tool_results)
        }
        _ => (String::new(), 0, false, false),
    }
}

pub fn spec_from(ctx: &Ctx, body: &Value) -> Result<GenSpec, Fault> {
    let model = ctx
        .model(body)
        .ok_or_else(|| Fault::bad_request("model: Field required"))?;
    let max_tokens = u32_of(body, "max_tokens")
        .ok_or_else(|| Fault::bad_request("max_tokens: Field required"))?;
    let msgs = body
        .get("messages")
        .and_then(Value::as_array)
        .ok_or_else(|| Fault::bad_request("messages: Field required"))?;
    if msgs.is_empty() {
        return Err(Fault::bad_request(
            "messages: at least one message is required",
        ));
    }
    let mut spec = GenSpec::new("chat", ctx.dialect, model);
    spec.max_tokens = Some(max_tokens);
    if let Some(sys) = body.get("system") {
        let (t, e, m, _) = content_text(Some(sys));
        spec.extra_input_tokens += e;
        let mut msg = Msg::new("system", t);
        msg.cache_mark = m;
        spec.messages.push(msg);
    }
    for (i, m) in msgs.iter().enumerate() {
        let role = s(m, "role").unwrap_or("");
        if role != "user" && role != "assistant" {
            return Err(Fault::bad_request(format!(
                "messages.{i}.role: Input should be 'user' or 'assistant'"
            )));
        }
        let (t, e, mark, tool_results) = content_text(m.get("content"));
        spec.extra_input_tokens += e;
        let mut msg = Msg::new(if tool_results { "tool" } else { role }, t);
        msg.cache_mark = mark;
        spec.messages.push(msg);
    }
    spec.stream = b(body, "stream").unwrap_or(false);
    spec.stop = string_list(body.get("stop_sequences"));
    for t in arr(body, "tools") {
        if let Some(schema) = t.get("input_schema") {
            spec.tools.push(ToolDef {
                name: s(t, "name").unwrap_or("tool").to_string(),
                parameters: schema.clone(),
            });
            if has_cache_control(t) {
                if let Some(first) = spec.messages.first_mut() {
                    first.cache_mark = true;
                }
            }
        }
    }
    spec.extra_input_tokens += spec
        .tools
        .iter()
        .map(|t| count_tokens(&t.parameters.to_string()) + 8)
        .sum::<u32>();
    if let Some(tc) = body.get("tool_choice") {
        spec.tool_mode = match s(tc, "type") {
            Some("any") => ToolMode::Required,
            Some("tool") => ToolMode::Named(s(tc, "name").unwrap_or("").to_string()),
            Some("none") => ToolMode::None,
            _ => ToolMode::Auto,
        };
        spec.parallel_tool_calls = !b(tc, "disable_parallel_tool_use").unwrap_or(false);
    }
    if let Some(th) = body.get("thinking") {
        match s(th, "type") {
            Some("enabled") => {
                let budget = u32_of(th, "budget_tokens").unwrap_or(1024);
                if budget >= max_tokens {
                    return Err(Fault::bad_request(
                        "`max_tokens` must be greater than `thinking.budget_tokens`.",
                    ));
                }
                spec.reasoning = Some(Effort::Medium);
                spec.reasoning_budget = Some(budget);
            }
            Some("adaptive") => spec.reasoning = Some(Effort::Medium),
            _ => {}
        }
    }
    if let Some(of) = body.get("output_format") {
        if s(of, "type") == Some("json_schema") {
            spec.format = Format::JsonSchema(of.get("schema").cloned().unwrap_or(json!({})));
        }
    }
    Ok(spec)
}

pub fn stop_reason(f: Finish) -> &'static str {
    match f {
        Finish::Stop => "end_turn",
        Finish::Length => "max_tokens",
        Finish::ToolCalls => "tool_use",
        Finish::StopSequence => "stop_sequence",
    }
}

fn signature(p: &Prepared) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(format!(
        "simllm-signature-{:016x}",
        hash_str(&p.adm.request_id)
    ))
}

pub fn usage_json(p: &Prepared, output: u32) -> Value {
    let u = p.usage();
    json!({
        "input_tokens": u.input.saturating_sub(u.cached + u.cache_write),
        "cache_creation_input_tokens": u.cache_write,
        "cache_read_input_tokens": u.cached,
        "output_tokens": output,
        "service_tier": "standard",
    })
}

pub fn message_json(p: &Prepared, id: &str) -> Value {
    let c = &p.choices[0];
    let mut content = Vec::new();
    if !c.reasoning.is_empty() {
        content.push(json!({"type": "thinking", "thinking": c.reasoning_string(), "signature": signature(p)}));
    }
    if let Some(r) = &c.refusal {
        content.push(json!({"type": "text", "text": r}));
    } else if !c.text.is_empty() || c.tool_calls.is_empty() {
        content.push(json!({"type": "text", "text": c.text_string()}));
    }
    for t in &c.tool_calls {
        content.push(json!({"type": "tool_use", "id": toolu(&t.id), "name": t.name, "input": t.args_value()}));
    }
    json!({
        "id": id,
        "type": "message",
        "role": "assistant",
        "model": p.model(),
        "content": content,
        "stop_reason": stop_reason(c.finish),
        "stop_sequence": c.stop_sequence,
        "usage": usage_json(p, p.usage().completion()),
    })
}

fn toolu(id: &str) -> String {
    format!("toolu_{}", id.trim_start_matches("call_"))
}

/// The Anthropic streaming events for a prepared response, as (name, data).
pub fn event_stream(p: Prepared, id: String) -> impl Stream<Item = (&'static str, Value)> + Send {
    async_stream::stream! {
        let mut p = p;
        let mut buf: Vec<(&'static str, Value)> = Vec::new();
        let mut start_usage = usage_json(&p, 1);
        start_usage["output_tokens"] = json!(1);
        buf.push(("message_start", json!({"type": "message_start", "message": {
            "id": id, "type": "message", "role": "assistant", "content": [], "model": p.model(),
            "stop_reason": null, "stop_sequence": null, "usage": start_usage,
        }})));
        buf.push(("ping", json!({"type": "ping"})));
        let mut index: i64 = -1;
        let mut open: Option<&'static str> = None;
        let mut emitted = 0usize;
        let sig = signature(&p);
        let has_text = !p.choices[0].text.is_empty() || p.choices[0].tool_calls.is_empty();
        let refusal = p.choices[0].refusal.clone();
        macro_rules! close {
            () => {
                if let Some(kind) = open.take() {
                    if kind == "thinking" {
                        buf.push(("content_block_delta", json!({"type": "content_block_delta", "index": index, "delta": {"type": "signature_delta", "signature": sig}})));
                    }
                    buf.push(("content_block_stop", json!({"type": "content_block_stop", "index": index})));
                }
            };
        }
        macro_rules! open_block {
            ($kind:expr, $block:expr) => {
                close!();
                index += 1;
                open = Some($kind);
                buf.push(("content_block_start", json!({"type": "content_block_start", "index": index, "content_block": $block})));
            };
        }
        macro_rules! delta {
            ($d:expr) => {
                buf.push(("content_block_delta", json!({"type": "content_block_delta", "index": index, "delta": $d})));
            };
        }
        if let Some(r) = &refusal {
            open_block!("text", json!({"type": "text", "text": ""}));
            delta!(json!({"type": "text_delta", "text": r}));
        }
        for e in buf.drain(..) { yield e; }
        let mut evs = std::pin::pin!(events(&p, 0));
        while let Some(ev) = evs.next().await {
            match ev {
                Ev::Reasoning(t) => {
                    if open != Some("thinking") {
                        open_block!("thinking", json!({"type": "thinking", "thinking": "", "signature": ""}));
                    }
                    delta!(json!({"type": "thinking_delta", "thinking": t}));
                }
                Ev::Text { token, .. } => {
                    if open != Some("text") {
                        open_block!("text", json!({"type": "text", "text": ""}));
                    }
                    emitted += 1;
                    delta!(json!({"type": "text_delta", "text": token}));
                }
                Ev::ToolStart { id, name, .. } => {
                    open_block!("tool_use", json!({"type": "tool_use", "id": toolu(&id), "name": name, "input": {}}));
                }
                Ev::ToolArgs { delta, .. } => {
                    delta!(json!({"type": "input_json_delta", "partial_json": delta}));
                }
                Ev::ToolEnd { .. } => {}
            }
            for e in buf.drain(..) { yield e; }
        }
        if p.choices[0].abort_after.is_some() {
            yield ("error", json!({"type": "error", "error": {"type": "overloaded_error", "message": "Overloaded"}}));
            let u = p.usage_emitted(emitted);
            p.complete(u, true);
            return;
        }
        if has_text && open.is_none() && index < 0 && refusal.is_none() {
            open_block!("text", json!({"type": "text", "text": ""}));
        }
        close!();
        let usage = p.usage();
        buf.push(("message_delta", json!({"type": "message_delta",
            "delta": {"stop_reason": stop_reason(p.choices[0].finish), "stop_sequence": p.choices[0].stop_sequence},
            "usage": {"output_tokens": usage.completion()}})));
        buf.push(("message_stop", json!({"type": "message_stop"})));
        for e in buf.drain(..) { yield e; }
        p.complete(usage, false);
    }
}

pub async fn messages(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Q,
    body: Bytes,
) -> Response {
    messages_impl(state, Ctx::new(Dialect::Anthropic, headers, q), body).await
}

/// Prepare an Anthropic-format request (shared with Vertex and Bedrock invoke).
pub async fn prepare_messages(
    state: &AppState,
    ctx: &Ctx,
    body: &Bytes,
) -> Result<(Prepared, String), Response> {
    let body = parse_json(ctx.dialect, body)?;
    let spec = spec_from(ctx, &body).map_err(|f| f.render(ctx.dialect, ""))?;
    let p = prepare(state, ctx, spec).await?;
    let id = format!("msg_{}", &p.adm.request_id[4..28]);
    Ok((p, id))
}

pub async fn messages_impl(state: AppState, ctx: Ctx, body: Bytes) -> Response {
    let (mut p, id) = match prepare_messages(&state, &ctx, &body).await {
        Ok(x) => x,
        Err(r) => return r,
    };
    if p.spec.stream {
        let mut hdr = Response::new(axum::body::Body::empty());
        p.decorate(&mut hdr);
        let mut r = sse(event_stream(p, id).map(|(name, v)| event(Some(name), &v)));
        for (k, v) in hdr.headers() {
            r.headers_mut().insert(k.clone(), v.clone());
        }
        return r;
    }
    p.wait_generation().await;
    let out = message_json(&p, &id);
    let usage = p.usage();
    p.complete(usage, false);
    let mut r = json(out);
    p.decorate(&mut r);
    set_header(&mut r, "x-simllm-profile", &p.adm.profile.name);
    r
}

pub async fn count_tokens_handler(
    State(_state): State<AppState>,
    headers: HeaderMap,
    Query(q): Q,
    body: Bytes,
) -> Response {
    let ctx = Ctx::new(Dialect::Anthropic, headers, q);
    let mut body = match parse_json(ctx.dialect, &body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    // count_tokens takes no max_tokens
    body["max_tokens"] = json!(u32::MAX);
    match spec_from(&ctx, &body) {
        Ok(spec) => {
            json(json!({"input_tokens": count_messages(&spec.messages) + spec.extra_input_tokens}))
        }
        Err(f) => f.render(ctx.dialect, ""),
    }
}
