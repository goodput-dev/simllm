//! Ollama's native API: `/api/chat`, `/api/generate` (NDJSON streaming by
//! default), `/api/embed`, `/api/embeddings`, `/api/tags`, `/api/show`,
//! `/api/ps` and `/api/version`. Its OpenAI-compatible `/v1` routes are the
//! OpenAI dialect.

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
use crate::engine::util::{count_tokens, now_rfc3339};
use crate::engine::{
    embed, events, parse_json, Dialect, Effort, Ev, Fault, Finish, Format, GenSpec, Msg, Prepared,
    ToolDef, Usage,
};
use crate::state::AppState;

fn options(body: &Value, spec: &mut GenSpec) {
    let o = body.get("options").cloned().unwrap_or(json!({}));
    spec.max_tokens = o
        .get("num_predict")
        .and_then(Value::as_i64)
        .filter(|n| *n >= 0)
        .map(|n| n as u32);
    spec.seed = o.get("seed").and_then(Value::as_u64);
    spec.stop = string_list(o.get("stop"));
    spec.stream = b(body, "stream").unwrap_or(true);
    match body.get("format") {
        Some(Value::String(f)) if f == "json" => spec.format = Format::JsonObject,
        Some(sc @ Value::Object(_)) => spec.format = Format::JsonSchema(sc.clone()),
        _ => {}
    }
    match body.get("think") {
        Some(Value::Bool(true)) => spec.reasoning = Some(Effort::Medium),
        Some(Value::String(e)) => spec.reasoning = Effort::parse(e),
        _ => {}
    }
}

fn done_reason(p: &Prepared) -> &'static str {
    match p.choices[0].finish {
        Finish::Length => "length",
        _ => "stop",
    }
}

fn timings(p: &Prepared, out: u32) -> Value {
    let total = p.adm.tracker.start.elapsed().as_nanos() as u64;
    let prompt_ns = (p.ttft_ms * 1e6) as u64;
    json!({
        "total_duration": total, "load_duration": 1_000_000u64,
        "prompt_eval_count": p.usage().input, "prompt_eval_duration": prompt_ns,
        "eval_count": out, "eval_duration": total.saturating_sub(prompt_ns),
    })
}

fn merge(mut a: Value, b: Value) -> Value {
    if let (Some(a), Value::Object(b)) = (a.as_object_mut(), b) {
        a.extend(b);
    }
    a
}

fn not_found(model: &str) -> Response {
    Fault::new(404, format!("model '{model}' not found")).render(Dialect::Ollama, "")
}

pub async fn chat(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Q,
    body: Bytes,
) -> Response {
    generate_impl(state, Ctx::new(Dialect::Ollama, headers, q), body, true).await
}

pub async fn generate(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Q,
    body: Bytes,
) -> Response {
    generate_impl(state, Ctx::new(Dialect::Ollama, headers, q), body, false).await
}

