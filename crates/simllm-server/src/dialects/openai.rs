//! OpenAI wire format: chat completions, legacy completions, embeddings,
//! moderations and models. Azure OpenAI reuses these with the deployment as model.

use std::collections::HashMap;

use axum::{
    body::Bytes,
    extract::{Path, Query, State},
    http::HeaderMap,
    response::Response,
};
use base64::Engine as _;
use futures_util::StreamExt;
use serde_json::{json, Value};

use super::common::*;
use crate::engine::logprobs::{LogprobContext, TokenLogprob};
use crate::engine::util::{count_tokens, new_id, tokenize};
use crate::engine::{
    self, admit, embed, events, parse_json, plan, reject, AdmitArgs, Dialect, Effort, Ev, Fault,
    Finish, Format, GenSpec, Msg, Prepared, ToolDef, ToolMode, Usage,
};
use crate::state::AppState;

pub type Q = Query<HashMap<String, String>>;

pub fn finish_str(f: Finish) -> &'static str {
    match f {
        Finish::Stop | Finish::StopSequence => "stop",
        Finish::Length => "length",
        Finish::ToolCalls => "tool_calls",
    }
}

pub fn usage_json(u: &Usage) -> Value {
    json!({
        "prompt_tokens": u.input,
        "completion_tokens": u.completion(),
        "total_tokens": u.total(),
        "prompt_tokens_details": {"cached_tokens": u.cached, "audio_tokens": 0},
        "completion_tokens_details": {
            "reasoning_tokens": u.reasoning,
            "audio_tokens": 0,
            "accepted_prediction_tokens": 0,
            "rejected_prediction_tokens": 0
        }
    })
}

fn lp_entry(token: &str, logprob: f64) -> Value {
    json!({"token": token, "logprob": logprob, "bytes": token.as_bytes()})
}

pub fn chat_logprob(lp: &TokenLogprob) -> Value {
    let mut e = lp_entry(&lp.token, lp.logprob);
    e["top_logprobs"] = Value::Array(lp.top.iter().map(|(t, l)| lp_entry(t, *l)).collect());
    e
}

