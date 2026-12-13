//! Google Gemini API (`/v1beta/models/{model}:generateContent` and friends) and
//! Vertex AI (`/v1/projects/.../publishers/{publisher}/models/{model}:{method}`).
//! Vertex `publishers/anthropic` serves the Anthropic body (`rawPredict`).

use axum::{
    body::Bytes,
    extract::{Path, Query, State},
    http::HeaderMap,
    response::Response,
};
use futures_util::StreamExt;
use serde_json::{json, Value};

use super::common::*;
use super::openai::{admit_simple, prepare, Q};
use crate::engine::util::{count_tokens, new_id};
use crate::engine::{
    count_messages, embed, events, parse_json, Dialect, Effort, Ev, Fault, Finish, Format, GenSpec,
    Msg, Prepared, ToolDef, ToolMode, Usage,
};
use crate::state::AppState;

fn parts_text(parts: &[Value]) -> (String, u32) {
    let mut text = String::new();
    let mut extra = 0;
    for p in parts {
        if let Some(t) = s(p, "text") {
            text.push_str(t);
        } else if let Some(fc) = g(p, "functionCall", "function_call") {
            text.push_str(&format!(
                "{} {}",
                s(fc, "name").unwrap_or(""),
                fc.get("args").cloned().unwrap_or_default()
            ));
        } else if let Some(fr) = g(p, "functionResponse", "function_response") {
            text.push_str(&fr.get("response").cloned().unwrap_or_default().to_string());
        } else if g(p, "inlineData", "inline_data").is_some()
            || g(p, "fileData", "file_data").is_some()
        {
            extra += 258;
        }
    }
    (text, extra)
}

pub fn spec_from(model: &str, body: &Value, op: &'static str) -> Result<GenSpec, Fault> {
    let contents = body
        .get("contents")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            Fault::bad_request("* GenerateContentRequest.contents: contents is not specified")
        })?;
    let mut spec = GenSpec::new(op, Dialect::Gemini, model);
    if let Some(sys) = g(body, "systemInstruction", "system_instruction") {
        let (t, e) = parts_text(arr(sys, "parts"));
        spec.extra_input_tokens += e;
        spec.messages.push(Msg::new("system", t));
    }
    for c in contents {
        let parts = arr(c, "parts");
        let (t, e) = parts_text(parts);
        spec.extra_input_tokens += e;
        let is_fn_response = parts
            .iter()
            .any(|p| g(p, "functionResponse", "function_response").is_some());
        let role = match s(c, "role") {
            _ if is_fn_response => "tool",
            Some("model") => "assistant",
            _ => "user",
        };
        spec.messages.push(Msg::new(role, t));
    }
    if spec.messages.iter().all(|m| m.role == "system") {
        return Err(Fault::bad_request(
            "* GenerateContentRequest.contents: contents is not specified",
        ));
    }
    let cfg = g(body, "generationConfig", "generation_config")
        .cloned()
        .unwrap_or(json!({}));
    spec.max_tokens = g(&cfg, "maxOutputTokens", "max_output_tokens")
        .and_then(Value::as_u64)
        .map(|n| n as u32);
    spec.n = g(&cfg, "candidateCount", "candidate_count")
        .and_then(Value::as_u64)
        .unwrap_or(1)
        .clamp(1, 8) as u32;
    spec.seed = cfg.get("seed").and_then(Value::as_u64);
    spec.stop = string_list(g(&cfg, "stopSequences", "stop_sequences"));
    let schema = g(&cfg, "responseJsonSchema", "response_json_schema").or(g(
        &cfg,
        "responseSchema",
        "response_schema",
    ));
    if let Some(sc) = schema {
        spec.format = Format::JsonSchema(sc.clone());
    } else if g(&cfg, "responseMimeType", "response_mime_type").and_then(Value::as_str)
        == Some("application/json")
    {
        spec.format = Format::JsonObject;
    }
    if g(&cfg, "responseLogprobs", "response_logprobs")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        spec.logprobs = Some(cfg.get("logprobs").and_then(Value::as_u64).unwrap_or(0) as usize);
    }
    if let Some(tc) = g(&cfg, "thinkingConfig", "thinking_config") {
        let budget = g(tc, "thinkingBudget", "thinking_budget").and_then(Value::as_i64);
        match budget {
            Some(0) => {}
            Some(b) if b > 0 => {
                spec.reasoning = Some(Effort::Medium);
                spec.reasoning_budget = Some(b as u32);
            }
            _ => {
                spec.reasoning = g(tc, "thinkingLevel", "thinking_level")
                    .and_then(Value::as_str)
                    .and_then(Effort::parse)
                    .or(Some(Effort::Medium))
            }
        }
    }
    for t in arr(body, "tools") {
        let decls = g(t, "functionDeclarations", "function_declarations").and_then(Value::as_array);
        for d in decls.into_iter().flatten() {
            spec.tools.push(ToolDef {
                name: s(d, "name").unwrap_or("tool").to_string(),
                parameters: g(d, "parametersJsonSchema", "parameters_json_schema")
                    .or(d.get("parameters"))
                    .cloned()
                    .unwrap_or(json!({})),
            });
        }
    }
    spec.extra_input_tokens += spec
        .tools
        .iter()
        .map(|t| count_tokens(&t.parameters.to_string()) + 8)
        .sum::<u32>();
    if let Some(fcc) = g(body, "toolConfig", "tool_config")
        .and_then(|t| g(t, "functionCallingConfig", "function_calling_config"))
    {
        let allowed: Vec<&str> = g(fcc, "allowedFunctionNames", "allowed_function_names")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        spec.tool_mode = match s(fcc, "mode") {
            Some("NONE") => ToolMode::None,
            Some("ANY") if allowed.len() == 1 => ToolMode::Named(allowed[0].to_string()),
            Some("ANY") => ToolMode::Required,
            _ => ToolMode::Auto,
        };
    }
    Ok(spec)
}

