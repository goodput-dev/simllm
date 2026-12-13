//! Images (generations, edits, variations) and audio (speech, transcriptions,
//! translations). Outputs are real, decodable files: PNG images, WAV/PCM audio
//! with a quiet tone, and MP3 made of silent MPEG frames.

use std::collections::HashMap;
use std::io::Write as _;

use axum::{
    body::Bytes,
    extract::{Multipart, Path, Query, State},
    http::{HeaderMap, HeaderValue},
    response::{IntoResponse, Response},
};
use base64::Engine as _;
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use serde_json::{json, Value};

use super::common::*;
use super::openai::{admit_simple, Q};
use crate::engine::util::{count_tokens, hash_str, now_secs};
use crate::engine::{parse_json, Dialect, Fault, Usage};
use crate::state::AppState;
use simllm_generator::ContentGenerator;

// ---------------------------------------------------------------------------
// PNG
// ---------------------------------------------------------------------------

fn crc_chunk(out: &mut Vec<u8>, kind: &[u8], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let mut h = crc32fast::Hasher::new();
    h.update(kind);
    h.update(data);
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    out.extend_from_slice(&h.finalize().to_be_bytes());
}

/// A `w`x`h` RGB PNG: a two-colour diagonal split derived from `seed`.
pub fn png(seed: u64, w: u32, h: u32) -> Vec<u8> {
    let c1 = [(seed >> 8) as u8, (seed >> 16) as u8, (seed >> 24) as u8];
    let c2 = [(seed >> 32) as u8, (seed >> 40) as u8, (seed >> 48) as u8];
    let mut raw = Vec::with_capacity(((w * 3 + 1) * h) as usize);
    for y in 0..h {
        raw.push(0u8);
        for x in 0..w {
            let c = if (x as u64 * h as u64) < (y as u64 * w as u64) {
                c1
            } else {
                c2
            };
            raw.extend_from_slice(&c);
        }
    }
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    let _ = z.write_all(&raw);
    let data = z.finish().unwrap_or_default();
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    crc_chunk(&mut out, b"IHDR", &ihdr);
    crc_chunk(&mut out, b"IDAT", &data);
    crc_chunk(&mut out, b"IEND", &[]);
    out
}

fn parse_size(size: Option<&str>) -> Result<(u32, u32), Fault> {
    match size {
        None | Some("auto") => Ok((1024, 1024)),
        Some(s) => {
            let (w, h) = s
                .split_once('x')
                .and_then(|(w, h)| Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?)))
                .ok_or_else(|| Fault::bad_request(format!("Invalid size '{s}'.")).param("size"))?;
            if w == 0 || h == 0 || w > 4096 || h > 4096 {
                return Err(Fault::bad_request(format!("Invalid size '{s}'.")).param("size"));
            }
            Ok((w, h))
        }
    }
}

/// GET /simllm/images/{seed}/{w}x{h}.png: the image behind a `url` response.
pub async fn image_file(Path((seed, file)): Path<(u64, String)>) -> Response {
    let dims = file.trim_end_matches(".png");
    match parse_size(Some(dims)) {
        Ok((w, h)) => {
            let mut r = png(seed, w, h).into_response();
            r.headers_mut()
                .insert("content-type", HeaderValue::from_static("image/png"));
            r
        }
        Err(f) => f.render(Dialect::OpenAI, ""),
    }
}

struct ImageReq {
    model: String,
    prompt: String,
    n: u32,
    size: Option<String>,
    response_format: Option<String>,
}