/// Parse an OpenAI chat request into a spec.
pub fn chat_spec(ctx: &Ctx, body: &Value) -> Result<GenSpec, Fault> {
    let model = ctx
        .model(body)
        .ok_or_else(|| Fault::bad_request("you must provide a model parameter").param("model"))?;
    let msgs = body
        .get("messages")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            Fault::bad_request("Missing required parameter: 'messages'.")
                .param("messages")
                .code("missing_required_parameter")
        })?;
    if msgs.is_empty() {
        return Err(Fault::bad_request(
            "Invalid 'messages': empty array. Expected an array with minimum length 1, but got an empty array instead.",
        )
        .param("messages")
        .code("empty_array"));
    }
    let mut spec = GenSpec::new("chat", ctx.dialect, model);
    for (i, m) in msgs.iter().enumerate() {
        let role = s(m, "role").ok_or_else(|| {
            Fault::bad_request(format!("Missing required parameter: 'messages[{i}].role'."))
                .param(&format!("messages[{i}].role"))
        })?;
        let (mut text, extra) = openai_content(m.get("content"));
        spec.extra_input_tokens += extra;
        for tc in arr(m, "tool_calls") {
            if let Some(f) = tc.get("function") {
                text.push_str(s(f, "name").unwrap_or(""));
                text.push(' ');
                text.push_str(s(f, "arguments").unwrap_or(""));
            }
        }
        spec.messages.push(Msg::new(role, text));
    }
    spec.max_tokens = u32_of(body, "max_completion_tokens").or(u32_of(body, "max_tokens"));
    spec.seed = body.get("seed").and_then(Value::as_u64);
    spec.n = u32_of(body, "n").unwrap_or(1).clamp(1, 128);
    spec.stream = b(body, "stream").unwrap_or(false);
    spec.stop = string_list(body.get("stop"));
    // Tools (and legacy functions)
    for t in arr(body, "tools") {
        if let Some(f) = t.get("function") {
            spec.tools.push(ToolDef {
                name: s(f, "name").unwrap_or("tool").to_string(),
                parameters: f.get("parameters").cloned().unwrap_or(json!({})),
            });
        }
    }
    for f in arr(body, "functions") {
        spec.tools.push(ToolDef {
            name: s(f, "name").unwrap_or("function").to_string(),
            parameters: f.get("parameters").cloned().unwrap_or(json!({})),
        });
    }
    spec.extra_input_tokens += spec
        .tools
        .iter()
        .map(|t| count_tokens(&t.parameters.to_string()) + count_tokens(&t.name) + 8)
        .sum::<u32>();
    spec.tool_mode = match body.get("tool_choice").or(body.get("function_call")) {
        Some(Value::String(m)) => match m.as_str() {
            "none" => ToolMode::None,
            "required" => ToolMode::Required,
            _ => ToolMode::Auto,
        },
        Some(o) => o
            .get("function")
            .and_then(|f| s(f, "name"))
            .or_else(|| s(o, "name"))
            .map(|n| ToolMode::Named(n.to_string()))
            .unwrap_or(ToolMode::Auto),
        None => ToolMode::Auto,
    };
    spec.parallel_tool_calls = b(body, "parallel_tool_calls").unwrap_or(true);
    if let Some(rf) = body.get("response_format") {
        spec.format = match s(rf, "type") {
            Some("json_object") => Format::JsonObject,
            Some("json_schema") => Format::JsonSchema(
                rf.get("json_schema")
                    .and_then(|j| j.get("schema"))
                    .cloned()
                    .unwrap_or(json!({})),
            ),
            _ => Format::Text,
        };
    }
    if b(body, "logprobs").unwrap_or(false) {
        let k = u32_of(body, "top_logprobs").unwrap_or(0);
        if k > 20 {
            return Err(
                Fault::bad_request("top_logprobs must be between 0 and 20.").param("top_logprobs")
            );
        }
        spec.logprobs = Some(k as usize);
    } else if body.get("top_logprobs").is_some_and(|v| !v.is_null()) {
        return Err(Fault::bad_request(
            "Invalid value for 'top_logprobs': requires 'logprobs' to be true.",
        )
        .param("top_logprobs"));
    }
    spec.reasoning = s(body, "reasoning_effort").and_then(Effort::parse);
    Ok(spec)
}

fn admit_args<'a>(ctx: &'a Ctx, spec: &'a GenSpec, seed_material: &'a str) -> AdmitArgs<'a> {
    AdmitArgs {
        headers: &ctx.headers,
        query_key: ctx.query_key(),
        dialect: ctx.dialect,
        op: spec.op,
        model: &spec.model,
        tokens: engine::count_messages(&spec.messages)
            + spec.raw_prompt.as_deref().map(count_tokens).unwrap_or(0)
            + spec.extra_input_tokens,
        max_tokens: spec.max_tokens,
        seed: spec.seed,
        seed_material,
    }
}

/// Run a spec through admission and planning.
pub async fn prepare(state: &AppState, ctx: &Ctx, spec: GenSpec) -> Result<Prepared, Response> {
    let material = format!(
        "{}{}",
        spec.messages
            .iter()
            .map(|m| format!("{}:{}\n", m.role, m.text))
            .collect::<String>(),
        spec.raw_prompt.as_deref().unwrap_or("")
    );
    let adm =
        admit(state, admit_args(ctx, &spec, &material)).map_err(|e| reject(ctx.dialect, e))?;
    let mut prepared = plan(adm, spec).await?;
    prepared.adm.tracker.stream = prepared.spec.stream;
    Ok(prepared)
}

// ---------------------------------------------------------------------------
// Chat completions
// ---------------------------------------------------------------------------

pub async fn chat_completions(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Q,
    body: Bytes,
) -> Response {
    chat_impl(state, Ctx::new(Dialect::OpenAI, headers, q), body).await
}