fn finish(f: Finish) -> &'static str {
    match f {
        Finish::Length => "MAX_TOKENS",
        _ => "STOP",
    }
}

fn usage(p: &Prepared, output: u32) -> Value {
    let u = p.usage();
    let mut m = json!({
        "promptTokenCount": u.input,
        "candidatesTokenCount": output,
        "totalTokenCount": u.input + output + u.reasoning,
        "promptTokensDetails": [{"modality": "TEXT", "tokenCount": u.input}],
    });
    if u.cached > 0 {
        m["cachedContentTokenCount"] = json!(u.cached);
    }
    if u.reasoning > 0 {
        m["thoughtsTokenCount"] = json!(u.reasoning);
    }
    m
}

fn include_thoughts(body: &Value) -> bool {
    g(body, "generationConfig", "generation_config")
        .and_then(|c| g(c, "thinkingConfig", "thinking_config"))
        .and_then(|t| g(t, "includeThoughts", "include_thoughts"))
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

fn candidate(p: &Prepared, i: usize, thoughts: bool) -> Value {
    let c = &p.choices[i];
    let mut parts = Vec::new();
    if thoughts && !c.reasoning.is_empty() {
        parts.push(json!({"text": c.reasoning_string(), "thought": true}));
    }
    if let Some(r) = &c.refusal {
        parts.push(json!({"text": r}));
    } else if !c.text.is_empty() || c.tool_calls.is_empty() {
        parts.push(json!({"text": c.text_string()}));
    }
    for t in &c.tool_calls {
        parts.push(json!({"functionCall": {"name": t.name, "args": t.args_value()}}));
    }
    let mut cand = json!({"content": {"parts": parts, "role": "model"}, "finishReason": finish(c.finish), "index": i});
    if let Some(lps) = &c.logprobs {
        let avg = if lps.is_empty() {
            0.0
        } else {
            lps.iter().map(|l| l.logprob).sum::<f64>() / lps.len() as f64
        };
        cand["avgLogprobs"] = json!(avg);
        cand["logprobsResult"] = json!({
            "chosenCandidates": lps.iter().map(|l| json!({"token": l.token, "logProbability": l.logprob})).collect::<Vec<_>>(),
            "topCandidates": lps.iter().map(|l| json!({"candidates": l.top.iter().map(|(t, v)| json!({"token": t, "logProbability": v})).collect::<Vec<_>>()})).collect::<Vec<_>>(),
        });
    }
    cand
}

/// Dispatch `{model}:{method}` for the Gemini API and Vertex AI.
async fn action(state: AppState, ctx: Ctx, target: &str, body: Bytes) -> Response {
    let Some((model, method)) = target.rsplit_once(':') else {
        return Fault::not_found(&format!("method for '{target}'")).render(Dialect::Gemini, "");
    };
    let model = model.trim_start_matches("models/").to_string();
    match method {
        "generateContent" => generate(state, ctx, model, body, false).await,
        "streamGenerateContent" => generate(state, ctx, model, body, true).await,
        "countTokens" => count(ctx, model, body).await,
        "embedContent" => embed_content(state, ctx, model, body, false).await,
        "batchEmbedContents" => embed_content(state, ctx, model, body, true).await,
        "predict" => predict(state, ctx, model, body).await,
        m => Fault::new(404, format!("Method '{m}' is not supported by simllm."))
            .render(Dialect::Gemini, ""),
    }
}

pub async fn beta_action(
    State(state): State<AppState>,
    Path(target): Path<String>,
    headers: HeaderMap,
    Query(q): Q,
    body: Bytes,
) -> Response {
    action(state, Ctx::new(Dialect::Gemini, headers, q), &target, body).await
}

/// Vertex AI: `.../publishers/{publisher}/models/{model}:{method}`.
pub async fn vertex_action(
    State(state): State<AppState>,
    Path((_project, _location, publisher, target)): Path<(String, String, String, String)>,
    headers: HeaderMap,
    Query(q): Q,
    body: Bytes,
) -> Response {
    if publisher == "anthropic" {
        let Some((model, method)) = target.rsplit_once(':') else {
            return Fault::not_found("method").render(Dialect::Anthropic, "");
        };
        let ctx = Ctx::new(Dialect::Anthropic, headers, q).with_model(model);
        let mut v: Value = match parse_json(Dialect::Anthropic, &body) {
            Ok(v) => v,
            Err(r) => return r,
        };
        v["stream"] = json!(method == "streamRawPredict");
        return super::anthropic::messages_impl(state, ctx, Bytes::from(v.to_string())).await;
    }
    action(state, Ctx::new(Dialect::Gemini, headers, q), &target, body).await
}

async fn generate(state: AppState, ctx: Ctx, model: String, body: Bytes, stream: bool) -> Response {
    let alt_sse = ctx.query.get("alt").map(String::as_str) == Some("sse");
    let body = match parse_json(Dialect::Gemini, &body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let mut spec = match spec_from(&model, &body, "generate_content") {
        Ok(s) => s,
        Err(f) => return f.render(Dialect::Gemini, ""),
    };
    spec.stream = stream;
    let thoughts = include_thoughts(&body);
    let mut p = match prepare(&state, &ctx, spec).await {
        Ok(p) => p,
        Err(r) => return r,
    };
    let response_id = new_id("")[..22].to_string();
    if !stream {
        p.wait_generation().await;
        let cands: Vec<Value> = (0..p.choices.len())
            .map(|i| candidate(&p, i, thoughts))
            .collect();
        let out = json!({
            "candidates": cands,
            "usageMetadata": usage(&p, p.usage().output),
            "modelVersion": p.model(),
            "responseId": response_id,
        });
        let u = p.usage();
        p.complete(u, false);
        let mut r = json(out);
        p.decorate(&mut r);
        return r;
    }
    let mut hdr = Response::new(axum::body::Body::empty());
    p.decorate(&mut hdr);
    let chunks = async_stream::stream! {
        let mut p = p;
        let model = p.model().to_string();
        let mut emitted = 0u32;
        let chunk = |parts: Value, finish: Option<&str>, usage: Value| {
            let mut c = json!({"candidates": [{"content": {"parts": parts, "role": "model"}, "index": 0}],
                "usageMetadata": usage, "modelVersion": model, "responseId": response_id});
            if let Some(f) = finish {
                c["candidates"][0]["finishReason"] = json!(f);
            }
            c
        };
        let tool_calls = p.choices[0].tool_calls.clone();
        let mut evs = std::pin::pin!(events(&p, 0));
        while let Some(ev) = evs.next().await {
            match ev {
                Ev::Reasoning(t) if thoughts => yield chunk(json!([{"text": t, "thought": true}]), None, usage(&p, emitted)),
                Ev::Text { token, .. } => {
                    emitted += 1;
                    yield chunk(json!([{"text": token}]), None, usage(&p, emitted));
                }
                Ev::ToolEnd { index } => {
                    let t = &tool_calls[index];
                    yield chunk(json!([{"functionCall": {"name": t.name, "args": t.args_value()}}]), None, usage(&p, emitted));
                }
                _ => {}
            }
        }
        if p.choices[0].abort_after.is_some() {
            let u = p.usage_emitted(emitted as usize);
            p.complete(u, true);
            return;
        }
        let u = p.usage();
        let parts = if let Some(r) = &p.choices[0].refusal { json!([{"text": r}]) } else { json!([{"text": ""}]) };
        yield chunk(parts, Some(finish(p.choices[0].finish)), usage(&p, u.output));
        p.complete(u, false);
    };
    let mut r = if alt_sse {
        sse(chunks.map(|c| event(None, &c)))
    } else {
        // Without alt=sse the API streams one JSON array.
        let body = async_stream::stream! {
            let mut first = true;
            let mut chunks = std::pin::pin!(chunks);
            while let Some(c) = chunks.next().await {
                let prefix = if first { "[" } else { ",\r\n" };
                first = false;
                yield bytes::Bytes::from(format!("{prefix}{c}"));
            }
            yield bytes::Bytes::from(if first { "[]" } else { "]" });
        };
        bytes_stream(body, "application/json")
    };
    copy_headers(&hdr, &mut r);
    r
}

async fn count(ctx: Ctx, model: String, body: Bytes) -> Response {
    let body = match parse_json(Dialect::Gemini, &body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    // countTokens takes `contents` directly or a full `generateContentRequest`.
    let req = g(&body, "generateContentRequest", "generate_content_request")
        .cloned()
        .unwrap_or(body);
    let _ = ctx;
    match spec_from(&model, &req, "count_tokens") {
        Ok(spec) => {
            json(json!({"totalTokens": count_messages(&spec.messages) + spec.extra_input_tokens}))
        }
        Err(f) => f.render(Dialect::Gemini, ""),
    }
}

fn content_text(c: Option<&Value>) -> String {
    match c {
        Some(Value::String(s)) => s.clone(),
        Some(v) => parts_text(arr(v, "parts")).0,
        None => String::new(),
    }
}

async fn embed_content(
    state: AppState,
    ctx: Ctx,
    model: String,
    body: Bytes,
    batch: bool,
) -> Response {
    let body = match parse_json(Dialect::Gemini, &body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let reqs: Vec<Value> = if batch {
        arr(&body, "requests").to_vec()
    } else {
        vec![body.clone()]
    };
    if reqs.is_empty() {
        return Fault::bad_request(
            "* BatchEmbedContentsRequest.requests: at least one request is required",
        )
        .render(Dialect::Gemini, "");
    }
    let texts: Vec<String> = reqs
        .iter()
        .map(|r| content_text(r.get("content")))
        .collect();
    let tokens: u32 = texts.iter().map(|t| count_tokens(t)).sum();
    let mut adm =
        match admit_simple(&state, &ctx, "embeddings", &model, tokens, &texts.concat()).await {
            Ok(a) => a,
            Err(r) => return r,
        };
    let embs: Vec<Value> = reqs
        .iter()
        .zip(&texts)
        .map(|(r, t)| {
            let dims = g(r, "outputDimensionality", "output_dimensionality")
                .and_then(Value::as_u64)
                .map(|d| d as u32)
                .or(adm.profile.embedding_dimensions)
                .unwrap_or(3072) as usize;
            json!({"values": embed::embed(t, dims)})
        })
        .collect();
    adm.tracker.complete(
        Usage {
            input: tokens,
            ..Default::default()
        },
        false,
    );
    let mut r = if batch {
        json(json!({"embeddings": embs}))
    } else {
        json(json!({"embedding": embs[0]}))
    };
    adm.decorate(&mut r);
    r
}

/// Vertex AI `:predict` for text embeddings.
async fn predict(state: AppState, ctx: Ctx, model: String, body: Bytes) -> Response {
    let body = match parse_json(Dialect::Gemini, &body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let instances = arr(&body, "instances").to_vec();
    if instances.is_empty() {
        return Fault::bad_request("instances is required").render(Dialect::Gemini, "");
    }
    let texts: Vec<String> = instances
        .iter()
        .map(|i| {
            s(i, "content")
                .map(String::from)
                .unwrap_or_else(|| content_text(i.get("content")))
        })
        .collect();
    let tokens: u32 = texts.iter().map(|t| count_tokens(t)).sum();
    let mut adm =
        match admit_simple(&state, &ctx, "embeddings", &model, tokens, &texts.concat()).await {
            Ok(a) => a,
            Err(r) => return r,
        };
    let dims = body
        .get("parameters")
        .and_then(|p| g(p, "outputDimensionality", "output_dimensionality"))
        .and_then(Value::as_u64)
        .map(|d| d as u32)
        .or(adm.profile.embedding_dimensions)
        .unwrap_or(768) as usize;
    let preds: Vec<Value> = texts
        .iter()
        .map(|t| json!({"embeddings": {"values": embed::embed(t, dims), "statistics": {"token_count": count_tokens(t), "truncated": false}}}))
        .collect();
    adm.tracker.complete(
        Usage {
            input: tokens,
            ..Default::default()
        },
        false,
    );
    let mut r = json(
        json!({"predictions": preds, "metadata": {"billableCharacterCount": texts.iter().map(|t| t.len()).sum::<usize>()}}),
    );
    adm.decorate(&mut r);
    r
}

fn model_entry(name: &str) -> Value {
    json!({
        "name": format!("models/{name}"),
        "baseModelId": name,
        "version": "001",
        "displayName": name,
        "description": "simllm synthetic model",
        "inputTokenLimit": 1_048_576,
        "outputTokenLimit": 65_536,
        "supportedGenerationMethods": ["generateContent", "streamGenerateContent", "countTokens", "embedContent", "batchEmbedContents"],
    })
}

pub async fn list_models(State(state): State<AppState>) -> Response {
    let mut models = Vec::new();
    for p in state.profiles.load().iter() {
        models.push(model_entry(&p.name));
        for a in &p.aliases {
            models.push(model_entry(a));
        }
    }
    json(json!({"models": models}))
}

pub async fn get_model(State(state): State<AppState>, Path(name): Path<String>) -> Response {
    let found = state
        .profiles
        .load()
        .iter()
        .any(|p| p.name == name || p.aliases.contains(&name));
    if found {
        json(model_entry(&name))
    } else {
        Fault::new(
            404,
            format!("models/{name} is not found for API version v1beta."),
        )
        .render(Dialect::Gemini, "")
    }
}

/// GET on `/v1beta/models/{x}`: a model, or (with a `:`) not a GET method.
pub async fn beta_get(state: State<AppState>, Path(target): Path<String>) -> Response {
    get_model(
        state,
        Path(target.trim_start_matches("models/").to_string()),
    )
    .await
}
