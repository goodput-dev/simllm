//! OpenAI Responses API: `POST /v1/responses` (streaming events included),
//! retrieval, deletion, input items, and `previous_response_id` chaining.

use axum::{
    body::Bytes,
    extract::{Path, Query, State},
    http::HeaderMap,
    response::Response,
};
use futures_util::StreamExt;
use serde_json::{json, Value};

use super::common::*;
use super::openai::{chat_logprob, prepare, Q};
use crate::engine::util::count_tokens;
use crate::engine::{
    events, parse_json, Dialect, Effort, Ev, Fault, Finish, Format, GenSpec, Msg, Prepared,
    ToolDef, ToolMode,
};
use crate::state::AppState;

fn item_text(item: &Value) -> (String, String, u32) {
    // (role, text, extra tokens)
    match s(item, "type") {
        Some("function_call") => (
            "assistant".into(),
            format!(
                "{} {}",
                s(item, "name").unwrap_or(""),
                s(item, "arguments").unwrap_or("")
            ),
            0,
        ),
        Some("function_call_output") => (
            "tool".into(),
            match item.get("output") {
                Some(Value::String(s)) => s.clone(),
                Some(v) => openai_content(Some(v)).0,
                None => String::new(),
            },
            0,
        ),
        Some("reasoning") => ("reasoning".into(), String::new(), 0),
        _ => {
            let (t, e) = openai_content(item.get("content"));
            (s(item, "role").unwrap_or("user").to_string(), t, e)
        }
    }
}

struct Parsed {
    spec: GenSpec,
    input_items: Vec<Value>,
    include_logprobs: bool,
    summary: bool,
}

fn parse(ctx: &Ctx, state: &AppState, body: &Value) -> Result<Parsed, Fault> {
    let model = ctx
        .model(body)
        .ok_or_else(|| Fault::bad_request("Missing required parameter: 'model'.").param("model"))?;
    let mut spec = GenSpec::new("chat", ctx.dialect, model);
    if let Some(prev) = s(body, "previous_response_id") {
        let stored = state.extras.responses.lock().get(prev).cloned();
        let Some(stored) = stored else {
            return Err(Fault::not_found(&format!("response with id '{prev}'"))
                .param("previous_response_id"));
        };
        for m in arr(&stored, "messages") {
            spec.messages.push(Msg::new(
                s(m, "role").unwrap_or("user"),
                s(m, "text").unwrap_or(""),
            ));
        }
    }
    if let Some(i) = s(body, "instructions") {
        spec.messages.push(Msg::new("system", i));
    }
    let input_items: Vec<Value> = match body.get("input") {
        Some(Value::String(t)) => vec![
            json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": t}]}),
        ],
        Some(Value::Array(a)) => a.clone(),
        None => Vec::new(),
        _ => return Err(Fault::bad_request("Invalid type for 'input'.").param("input")),
    };
    for item in &input_items {
        let (role, text, extra) = item_text(item);
        if role == "reasoning" {
            continue;
        }
        spec.extra_input_tokens += extra;
        spec.messages.push(Msg::new(&role, text));
    }
    if spec.messages.is_empty() {
        return Err(Fault::bad_request("Missing required parameter: 'input'.").param("input"));
    }
    spec.max_tokens = u32_of(body, "max_output_tokens");
    spec.stream = b(body, "stream").unwrap_or(false);
    for t in arr(body, "tools") {
        if s(t, "type") == Some("function") {
            spec.tools.push(ToolDef {
                name: s(t, "name").unwrap_or("tool").to_string(),
                parameters: t.get("parameters").cloned().unwrap_or(json!({})),
            });
        }
    }
    spec.extra_input_tokens += spec
        .tools
        .iter()
        .map(|t| count_tokens(&t.parameters.to_string()) + 8)
        .sum::<u32>();
    spec.tool_mode = match body.get("tool_choice") {
        Some(Value::String(m)) if m == "none" => ToolMode::None,
        Some(Value::String(m)) if m == "required" => ToolMode::Required,
        Some(Value::Object(o)) => o
            .get("name")
            .and_then(Value::as_str)
            .map(|n| ToolMode::Named(n.to_string()))
            .unwrap_or(ToolMode::Auto),
        _ => ToolMode::Auto,
    };
    spec.parallel_tool_calls = b(body, "parallel_tool_calls").unwrap_or(true);
    if let Some(f) = body.get("text").and_then(|t| t.get("format")) {
        spec.format = match s(f, "type") {
            Some("json_object") => Format::JsonObject,
            Some("json_schema") => {
                Format::JsonSchema(f.get("schema").cloned().unwrap_or(json!({})))
            }
            _ => Format::Text,
        };
    }
    let mut summary = false;
    if let Some(r) = body.get("reasoning") {
        spec.reasoning = s(r, "effort")
            .and_then(Effort::parse)
            .or(Some(Effort::Medium));
        summary = r.get("summary").is_some_and(|v| !v.is_null());
    }
    let include_logprobs = arr(body, "include")
        .iter()
        .any(|v| v.as_str() == Some("message.output_text.logprobs"));
    if include_logprobs {
        spec.logprobs = Some(u32_of(body, "top_logprobs").unwrap_or(0) as usize);
    }
    Ok(Parsed {
        spec,
        input_items,
        include_logprobs,
        summary,
    })
}