pub async fn chat_impl(state: AppState, ctx: Ctx, body: Bytes) -> Response {
    let body = match parse_json(ctx.dialect, &body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let spec = match chat_spec(&ctx, &body) {
        Ok(s) => s,
        Err(f) => return f.render(ctx.dialect, ""),
    };
    let include_usage = body
        .get("stream_options")
        .and_then(|o| b(o, "include_usage"))
        .unwrap_or(false);
    let prompt_logprobs = u32_of(&body, "prompt_logprobs");
    let mut p = match prepare(&state, &ctx, spec).await {
        Ok(p) => p,
        Err(r) => return r,
    };
    let id = format!("chatcmpl-{}", &p.adm.request_id[4..]);
    let azure = ctx.dialect == Dialect::Azure;
    if p.spec.stream {
        return chat_stream(p, id, include_usage, azure);
    }
    p.wait_generation().await;
    let usage = p.usage();
    let choices: Vec<Value> = p
        .choices
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let mut msg = json!({
                "role": "assistant",
                "content": if c.refusal.is_some() || (!c.tool_calls.is_empty() && c.text.is_empty()) { Value::Null } else { json!(c.text_string()) },
                "refusal": c.refusal,
                "annotations": [],
            });
            if !c.tool_calls.is_empty() {
                msg["tool_calls"] = c
                    .tool_calls
                    .iter()
                    .map(|t| json!({"id": t.id, "type": "function", "function": {"name": t.name, "arguments": t.arguments}}))
                    .collect();
            }
            let mut ch = json!({
                "index": i,
                "message": msg,
                "logprobs": c.logprobs.as_ref().map(|l| json!({"content": l.iter().map(chat_logprob).collect::<Vec<_>>(), "refusal": null})),
                "finish_reason": finish_str(c.finish),
            });
            if azure {
                ch["content_filter_results"] = super::azure::content_filter_results();
            }
            ch
        })
        .collect();
    let mut out = json!({
        "id": id,
        "object": "chat.completion",
        "created": p.created,
        "model": p.model(),
        "choices": choices,
        "usage": usage_json(&usage),
        "service_tier": "default",
        "system_fingerprint": "fp_simllm",
    });
    if let Some(k) = prompt_logprobs {
        out["prompt_logprobs"] = vllm_prompt_logprobs(&p, k as usize);
    }
    if azure {
        out["prompt_filter_results"] = json!([{"prompt_index": 0, "content_filter_results": super::azure::content_filter_results()}]);
    }
    p.complete(usage, false);
    let mut r = json(out);
    p.decorate(&mut r);
    set_header(&mut r, "x-simllm-profile", &p.adm.profile.name);
    r
}