async fn generate_impl(state: AppState, ctx: Ctx, body: Bytes, chat: bool) -> Response {
    let body = match parse_json(Dialect::Ollama, &body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let Some(model) = ctx.model(&body) else {
        return Fault::bad_request("model is required").render(Dialect::Ollama, "");
    };
    if state.config.server.strict_models && state.resolve_profile(&model).is_none() {
        return not_found(&model);
    }
    let mut spec = GenSpec::new(
        if chat { "chat" } else { "text_completion" },
        Dialect::Ollama,
        model.clone(),
    );
    if chat {
        for m in arr(&body, "messages") {
            let mut text = s(m, "content").unwrap_or("").to_string();
            for tc in arr(m, "tool_calls") {
                if let Some(f) = tc.get("function") {
                    text.push_str(&format!(
                        " {} {}",
                        s(f, "name").unwrap_or(""),
                        f.get("arguments").cloned().unwrap_or_default()
                    ));
                }
            }
            spec.extra_input_tokens += arr(m, "images").len() as u32 * 258;
            spec.messages
                .push(Msg::new(s(m, "role").unwrap_or("user"), text));
        }
        for t in arr(&body, "tools") {
            if let Some(f) = t.get("function") {
                spec.tools.push(ToolDef {
                    name: s(f, "name").unwrap_or("tool").to_string(),
                    parameters: f.get("parameters").cloned().unwrap_or(json!({})),
                });
            }
        }
    } else {
        let prompt = s(&body, "prompt").unwrap_or("");
        if let Some(sys) = s(&body, "system") {
            spec.messages.push(Msg::new("system", sys));
        }
        spec.raw_prompt = Some(prompt.to_string());
    }
    if chat && spec.messages.is_empty() {
        // Ollama answers an empty chat (used to load a model) with done: true.
        return json(
            json!({"model": model, "created_at": now_rfc3339(), "message": {"role": "assistant", "content": ""},
            "done_reason": "load", "done": true}),
        );
    }
    options(&body, &mut spec);
    let mut p = match prepare(&state, &ctx, spec).await {
        Ok(p) => p,
        Err(r) => return r,
    };
    let tool_calls: Vec<Value> = p.choices[0]
        .tool_calls
        .iter()
        .map(|t| json!({"function": {"name": t.name, "arguments": t.args_value()}}))
        .collect();
    if !p.spec.stream {
        p.wait_generation().await;
        let c = &p.choices[0];
        let text = c.refusal.clone().unwrap_or_else(|| c.text_string());
        let u = p.usage();
        let mut out = json!({"model": p.model(), "created_at": now_rfc3339()});
        if chat {
            let mut msg = json!({"role": "assistant", "content": text});
            if !c.reasoning.is_empty() {
                msg["thinking"] = json!(c.reasoning_string());
            }
            if !tool_calls.is_empty() {
                msg["tool_calls"] = json!(tool_calls);
            }
            out["message"] = msg;
        } else {
            out["response"] = json!(text);
            if !c.reasoning.is_empty() {
                out["thinking"] = json!(c.reasoning_string());
            }
        }
        out["done"] = json!(true);
        out["done_reason"] = json!(done_reason(&p));
        let out = merge(out, timings(&p, u.completion()));
        p.complete(u, false);
        return json(out);
    }
    let lines = async_stream::stream! {
        let mut p = p;
        let model = p.model().to_string();
        let mut emitted = 0usize;
        let piece = |content: Value, thinking: Option<String>| {
            let mut v = json!({"model": model, "created_at": now_rfc3339()});
            if chat {
                let mut m = json!({"role": "assistant", "content": content});
                if let Some(t) = thinking { m["thinking"] = json!(t); }
                v["message"] = m;
            } else {
                v["response"] = content;
                if let Some(t) = thinking { v["thinking"] = json!(t); }
            }
            v["done"] = json!(false);
            v
        };
        if let Some(r) = p.choices[0].refusal.clone() {
            yield piece(json!(r), None);
        }
        let mut evs = std::pin::pin!(events(&p, 0));
        while let Some(ev) = evs.next().await {
            match ev {
                Ev::Reasoning(t) => yield piece(json!(""), Some(t)),
                Ev::Text { token, .. } => {
                    emitted += 1;
                    yield piece(json!(token), None);
                }
                Ev::ToolEnd { index } if chat => {
                    let mut v = piece(json!(""), None);
                    v["message"]["tool_calls"] = json!([tool_calls[index].clone()]);
                    yield v;
                }
                _ => {}
            }
        }
        if p.choices[0].abort_after.is_some() {
            let u = p.usage_emitted(emitted);
            p.complete(u, true);
            return;
        }
        let u = p.usage();
        let mut last = piece(json!(""), None);
        last["done"] = json!(true);
        last["done_reason"] = json!(done_reason(&p));
        if !chat {
            last["context"] = json!([]);
        }
        yield merge(last, timings(&p, u.completion()));
        p.complete(u, false);
    };
    ndjson(lines, "application/x-ndjson")
}

pub async fn embed(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Q,
    body: Bytes,
) -> Response {
    embed_impl(state, Ctx::new(Dialect::Ollama, headers, q), body, false).await
}

pub async fn embeddings_legacy(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Q,
    body: Bytes,
) -> Response {
    embed_impl(state, Ctx::new(Dialect::Ollama, headers, q), body, true).await
}

async fn embed_impl(state: AppState, ctx: Ctx, body: Bytes, legacy: bool) -> Response {
    let body = match parse_json(Dialect::Ollama, &body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let Some(model) = ctx.model(&body) else {
        return Fault::bad_request("model is required").render(Dialect::Ollama, "");
    };
    let texts: Vec<String> = if legacy {
        vec![s(&body, "prompt").unwrap_or("").to_string()]
    } else {
        string_list(body.get("input"))
    };
    let tokens: u32 = texts.iter().map(|t| count_tokens(t)).sum();
    let mut adm =
        match admit_simple(&state, &ctx, "embeddings", &model, tokens, &texts.concat()).await {
            Ok(a) => a,
            Err(r) => return r,
        };
    let dims = u32_of(&body, "dimensions")
        .or(adm.profile.embedding_dimensions)
        .unwrap_or(768) as usize;
    let vecs: Vec<Vec<f32>> = texts.iter().map(|t| embed::embed(t, dims)).collect();
    adm.tracker.complete(
        Usage {
            input: tokens,
            ..Default::default()
        },
        false,
    );
    if legacy {
        return json(json!({"embedding": vecs[0]}));
    }
    json(json!({"model": model, "embeddings": vecs,
        "total_duration": adm.tracker.start.elapsed().as_nanos() as u64, "load_duration": 1_000_000u64,
        "prompt_eval_count": tokens}))
}

fn tag(name: &str, family: &str) -> Value {
    let name = if name.contains(':') {
        name.to_string()
    } else {
        format!("{name}:latest")
    };
    json!({"name": name, "model": name, "modified_at": "2025-01-01T00:00:00Z", "size": 2_019_393_189u64,
        "digest": format!("{:064x}", crate::engine::util::hash_str(&name)),
        "details": {"parent_model": "", "format": "gguf", "family": family, "families": [family],
            "parameter_size": "3.2B", "quantization_level": "Q4_K_M"}})
}

pub async fn tags(State(state): State<AppState>) -> Response {
    let mut models = Vec::new();
    for p in state.profiles.load().iter() {
        let fam = p.model_family.clone().unwrap_or_else(|| "simllm".into());
        models.push(tag(&p.name, &fam));
        for a in &p.aliases {
            models.push(tag(a, &fam));
        }
    }
    json(json!({"models": models}))
}

pub async fn show(State(state): State<AppState>, body: Bytes) -> Response {
    let body = match parse_json(Dialect::Ollama, &body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let name = s(&body, "model")
        .or(s(&body, "name"))
        .unwrap_or("")
        .to_string();
    match state.resolve_profile(&name) {
        Some(_) => json(json!({
            "modelfile": format!("FROM {name}\n"), "parameters": "", "template": "{{ .Prompt }}",
            "details": {"format": "gguf", "family": "simllm", "parameter_size": "3.2B", "quantization_level": "Q4_K_M"},
            "model_info": {"general.architecture": "simllm", "simllm.context_length": 131072},
            "capabilities": ["completion", "tools", "thinking", "embedding"],
            "modified_at": "2025-01-01T00:00:00Z",
        })),
        None => not_found(&name),
    }
}

pub async fn ps() -> Response {
    json(json!({"models": []}))
}

pub async fn version() -> Response {
    json(json!({"version": "0.12.0"}))
}