struct Ids {
    resp: String,
    msg: String,
    rs: String,
}

fn usage(p: &Prepared) -> Value {
    let u = p.usage();
    json!({
        "input_tokens": u.input,
        "input_tokens_details": {"cached_tokens": u.cached},
        "output_tokens": u.completion(),
        "output_tokens_details": {"reasoning_tokens": u.reasoning},
        "total_tokens": u.total(),
    })
}

fn output_items(p: &Prepared, ids: &Ids, logprobs: bool, summary: bool) -> Vec<Value> {
    let c = &p.choices[0];
    let mut out = Vec::new();
    if !c.reasoning.is_empty() {
        let sum = if summary {
            json!([{"type": "summary_text", "text": c.reasoning_string()}])
        } else {
            json!([])
        };
        out.push(
            json!({"id": ids.rs, "type": "reasoning", "summary": sum, "encrypted_content": null}),
        );
    }
    if let Some(r) = &c.refusal {
        out.push(
            json!({"id": ids.msg, "type": "message", "status": "completed", "role": "assistant",
            "content": [{"type": "refusal", "refusal": r}]}),
        );
    } else if !c.text.is_empty() || c.tool_calls.is_empty() {
        let lps: Vec<Value> = if logprobs {
            c.logprobs.iter().flatten().map(chat_logprob).collect()
        } else {
            Vec::new()
        };
        out.push(json!({"id": ids.msg, "type": "message", "status": "completed", "role": "assistant",
            "content": [{"type": "output_text", "text": c.text_string(), "annotations": [], "logprobs": lps}]}));
    }
    for t in &c.tool_calls {
        out.push(json!({"id": format!("fc_{}", t.id.trim_start_matches("call_")), "type": "function_call",
            "status": "completed", "call_id": t.id, "name": t.name, "arguments": t.arguments}));
    }
    out
}