/// vLLM-style `prompt_logprobs`: one entry per prompt token, `null` first.
fn vllm_prompt_logprobs(p: &Prepared, k: usize) -> Value {
    let text = p.spec.raw_prompt.clone().unwrap_or_else(|| {
        p.spec
            .messages
            .iter()
            .map(|m| m.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    });
    let mut ctx = LogprobContext::for_text(&p.adm.profile.name);
    let mut out = Vec::new();
    for (i, t) in tokenize(&text).into_iter().enumerate() {
        if i == 0 {
            out.push(Value::Null);
            ctx.push(t);
            continue;
        }
        let lp = ctx.next(t, k);
        let mut m = serde_json::Map::new();
        m.insert(
            format!("{}", crate::engine::util::hash_str(t) % 100_000),
            json!({"logprob": lp.logprob, "rank": 1, "decoded_token": t}),
        );
        for (rank, (alt, l)) in lp.top.iter().enumerate() {
            if alt != t {
                m.insert(
                    format!("{}", crate::engine::util::hash_str(alt) % 100_000),
                    json!({"logprob": l, "rank": rank + 1, "decoded_token": alt}),
                );
            }
        }
        out.push(Value::Object(m));
    }
    Value::Array(out)
}

fn chat_stream(p: Prepared, id: String, include_usage: bool, azure: bool) -> Response {
    let mut resp_headers = Response::new(axum::body::Body::empty());
    p.decorate(&mut resp_headers);
    let created = p.created;
    let model = p.model().to_string();
    let profile = p.adm.profile.name.clone();
    let stream = async_stream::stream! {
        let mut p = p;
        let base = |choices: Value| {
            let mut c = json!({
                "id": id, "object": "chat.completion.chunk", "created": created,
                "model": model, "system_fingerprint": "fp_simllm", "choices": choices,
            });
            if include_usage {
                c["usage"] = Value::Null;
            }
            c
        };
        let mut aborted = false;
        let mut emitted = 0usize;
        if azure {
            // Azure sends the prompt filter verdict first, with no choices.
            let mut c = base(json!([]));
            c["model"] = json!("");
            c["prompt_filter_results"] = json!([{"prompt_index": 0, "content_filter_results": super::azure::content_filter_results()}]);
            yield event(None, &c);
        }
        for ci in 0..p.choices.len() {
            yield event(None, &base(json!([{"index": ci, "delta": {"role": "assistant", "content": "", "refusal": null}, "logprobs": null, "finish_reason": null}])));
            if let Some(r) = p.choices[ci].refusal.clone() {
                yield event(None, &base(json!([{"index": ci, "delta": {"refusal": r}, "logprobs": null, "finish_reason": null}])));
            }
            let mut evs = std::pin::pin!(events(&p, ci));
            while let Some(ev) = evs.next().await {
                let delta = match ev {
                    Ev::Reasoning(_) => continue,
                    Ev::Text { token, logprob, .. } => {
                        if ci == 0 { emitted += 1; }
                        let lp = logprob.map(|l| json!({"content": [chat_logprob(&l)], "refusal": null}));
                        json!([{"index": ci, "delta": {"content": token}, "logprobs": lp, "finish_reason": null}])
                    }
                    Ev::ToolStart { index, id, name } => json!([{"index": ci, "delta": {"tool_calls": [{"index": index, "id": id, "type": "function", "function": {"name": name, "arguments": ""}}]}, "logprobs": null, "finish_reason": null}]),
                    Ev::ToolArgs { index, delta } => json!([{"index": ci, "delta": {"tool_calls": [{"index": index, "function": {"arguments": delta}}]}, "logprobs": null, "finish_reason": null}]),
                    Ev::ToolEnd { .. } => continue,
                };
                yield event(None, &base(delta));
            }
            if p.choices[ci].abort_after.is_some() {
                aborted = true;
                break;
            }
            yield event(None, &base(json!([{"index": ci, "delta": {}, "logprobs": null, "finish_reason": finish_str(p.choices[ci].finish)}])));
        }
        let usage = p.usage_emitted(emitted);
        if include_usage && !aborted {
            let mut u = base(json!([]));
            u["usage"] = usage_json(&usage);
            yield event(None, &u);
        }
        p.complete(usage, aborted);
        yield axum::response::sse::Event::default().data("[DONE]");
    };
    let mut r = sse(stream);
    for (k, v) in resp_headers.headers() {
        r.headers_mut().insert(k.clone(), v.clone());
    }
    set_header(&mut r, "x-simllm-profile", &profile);
    r
}

// ---------------------------------------------------------------------------
// Legacy completions (with echo and prompt logprobs)
// ---------------------------------------------------------------------------

pub async fn completions(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Q,
    body: Bytes,
) -> Response {
    completions_impl(state, Ctx::new(Dialect::OpenAI, headers, q), body).await
}

fn legacy_logprobs(entries: &[(String, Option<TokenLogprob>)], offset0: usize) -> Value {
    let mut tokens = Vec::new();
    let mut lps = Vec::new();
    let mut tops = Vec::new();
    let mut offsets = Vec::new();
    let mut off = offset0;
    for (t, lp) in entries {
        tokens.push(json!(t));
        offsets.push(json!(off));
        off += t.len();
        match lp {
            Some(l) => {
                lps.push(json!(l.logprob));
                let mut m = serde_json::Map::new();
                for (a, v) in &l.top {
                    m.insert(a.clone(), json!(v));
                }
                tops.push(Value::Object(m));
            }
            None => {
                lps.push(Value::Null);
                tops.push(Value::Null);
            }
        }
    }
    json!({"tokens": tokens, "token_logprobs": lps, "top_logprobs": tops, "text_offset": offsets})
}

pub async fn completions_impl(state: AppState, ctx: Ctx, body: Bytes) -> Response {
    let body = match parse_json(ctx.dialect, &body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let Some(model) = ctx.model(&body) else {
        return Fault::bad_request("you must provide a model parameter")
            .param("model")
            .render(ctx.dialect, "");
    };
    let prompt = match body.get("prompt") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(a)) if a.first().is_some_and(Value::is_string) => {
            if a.len() > 1 {
                return Fault::bad_request(
                    "simllm supports one prompt per request; send prompts separately.",
                )
                .param("prompt")
                .render(ctx.dialect, "");
            }
            a[0].as_str().unwrap_or("").to_string()
        }
        Some(Value::Array(a)) => {
            // Token ids: render each id as a token.
            a.iter().map(|t| format!(" t{}", t)).collect()
        }
        None => String::new(),
        _ => {
            return Fault::bad_request("Invalid type for 'prompt'.")
                .param("prompt")
                .render(ctx.dialect, "")
        }
    };
    let echo = b(&body, "echo").unwrap_or(false);
    let lp_k = u32_of(&body, "logprobs").map(|k| k.min(5) as usize);
    let prompt_lp_k = u32_of(&body, "prompt_logprobs").map(|k| k as usize);
    let mut spec = GenSpec::new("text_completion", ctx.dialect, model);
    spec.raw_prompt = Some(prompt.clone());
    // OpenAI's default for this endpoint is 16.
    spec.max_tokens = Some(
        body.get("max_tokens")
            .and_then(Value::as_u64)
            .map(|n| n as u32)
            .unwrap_or(16),
    );
    spec.seed = body.get("seed").and_then(Value::as_u64);
    spec.stream = b(&body, "stream").unwrap_or(false);
    spec.stop = string_list(body.get("stop"));
    spec.n = u32_of(&body, "n").unwrap_or(1).clamp(1, 128);
    spec.logprobs = lp_k;
    let zero = spec.max_tokens == Some(0);
    let mut p = match prepare(&state, &ctx, spec).await {
        Ok(p) => p,
        Err(r) => return r,
    };
    if zero {
        for c in &mut p.choices {
            c.text.clear();
            c.finish = Finish::Length;
            c.logprobs = c.logprobs.as_ref().map(|_| Vec::new());
            c.abort_after = None;
        }
    }
    // Prompt token logprobs for echo / prompt_logprobs.
    let prompt_entries: Vec<(String, Option<TokenLogprob>)> = {
        let mut lctx = LogprobContext::for_text(&p.adm.profile.name);
        tokenize(&prompt)
            .into_iter()
            .enumerate()
            .map(|(i, t)| {
                let lp = if i == 0 {
                    lctx.push(t);
                    None
                } else {
                    Some(lctx.next(t, lp_k.or(prompt_lp_k).unwrap_or(0)))
                };
                (t.to_string(), lp)
            })
            .collect()
    };
    let id = format!("cmpl-{}", &p.adm.request_id[4..]);
    if p.spec.stream {
        return completions_stream(
            p,
            id,
            echo.then_some(prompt),
            lp_k.is_some(),
            prompt_entries,
        );
    }
    p.wait_generation().await;
    let usage = p.usage();
    let choices: Vec<Value> = p
        .choices
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let gen: Vec<(String, Option<TokenLogprob>)> = c
                .text
                .iter()
                .enumerate()
                .map(|(j, t)| (t.clone(), c.logprobs.as_ref().and_then(|l| l.get(j).cloned())))
                .collect();
            let text = if echo { format!("{prompt}{}", c.text_string()) } else { c.text_string() };
            let logprobs = lp_k.map(|_| {
                if echo {
                    let mut all = prompt_entries.clone();
                    all.extend(gen.clone());
                    legacy_logprobs(&all, 0)
                } else {
                    legacy_logprobs(&gen, prompt.len())
                }
            });
            let mut ch = json!({"text": text, "index": i, "logprobs": logprobs, "finish_reason": finish_str(c.finish)});
            if let Some(k) = prompt_lp_k {
                ch["prompt_logprobs"] = Value::Array(
                    prompt_entries
                        .iter()
                        .map(|(t, lp)| match lp {
                            None => Value::Null,
                            Some(l) => {
                                let mut m = serde_json::Map::new();
                                m.insert(t.clone(), json!({"logprob": l.logprob, "rank": 1, "decoded_token": t}));
                                for (a, v) in l.top.iter().take(k) {
                                    m.entry(a.clone()).or_insert(json!({"logprob": v, "rank": 2, "decoded_token": a}));
                                }
                                Value::Object(m)
                            }
                        })
                        .collect(),
                );
            }
            ch
        })
        .collect();
    let out = json!({
        "id": id,
        "object": "text_completion",
        "created": p.created,
        "model": p.model(),
        "choices": choices,
        "usage": usage_json(&usage),
        "system_fingerprint": "fp_simllm",
    });
    p.complete(usage, false);
    let mut r = json(out);
    p.decorate(&mut r);
    set_header(&mut r, "x-simllm-profile", &p.adm.profile.name);
    r
}