async fn images_common(state: AppState, ctx: Ctx, req: ImageReq, op: &'static str) -> Response {
    let (w, h) = match parse_size(req.size.as_deref()) {
        Ok(d) => d,
        Err(f) => return f.render(ctx.dialect, ""),
    };
    if req.n == 0 || req.n > 10 {
        return Fault::bad_request("n must be between 1 and 10.")
            .param("n")
            .render(ctx.dialect, "");
    }
    let tokens = count_tokens(&req.prompt);
    let mut adm = match admit_simple(&state, &ctx, op, &req.model, tokens, &req.prompt).await {
        Ok(a) => a,
        Err(r) => return r,
    };
    let gpt_image = req.model.starts_with("gpt-image");
    let b64 = gpt_image || req.response_format.as_deref() == Some("b64_json");
    let data: Vec<Value> = (0..req.n)
        .map(|i| {
            let seed = hash_str(&format!("{}\u{0}{}\u{0}{i}", req.model, req.prompt));
            let mut d = json!({"revised_prompt": req.prompt});
            if b64 {
                d["b64_json"] =
                    json!(base64::engine::general_purpose::STANDARD.encode(png(seed, w, h)));
            } else {
                d["url"] = json!(format!("{}/simllm/images/{seed}/{w}x{h}.png", ctx.base_url));
            }
            d
        })
        .collect();
    let mut out = json!({"created": now_secs(), "data": data});
    let image_tokens = req.n * 1056;
    if gpt_image {
        out["usage"] = json!({
            "input_tokens": tokens, "output_tokens": image_tokens, "total_tokens": tokens + image_tokens,
            "input_tokens_details": {"text_tokens": tokens, "image_tokens": 0},
        });
        out["background"] = json!("opaque");
        out["output_format"] = json!("png");
        out["size"] = json!(format!("{w}x{h}"));
    }
    adm.tracker.complete(
        Usage {
            input: tokens,
            output: image_tokens,
            ..Default::default()
        },
        false,
    );
    let mut r = json(out);
    adm.decorate(&mut r);
    r
}

pub async fn image_generations(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Q,
    body: Bytes,
) -> Response {
    image_generations_impl(state, Ctx::new(Dialect::OpenAI, headers, q), body).await
}