fn response_obj(
    p: &Prepared,
    body: &Value,
    ids: &Ids,
    status: &str,
    output: Vec<Value>,
    with_usage: bool,
) -> Value {
    let incomplete = status == "incomplete";
    json!({
        "id": ids.resp,
        "object": "response",
        "created_at": p.created,
        "status": status,
        "background": false,
        "error": null,
        "incomplete_details": if incomplete { json!({"reason": "max_output_tokens"}) } else { Value::Null },
        "instructions": body.get("instructions").cloned().unwrap_or(Value::Null),
        "max_output_tokens": body.get("max_output_tokens").cloned().unwrap_or(Value::Null),
        "max_tool_calls": null,
        "model": p.model(),
        "output": output,
        "parallel_tool_calls": p.spec.parallel_tool_calls,
        "previous_response_id": body.get("previous_response_id").cloned().unwrap_or(Value::Null),
        "reasoning": body.get("reasoning").cloned().unwrap_or(json!({"effort": null, "summary": null})),
        "service_tier": "default",
        "store": b(body, "store").unwrap_or(true),
        "temperature": body.get("temperature").cloned().unwrap_or(json!(1.0)),
        "text": body.get("text").cloned().unwrap_or(json!({"format": {"type": "text"}})),
        "tool_choice": body.get("tool_choice").cloned().unwrap_or(json!("auto")),
        "tools": body.get("tools").cloned().unwrap_or(json!([])),
        "top_logprobs": body.get("top_logprobs").cloned().unwrap_or(json!(0)),
        "top_p": body.get("top_p").cloned().unwrap_or(json!(1.0)),
        "truncation": "disabled",
        "usage": if with_usage { usage(p) } else { Value::Null },
        "user": null,
        "metadata": body.get("metadata").cloned().unwrap_or(json!({})),
    })
}

fn status_of(p: &Prepared) -> &'static str {
    if p.choices[0].finish == Finish::Length {
        "incomplete"
    } else {
        "completed"
    }
}

fn remember(state: &AppState, p: &Prepared, resp: &Value, input_items: &[Value]) {
    let mut msgs: Vec<Value> = p
        .spec
        .messages
        .iter()
        .map(|m| json!({"role": m.role, "text": m.text}))
        .collect();
    let c = &p.choices[0];
    let mut text = c.text_string();
    for t in &c.tool_calls {
        text.push_str(&format!(" {} {}", t.name, t.arguments));
    }
    msgs.push(json!({"role": "assistant", "text": text}));
    state.extras.store_response(
        resp["id"].as_str().unwrap_or(""),
        json!({"response": resp, "messages": msgs, "input_items": input_items}),
    );
}

pub async fn create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Q,
    body: Bytes,
) -> Response {
    create_impl(state, Ctx::new(Dialect::OpenAI, headers, q), body).await
}