fn completions_stream(
    p: Prepared,
    id: String,
    echo: Option<String>,
    with_lp: bool,
    prompt_entries: Vec<(String, Option<TokenLogprob>)>,
) -> Response {
    let mut hdr = Response::new(axum::body::Body::empty());
    p.decorate(&mut hdr);
    let created = p.created;
    let model = p.model().to_string();
    let stream = async_stream::stream! {
        let mut p = p;
        let chunk = |i: usize, text: String, lp: Value, finish: Value| json!({
            "id": id, "object": "text_completion", "created": created, "model": model,
            "choices": [{"text": text, "index": i, "logprobs": lp, "finish_reason": finish}],
        });
        let mut emitted = 0;
        let mut aborted = false;
        for ci in 0..p.choices.len() {
            if let Some(prompt) = &echo {
                let lp = if with_lp { legacy_logprobs(&prompt_entries, 0) } else { Value::Null };
                yield event(None, &chunk(ci, prompt.clone(), lp, Value::Null));
            }
            let mut offset = echo.as_ref().map(|e| e.len()).unwrap_or(0);
            let mut evs = std::pin::pin!(events(&p, ci));
            while let Some(ev) = evs.next().await {
                if let Ev::Text { token, logprob, .. } = ev {
                    if ci == 0 { emitted += 1; }
                    let lp = if with_lp { legacy_logprobs(&[(token.clone(), logprob)], offset) } else { Value::Null };
                    offset += token.len();
                    yield event(None, &chunk(ci, token, lp, Value::Null));
                }
            }
            if p.choices[ci].abort_after.is_some() {
                aborted = true;
                break;
            }
            yield event(None, &chunk(ci, String::new(), Value::Null, json!(finish_str(p.choices[ci].finish))));
        }
        let usage = p.usage_emitted(emitted);
        p.complete(usage, aborted);
        yield axum::response::sse::Event::default().data("[DONE]");
    };
    let mut r = sse(stream);
    for (k, v) in hdr.headers() {
        r.headers_mut().insert(k.clone(), v.clone());
    }
    r
}