pub async fn image_generations_impl(state: AppState, ctx: Ctx, body: Bytes) -> Response {
    let body = match parse_json(ctx.dialect, &body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let Some(prompt) = s(&body, "prompt") else {
        return Fault::bad_request("Missing required parameter: 'prompt'.")
            .param("prompt")
            .render(ctx.dialect, "");
    };
    let req = ImageReq {
        model: ctx.model(&body).unwrap_or_else(|| "dall-e-2".into()),
        prompt: prompt.to_string(),
        n: u32_of(&body, "n").unwrap_or(1),
        size: s(&body, "size").map(String::from),
        response_format: s(&body, "response_format").map(String::from),
    };
    images_common(state, ctx, req, "image_generation").await
}

/// Text fields and files of a multipart form.
pub struct Form {
    pub fields: HashMap<String, String>,
    pub files: Vec<(String, String, Bytes)>,
}

pub async fn read_form(mut mp: Multipart) -> Result<Form, Fault> {
    let mut form = Form {
        fields: HashMap::new(),
        files: Vec::new(),
    };
    loop {
        match mp.next_field().await {
            Ok(Some(field)) => {
                let name = field.name().unwrap_or("").to_string();
                let filename = field.file_name().map(String::from);
                let data = field
                    .bytes()
                    .await
                    .map_err(|e| Fault::bad_request(format!("Invalid multipart body: {e}")))?;
                match filename {
                    Some(f) => form.files.push((name, f, data)),
                    None => {
                        form.fields
                            .insert(name, String::from_utf8_lossy(&data).to_string());
                    }
                }
            }
            Ok(None) => return Ok(form),
            Err(e) => return Err(Fault::bad_request(format!("Invalid multipart body: {e}"))),
        }
    }
}

pub async fn image_edits(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Q,
    mp: Multipart,
) -> Response {
    image_form_impl(
        state,
        Ctx::new(Dialect::OpenAI, headers, q),
        mp,
        "image_edit",
    )
    .await
}

pub async fn image_variations(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Q,
    mp: Multipart,
) -> Response {
    image_form_impl(
        state,
        Ctx::new(Dialect::OpenAI, headers, q),
        mp,
        "image_variation",
    )
    .await
}

pub async fn image_form_impl(
    state: AppState,
    ctx: Ctx,
    mp: Multipart,
    op: &'static str,
) -> Response {
    let form = match read_form(mp).await {
        Ok(f) => f,
        Err(f) => return f.render(ctx.dialect, ""),
    };
    if !form.files.iter().any(|(n, _, _)| n.starts_with("image")) {
        return Fault::bad_request("Missing required parameter: 'image'.")
            .param("image")
            .render(ctx.dialect, "");
    }
    let prompt = form.fields.get("prompt").cloned().unwrap_or_default();
    if op == "image_edit" && prompt.is_empty() {
        return Fault::bad_request("Missing required parameter: 'prompt'.")
            .param("prompt")
            .render(ctx.dialect, "");
    }
    let image_hash = form
        .files
        .iter()
        .map(|(_, _, d)| hash_str(&String::from_utf8_lossy(d)))
        .fold(0, |a, b| a ^ b);
    let req = ImageReq {
        model: ctx
            .model
            .clone()
            .or(form.fields.get("model").cloned())
            .unwrap_or_else(|| "dall-e-2".into()),
        prompt: format!("{prompt} {image_hash:x}"),
        n: form
            .fields
            .get("n")
            .and_then(|n| n.parse().ok())
            .unwrap_or(1),
        size: form.fields.get("size").cloned(),
        response_format: form.fields.get("response_format").cloned(),
    };
    images_common(state, ctx, req, op).await
}

// ---------------------------------------------------------------------------
// Audio
// ---------------------------------------------------------------------------

const RATE: u32 = 24_000;

fn tone(seconds: f64, seed: u64) -> Vec<i16> {
    let n = (seconds * RATE as f64) as usize;
    let freq = 220.0 + (seed % 440) as f64;
    (0..n)
        .map(|i| {
            ((i as f64 * freq * 2.0 * std::f64::consts::PI / RATE as f64).sin() * 1500.0) as i16
        })
        .collect()
}

pub fn wav(samples: &[i16]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

/// MPEG-1 Layer III, 128 kbit/s, 44.1 kHz, mono frames with no audio data:
/// every decoder plays them as silence. One frame is 1152 samples (26 ms).
fn mp3_silence(seconds: f64) -> Vec<u8> {
    let frames = ((seconds * 44_100.0) / 1152.0).ceil().max(1.0) as usize;
    let mut frame = vec![0u8; 417];
    frame[..4].copy_from_slice(&[0xFF, 0xFB, 0x90, 0xC4]);
    let mut out = Vec::with_capacity(frames * 417);
    for _ in 0..frames {
        out.extend_from_slice(&frame);
    }
    out
}

pub async fn speech(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Q,
    body: Bytes,
) -> Response {
    speech_impl(state, Ctx::new(Dialect::OpenAI, headers, q), body).await
}

pub async fn speech_impl(state: AppState, ctx: Ctx, body: Bytes) -> Response {
    let body = match parse_json(ctx.dialect, &body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let Some(input) = s(&body, "input") else {
        return Fault::bad_request("Missing required parameter: 'input'.")
            .param("input")
            .render(ctx.dialect, "");
    };
    if s(&body, "voice").is_none() {
        return Fault::bad_request("Missing required parameter: 'voice'.")
            .param("voice")
            .render(ctx.dialect, "");
    }
    let fmt = s(&body, "response_format").unwrap_or("mp3");
    let content_type = match fmt {
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "pcm" => "audio/pcm",
        other => {
            return Fault::bad_request(format!(
                "simllm synthesises 'mp3', 'wav' and 'pcm' speech; '{other}' is not supported."
            ))
            .param("response_format")
            .render(ctx.dialect, "")
        }
    };
    let model = ctx.model(&body).unwrap_or_else(|| "tts-1".into());
    let tokens = count_tokens(input);
    let mut adm = match admit_simple(&state, &ctx, "text_to_speech", &model, tokens, input).await {
        Ok(a) => a,
        Err(r) => return r,
    };
    let speed = body
        .get("speed")
        .and_then(Value::as_f64)
        .unwrap_or(1.0)
        .clamp(0.25, 4.0);
    let words = input.split_whitespace().count().max(1) as f64;
    let seconds = (words * 0.35 / speed).max(0.5);
    let seed = hash_str(input);
    let bytes = match fmt {
        "mp3" => mp3_silence(seconds),
        "wav" => wav(&tone(seconds, seed)),
        _ => tone(seconds, seed)
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect(),
    };
    adm.tracker.complete(
        Usage {
            input: tokens,
            ..Default::default()
        },
        false,
    );
    let mut r = bytes.into_response();
    r.headers_mut()
        .insert("content-type", HeaderValue::from_static(content_type));
    adm.decorate(&mut r);
    r
}

fn audio_seconds(data: &[u8]) -> f64 {
    if data.len() > 44 && &data[..4] == b"RIFF" && &data[8..12] == b"WAVE" {
        let rate = u32::from_le_bytes([data[24], data[25], data[26], data[27]]).max(1) as f64;
        let block = u16::from_le_bytes([data[32], data[33]]).max(1) as f64;
        return ((data.len() - 44) as f64 / block / rate).max(0.1);
    }
    // Compressed audio: assume 128 kbit/s.
    (data.len() as f64 / 16_000.0).max(0.1)
}

fn ts(t: f64, sep: char) -> String {
    let ms = (t * 1000.0).round() as u64;
    format!(
        "{:02}:{:02}:{:02}{sep}{:03}",
        ms / 3_600_000,
        (ms / 60_000) % 60,
        (ms / 1000) % 60,
        ms % 1000
    )
}

pub async fn transcriptions(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Q,
    mp: Multipart,
) -> Response {
    transcribe_impl(
        state,
        Ctx::new(Dialect::OpenAI, headers, q),
        mp,
        "transcribe",
    )
    .await
}

pub async fn translations(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Q,
    mp: Multipart,
) -> Response {
    transcribe_impl(
        state,
        Ctx::new(Dialect::OpenAI, headers, q),
        mp,
        "translate",
    )
    .await
}

pub async fn transcribe_impl(
    state: AppState,
    ctx: Ctx,
    mp: Multipart,
    task: &'static str,
) -> Response {
    let form = match read_form(mp).await {
        Ok(f) => f,
        Err(f) => return f.render(ctx.dialect, ""),
    };
    let Some((_, _, data)) = form.files.iter().find(|(n, _, _)| n == "file") else {
        return Fault::bad_request("Missing required parameter: 'file'.")
            .param("file")
            .render(ctx.dialect, "");
    };
    let model = ctx
        .model
        .clone()
        .or(form.fields.get("model").cloned())
        .unwrap_or_else(|| "whisper-1".into());
    let seconds = audio_seconds(data);
    let words = ((seconds * 2.5).round() as u32).max(1);
    let seed = hash_str(&format!("{:x}", crc32fast::hash(data)));
    let text = ContentGenerator::new().generate(&mut ChaCha8Rng::seed_from_u64(seed), words);
    let op = if task == "transcribe" {
        "transcription"
    } else {
        "translation"
    };
    let mut adm = match admit_simple(&state, &ctx, op, &model, 0, &text).await {
        Ok(a) => a,
        Err(r) => return r,
    };
    let out_tokens = count_tokens(&text);
    adm.tracker.complete(
        Usage {
            output: out_tokens,
            ..Default::default()
        },
        false,
    );
    let fmt = form
        .fields
        .get("response_format")
        .map(String::as_str)
        .unwrap_or("json");
    let ws: Vec<&str> = text.split_whitespace().collect();
    let per = seconds / ws.len().max(1) as f64;
    let mut r = match fmt {
        "text" => text.clone().into_response(),
        "srt" | "vtt" => {
            let sep = if fmt == "srt" { ',' } else { '.' };
            let mut out = if fmt == "vtt" {
                "WEBVTT\n\n".to_string()
            } else {
                String::new()
            };
            for (i, chunk) in ws.chunks(12).enumerate() {
                let start = i as f64 * 12.0 * per;
                let end = (start + chunk.len() as f64 * per).min(seconds);
                if fmt == "srt" {
                    out.push_str(&format!("{}\n", i + 1));
                }
                out.push_str(&format!(
                    "{} --> {}\n{}\n\n",
                    ts(start, sep),
                    ts(end, sep),
                    chunk.join(" ")
                ));
            }
            out.into_response()
        }
        "verbose_json" => {
            let segments: Vec<Value> = ws
                .chunks(12)
                .enumerate()
                .map(|(i, chunk)| {
                    let start = i as f64 * 12.0 * per;
                    json!({"id": i, "seek": 0, "start": start, "end": (start + chunk.len() as f64 * per).min(seconds),
                        "text": format!(" {}", chunk.join(" ")), "tokens": [], "temperature": 0.0,
                        "avg_logprob": -0.25, "compression_ratio": 1.2, "no_speech_prob": 0.01})
                })
                .collect();
            let mut v = json!({"task": task, "language": form.fields.get("language").cloned().unwrap_or_else(|| "english".into()),
                "duration": seconds, "text": text, "segments": segments});
            if form
                .fields
                .keys()
                .any(|k| k.starts_with("timestamp_granularities"))
                && form.fields.values().any(|v| v == "word")
            {
                v["words"] = ws
                    .iter()
                    .enumerate()
                    .map(|(i, w)| json!({"word": w, "start": i as f64 * per, "end": (i + 1) as f64 * per}))
                    .collect();
            }
            json(v)
        }
        _ => json(
            json!({"text": text, "usage": {"type": "duration", "seconds": seconds.ceil() as u64}}),
        ),
    };
    adm.decorate(&mut r);
    r
}