pub async fn create_impl(state: AppState, ctx: Ctx, body: Bytes) -> Response {
    let body = match parse_json(ctx.dialect, &body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let parsed = match parse(&ctx, &state, &body) {
        Ok(p) => p,
        Err(f) => return f.render(ctx.dialect, ""),
    };
    let Parsed {
        spec,
        input_items,
        include_logprobs,
        summary,
    } = parsed;
    let mut p = match prepare(&state, &ctx, spec).await {
        Ok(p) => p,
        Err(r) => return r,
    };
    let tail = &p.adm.request_id[4..];
    let ids = Ids {
        resp: format!("resp_{tail}"),
        msg: format!("msg_{tail}"),
        rs: format!("rs_{tail}"),
    };
    if p.spec.stream {
        let mut hdr = Response::new(axum::body::Body::empty());
        p.decorate(&mut hdr);
        let mut r = sse(stream(
            state,
            p,
            body,
            ids,
            input_items,
            include_logprobs,
            summary,
        ));
        for (k, v) in hdr.headers() {
            r.headers_mut().insert(k.clone(), v.clone());
        }
        return r;
    }
    p.wait_generation().await;
    let output = output_items(&p, &ids, include_logprobs, summary);
    let resp = response_obj(&p, &body, &ids, status_of(&p), output, true);
    if b(&body, "store").unwrap_or(true) {
        remember(&state, &p, &resp, &input_items);
    }
    let u = p.usage();
    p.complete(u, false);
    let mut r = json(resp);
    p.decorate(&mut r);
    r
}

fn stream(
    state: AppState,
    p: Prepared,
    body: Value,
    ids: Ids,
    input_items: Vec<Value>,
    logprobs: bool,
    summary: bool,
) -> impl futures_util::Stream<Item = axum::response::sse::Event> + Send {
    async_stream::stream! {
        let mut p = p;
        let mut seq = 0u64;
        let mut buf: Vec<axum::response::sse::Event> = Vec::new();
        macro_rules! emit {
            ($ty:expr, $v:expr) => {{
                let mut v: Value = $v;
                v["type"] = json!($ty);
                v["sequence_number"] = json!(seq);
                #[allow(unused_assignments)]
                { seq += 1; }
                buf.push(event(Some($ty), &v));
            }};
        }
        let base = response_obj(&p, &body, &ids, "in_progress", vec![], false);
        emit!("response.created", json!({"response": base.clone()}));
        emit!("response.in_progress", json!({"response": base}));
        for e in buf.drain(..) { yield e; }
        let final_items = output_items(&p, &ids, logprobs, summary);
        let mut out_index: i64 = -1;
        let mut open: Option<&'static str> = None;
        let mut text = String::new();
        let mut lps: Vec<Value> = Vec::new();
        let mut args = String::new();
        let mut fc_item = json!({});
        let mut emitted = 0usize;
        let mut evs = std::pin::pin!(events(&p, 0));
        macro_rules! close {
            () => {
                match open.take() {
                    Some("reasoning") => {
                        let item = final_items.iter().find(|i| i["type"] == "reasoning").cloned().unwrap_or(json!({}));
                        emit!("response.output_item.done", json!({"output_index": out_index, "item": item}));
                    }
                    Some("message") => {
                        let part = json!({"type": "output_text", "text": text, "annotations": [], "logprobs": lps});
                        emit!("response.output_text.done", json!({"item_id": ids.msg, "output_index": out_index, "content_index": 0, "text": text, "logprobs": lps}));
                        emit!("response.content_part.done", json!({"item_id": ids.msg, "output_index": out_index, "content_index": 0, "part": part.clone()}));
                        emit!("response.output_item.done", json!({"output_index": out_index, "item": {"id": ids.msg, "type": "message", "status": "completed", "role": "assistant", "content": [part]}}));
                    }
                    Some("function_call") => {
                        let mut item = fc_item.clone();
                        item["arguments"] = json!(args);
                        item["status"] = json!("completed");
                        emit!("response.function_call_arguments.done", json!({"item_id": item["id"], "output_index": out_index, "arguments": args, "name": item["name"]}));
                        emit!("response.output_item.done", json!({"output_index": out_index, "item": item}));
                    }
                    _ => {}
                }
            };
        }
        if let Some(r) = p.choices[0].refusal.clone() {
            out_index += 1;
            emit!("response.output_item.added", json!({"output_index": out_index, "item": {"id": ids.msg, "type": "message", "status": "in_progress", "role": "assistant", "content": []}}));
            emit!("response.content_part.added", json!({"item_id": ids.msg, "output_index": out_index, "content_index": 0, "part": {"type": "refusal", "refusal": ""}}));
            emit!("response.refusal.delta", json!({"item_id": ids.msg, "output_index": out_index, "content_index": 0, "delta": r}));
            emit!("response.refusal.done", json!({"item_id": ids.msg, "output_index": out_index, "content_index": 0, "refusal": r}));
            emit!("response.content_part.done", json!({"item_id": ids.msg, "output_index": out_index, "content_index": 0, "part": {"type": "refusal", "refusal": r}}));
            let item = final_items.iter().find(|i| i["type"] == "message").cloned().unwrap_or(json!({}));
            emit!("response.output_item.done", json!({"output_index": out_index, "item": item}));
        }
        for e in buf.drain(..) { yield e; }
        while let Some(ev) = evs.next().await {
            match ev {
                Ev::Reasoning(_) => {
                    if open != Some("reasoning") {
                        close!();
                        out_index += 1;
                        open = Some("reasoning");
                        emit!("response.output_item.added", json!({"output_index": out_index, "item": {"id": ids.rs, "type": "reasoning", "summary": []}}));
                    }
                }
                Ev::Text { token, logprob, .. } => {
                    if open != Some("message") {
                        close!();
                        out_index += 1;
                        open = Some("message");
                        emit!("response.output_item.added", json!({"output_index": out_index, "item": {"id": ids.msg, "type": "message", "status": "in_progress", "role": "assistant", "content": []}}));
                        emit!("response.content_part.added", json!({"item_id": ids.msg, "output_index": out_index, "content_index": 0, "part": {"type": "output_text", "text": "", "annotations": [], "logprobs": []}}));
                    }
                    emitted += 1;
                    text.push_str(&token);
                    let lp: Vec<Value> = if logprobs { logprob.iter().map(chat_logprob).collect() } else { vec![] };
                    lps.extend(lp.clone());
                    emit!("response.output_text.delta", json!({"item_id": ids.msg, "output_index": out_index, "content_index": 0, "delta": token, "logprobs": lp}));
                }
                Ev::ToolStart { id, name, .. } => {
                    close!();
                    out_index += 1;
                    open = Some("function_call");
                    args.clear();
                    fc_item = json!({"id": format!("fc_{}", id.trim_start_matches("call_")), "type": "function_call", "status": "in_progress", "call_id": id, "name": name, "arguments": ""});
                    emit!("response.output_item.added", json!({"output_index": out_index, "item": fc_item.clone()}));
                }
                Ev::ToolArgs { delta, .. } => {
                    args.push_str(&delta);
                    emit!("response.function_call_arguments.delta", json!({"item_id": fc_item["id"], "output_index": out_index, "delta": delta}));
                }
                Ev::ToolEnd { .. } => {}
            }
            for e in buf.drain(..) { yield e; }
        }
        if p.choices[0].abort_after.is_some() {
            let mut failed = response_obj(&p, &body, &ids, "failed", vec![], false);
            failed["error"] = json!({"code": "server_error", "message": "The model stopped generating unexpectedly."});
            emit!("response.failed", json!({"response": failed}));
            for e in buf.drain(..) { yield e; }
            let u = p.usage_emitted(emitted);
            p.complete(u, true);
            return;
        }
        if p.choices[0].text.is_empty() && p.choices[0].tool_calls.is_empty() && p.choices[0].refusal.is_none() {
            out_index += 1;
            open = Some("message");
            emit!("response.output_item.added", json!({"output_index": out_index, "item": {"id": ids.msg, "type": "message", "status": "in_progress", "role": "assistant", "content": []}}));
            emit!("response.content_part.added", json!({"item_id": ids.msg, "output_index": out_index, "content_index": 0, "part": {"type": "output_text", "text": "", "annotations": [], "logprobs": []}}));
        }
        close!();
        let status = status_of(&p);
        let resp = response_obj(&p, &body, &ids, status, final_items, true);
        if b(&body, "store").unwrap_or(true) {
            remember(&state, &p, &resp, &input_items);
        }
        let ty = if status == "incomplete" { "response.incomplete" } else { "response.completed" };
        emit!(ty, json!({"response": resp}));
        for e in buf.drain(..) { yield e; }
        let u = p.usage();
        p.complete(u, false);
    }
}

pub async fn get(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.extras.responses.lock().get(&id) {
        Some(v) => json(v["response"].clone()),
        None => Fault::not_found(&format!("response with id '{id}'")).render(Dialect::OpenAI, ""),
    }
}

pub async fn delete(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.extras.responses.lock().remove(&id) {
        Some(_) => json(json!({"id": id, "object": "response.deleted", "deleted": true})),
        None => Fault::not_found(&format!("response with id '{id}'")).render(Dialect::OpenAI, ""),
    }
}

pub async fn input_items(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.extras.responses.lock().get(&id) {
        Some(v) => {
            let items: Vec<Value> = arr(v, "input_items")
                .iter()
                .enumerate()
                .map(|(i, it)| {
                    let mut it = it.clone();
                    if it.get("id").is_none() {
                        it["id"] = json!(format!("msg_{}_{i}", id.trim_start_matches("resp_")));
                    }
                    it
                })
                .collect();
            json(json!({
                "object": "list",
                "data": items,
                "first_id": items.first().map(|i| i["id"].clone()),
                "last_id": items.last().map(|i| i["id"].clone()),
                "has_more": false,
            }))
        }
        None => Fault::not_found(&format!("response with id '{id}'")).render(Dialect::OpenAI, ""),
    }
}