// ---------------------------------------------------------------------------
// Embeddings
// ---------------------------------------------------------------------------

pub async fn embeddings(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Q,
    body: Bytes,
) -> Response {
    embeddings_impl(state, Ctx::new(Dialect::OpenAI, headers, q), body).await
}

/// Inputs of an embeddings request as texts (token-id arrays become text).
pub fn embedding_inputs(v: Option<&Value>) -> Result<Vec<String>, Fault> {
    let ids = |a: &[Value]| a.iter().map(|t| format!("t{t} ")).collect::<String>();
    match v {
        Some(Value::String(s)) => Ok(vec![s.clone()]),
        Some(Value::Array(a)) if a.is_empty() => {
            Err(Fault::bad_request("'input' must not be empty.").param("input"))
        }
        Some(Value::Array(a)) if a[0].is_number() => Ok(vec![ids(a)]),
        Some(Value::Array(a)) => a
            .iter()
            .map(|x| match x {
                Value::String(s) => Ok(s.clone()),
                Value::Array(t) => Ok(ids(t)),
                _ => Err(Fault::bad_request("Invalid type for 'input'.").param("input")),
            })
            .collect(),
        _ => Err(Fault::bad_request("Missing required parameter: 'input'.").param("input")),
    }
}

/// Shared admission for single-shot endpoints: admit, wait TTFT.
pub async fn admit_simple(
    state: &AppState,
    ctx: &Ctx,
    op: &'static str,
    model: &str,
    tokens: u32,
    material: &str,
) -> Result<engine::Admitted, Response> {
    let mut adm = admit(
        state,
        AdmitArgs {
            headers: &ctx.headers,
            query_key: ctx.query_key(),
            dialect: ctx.dialect,
            op,
            model,
            tokens,
            max_tokens: None,
            seed: None,
            seed_material: material,
        },
    )
    .map_err(|e| reject(ctx.dialect, e))?;
    adm.tracker.input_tokens = tokens;
    if let Err(f) = adm.wait_first_token().await {
        let mut r = f.render(adm.dialect, &adm.request_id);
        adm.decorate(&mut r);
        return Err(r);
    }
    Ok(adm)
}

pub async fn embeddings_impl(state: AppState, ctx: Ctx, body: Bytes) -> Response {
    let body = match parse_json(ctx.dialect, &body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let Some(model) = ctx.model(&body) else {
        return Fault::bad_request("you must provide a model parameter")
            .param("model")
            .render(ctx.dialect, "");
    };
    let inputs = match embedding_inputs(body.get("input")) {
        Ok(i) => i,
        Err(f) => return f.render(ctx.dialect, ""),
    };
    let tokens: u32 = inputs.iter().map(|t| count_tokens(t)).sum();
    let mut adm =
        match admit_simple(&state, &ctx, "embeddings", &model, tokens, &inputs.concat()).await {
            Ok(a) => a,
            Err(r) => return r,
        };
    let dims = u32_of(&body, "dimensions")
        .or(adm.profile.embedding_dimensions)
        .unwrap_or(1536) as usize;
    let b64 = s(&body, "encoding_format") == Some("base64");
    let data: Vec<Value> = inputs
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let v = embed::embed(t, dims);
            let emb = if b64 {
                let bytes: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
                json!(base64::engine::general_purpose::STANDARD.encode(bytes))
            } else {
                json!(v)
            };
            json!({"object": "embedding", "index": i, "embedding": emb})
        })
        .collect();
    let out = json!({
        "object": "list",
        "data": data,
        "model": model,
        "usage": {"prompt_tokens": tokens, "total_tokens": tokens},
    });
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

// ---------------------------------------------------------------------------
// Moderations
// ---------------------------------------------------------------------------

pub async fn moderations(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Q,
    body: Bytes,
) -> Response {
    moderations_impl(state, Ctx::new(Dialect::OpenAI, headers, q), body).await
}

pub async fn moderations_impl(state: AppState, ctx: Ctx, body: Bytes) -> Response {
    let body = match parse_json(ctx.dialect, &body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let model = s(&body, "model")
        .unwrap_or("omni-moderation-latest")
        .to_string();
    let inputs: Vec<String> = match body.get("input") {
        Some(Value::String(s)) => vec![s.clone()],
        Some(Value::Array(a)) => a
            .iter()
            .map(|x| match x {
                Value::String(s) => s.clone(),
                o => s(o, "text").unwrap_or("").to_string(),
            })
            .collect(),
        _ => {
            return Fault::bad_request("Missing required parameter: 'input'.")
                .param("input")
                .render(ctx.dialect, "")
        }
    };
    let tokens: u32 = inputs.iter().map(|t| count_tokens(t)).sum();
    let mut adm =
        match admit_simple(&state, &ctx, "moderation", &model, tokens, &inputs.concat()).await {
            Ok(a) => a,
            Err(r) => return r,
        };
    let results: Vec<Value> = inputs
        .iter()
        .map(|t| {
            let verdicts = embed::moderate(t);
            let mut cats = serde_json::Map::new();
            let mut scores = serde_json::Map::new();
            let mut applied = serde_json::Map::new();
            for (c, f, sc) in &verdicts {
                cats.insert(c.to_string(), json!(f));
                scores.insert(c.to_string(), json!(sc));
                applied.insert(c.to_string(), json!(["text"]));
            }
            json!({
                "flagged": verdicts.iter().any(|(_, f, _)| *f),
                "categories": cats,
                "category_scores": scores,
                "category_applied_input_types": applied,
            })
        })
        .collect();
    adm.tracker.complete(
        Usage {
            input: tokens,
            ..Default::default()
        },
        false,
    );
    let mut r = json(json!({"id": new_id("modr-"), "model": model, "results": results}));
    adm.decorate(&mut r);
    r
}

// ---------------------------------------------------------------------------
// Models
// ---------------------------------------------------------------------------

fn model_names(state: &AppState) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for p in state.profiles.load().iter() {
        out.push((p.name.clone(), p.name.clone()));
        for a in &p.aliases {
            out.push((a.clone(), p.name.clone()));
        }
    }
    out
}

/// Google clients (`x-goog-*` headers) share the `/v1/models` path.
fn is_google(headers: &HeaderMap) -> bool {
    headers.contains_key("x-goog-api-key") || headers.contains_key("x-goog-api-client")
}

pub async fn list_models(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if is_google(&headers) {
        return super::gemini::list_models(State(state)).await;
    }
    let names = model_names(&state);
    if headers.contains_key("anthropic-version") {
        let data: Vec<Value> = names
            .iter()
            .map(|(id, _)| json!({"type": "model", "id": id, "display_name": id, "created_at": "2025-01-01T00:00:00Z"}))
            .collect();
        return json(json!({
            "data": data,
            "has_more": false,
            "first_id": names.first().map(|n| n.0.clone()),
            "last_id": names.last().map(|n| n.0.clone()),
        }));
    }
    let data: Vec<Value> = names
        .iter()
        .map(|(id, _)| json!({"id": id, "object": "model", "created": 1_700_000_000, "owned_by": "simllm"}))
        .collect();
    json(json!({"object": "list", "data": data}))
}

pub async fn get_model(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if is_google(&headers) {
        return super::gemini::beta_get(State(state), Path(id)).await;
    }
    let anthropic = headers.contains_key("anthropic-version");
    match model_names(&state).into_iter().find(|(n, _)| *n == id) {
        Some((n, _)) if anthropic => json(
            json!({"type": "model", "id": n, "display_name": n, "created_at": "2025-01-01T00:00:00Z"}),
        ),
        Some((n, _)) => json(
            json!({"id": n, "object": "model", "created": 1_700_000_000, "owned_by": "simllm"}),
        ),
        None => Fault::model_not_found(&id).render(
            if anthropic {
                Dialect::Anthropic
            } else {
                Dialect::OpenAI
            },
            "",
        ),
    }
}
