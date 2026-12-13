# Endpoints and provider dialects

simllm answers in the wire format of each provider it imitates, so the official SDKs work against it unchanged. Every endpoint below goes through the same engine:

- profile resolution by model name
- auth (`server.api_keys`)
- rate limits
- the fault profile (HTTP errors, timeouts, mid-stream aborts, refusals)
- the latency profile (TTFT, inter-token latency, load drift)

Errors use each provider's own error body and rate-limit headers.

The last column names the official Python SDK each row is exercised with in CI, by the conformance suite in [`conformance/`](https://github.com/goodput-dev/simllm/tree/main/conformance), against a real `simllm` binary.

## Support matrix

| Provider / API | Endpoints | Streaming | Tools | Other features | SDK-tested with |
|---|---|---|---|---|---|
| **OpenAI chat** | `POST /v1/chat/completions` | SSE, `stream_options.include_usage` | yes, streamed argument deltas, `tool_choice`, `parallel_tool_calls` | `n`, `stop`, `logprobs`/`top_logprobs`, `response_format` (`json_object`, `json_schema`), `seed`, reasoning tokens, cached tokens | `openai` |
| **OpenAI completions** | `POST /v1/completions` | SSE | n/a | `echo`, legacy `logprobs` including prompt logprobs (`echo` + `max_tokens: 0`), vLLM-style `prompt_logprobs` | `openai` |
| **OpenAI responses** | `POST /v1/responses`, `GET`/`DELETE /v1/responses/{id}`, `GET /v1/responses/{id}/input_items` | SSE with `sequence_number` | function tools | `previous_response_id`, `instructions`, `text.format`, `reasoning`, `include: [message.output_text.logprobs]` | `openai` |
| **OpenAI embeddings** | `POST /v1/embeddings` | n/a | n/a | `dimensions`, `encoding_format: base64`; vectors are deterministic and similar texts score higher | `openai` |
| **OpenAI images** | `POST /v1/images/generations`, `/edits`, `/variations` | no | n/a | `url` (served by simllm) or `b64_json` PNGs, `size`, `n` | `openai` |
| **OpenAI audio** | `POST /v1/audio/speech`, `/transcriptions`, `/translations` | no | n/a | speech as `mp3`, `wav`, `pcm`; transcripts as `json`, `text`, `srt`, `vtt`, `verbose_json` | `openai` |
| **OpenAI moderations** | `POST /v1/moderations` | n/a | n/a | all current categories and scores | `openai` |
| **OpenAI files and batches** | `/v1/files` (upload, list, get, content, delete), `/v1/batches` (create, get, list, cancel) | n/a | n/a | batches run each JSONL line through the matching endpoint and write output and error files | `openai` |
| **OpenAI models** | `GET /v1/models`, `GET /v1/models/{id}` | n/a | n/a | profiles and their `aliases` | `openai` |
| **Rerank** (Cohere, Jina) | `POST /v1/rerank`, `/v2/rerank`, `/rerank` | n/a | n/a | `top_n`, `return_documents` | `cohere` |
| **Anthropic messages** | `POST /v1/messages`, `POST /v1/messages/count_tokens`, `GET /v1/models` | SSE (`message_start` … `message_stop`, `ping`, `input_json_delta`, `thinking_delta`) | yes, `tool_choice` | system prompts, `thinking`, `cache_control` (cache read/creation usage), `stop_sequences`, error events mid-stream | `anthropic` |
| **Gemini** (AI Studio) | `POST /v1beta/models/{m}:generateContent`, `:streamGenerateContent` (`alt=sse` or a JSON array), `:countTokens`, `:embedContent`, `:batchEmbedContents`, `GET /v1beta/models` | yes | function calling | `systemInstruction`, `generationConfig` (`responseSchema`, `stopSequences`, `candidateCount`, thinking), `usageMetadata` | `google-genai` |
| **Vertex AI** | `POST /v1/projects/{p}/locations/{l}/publishers/{google,anthropic}/models/{m}:{action}` (also `v1beta1`) | yes | yes | Gemini actions; `publishers/anthropic` uses `rawPredict`/`streamRawPredict` with the Anthropic body | `google-genai` (Vertex mode) |
| **Google OpenAI-compatible** (Gemini API, Vertex AI) | `/v1beta/openai/chat/completions`, `/embeddings`, `/images/generations`, `/models`; Vertex `/v1/projects/{p}/locations/{l}/endpoints/openapi/...` (also `/v1beta1`) | SSE, `stream_options.include_usage` | yes | the OpenAI wire format through the same handlers as `/v1`; the key or OAuth token is sent as `Authorization: Bearer`; `google/gemini-...` model names resolve by their last segment | `openai` (Gemini and Vertex `base_url`s) |
| **AWS Bedrock** | `POST /model/{id}/converse`, `/converse-stream`, `/invoke`, `/invoke-with-response-stream` | AWS event-stream framing (binary, CRC-checked) | `toolConfig` | SigV4 `Authorization` accepted but not verified; Anthropic, Titan/Cohere embedding and Llama `invoke` bodies; `x-amzn-errortype` errors | `boto3` (`bedrock-runtime`) |
| **Cohere** | `POST /v2/chat`, `/v1/chat`, `/v1/embed`, `/v2/embed` | v2 SSE events, v1 NDJSON | yes | `billed_units` usage | `cohere` |
| **Azure OpenAI** | `/openai/deployments/{deployment}/chat/completions`, `/completions`, `/embeddings`, `/images/generations`, `/audio/*`; `/openai/responses`; `/openai/v1/*` | yes | yes | requires `api-version` (404 without it, like Azure); `content_filter_results` and `prompt_filter_results`; `api-key` header | `openai` (`AzureOpenAI`) |
| **Ollama** | `POST /api/chat`, `/api/generate`, `/api/embed`, `/api/embeddings`; `GET /api/tags`, `/api/ps`, `/api/version`; `POST /api/show` | NDJSON (on by default, like Ollama) | yes | `think`, `format` (`json` or a schema), `options.num_predict`/`seed`/`stop` | `ollama` |

## Errors and rate-limit headers

Injected errors use the provider's error body and status. A request can force one with the `x-simllm-fault: <status>` header, and `server.api_keys`, `server.strict_models`, context windows and enforced rate limits produce them naturally.

| Dialect | Error body | Rate-limit headers |
|---|---|---|
| OpenAI | `{"error": {"message", "type", "param", "code"}}` | `x-ratelimit-limit-requests`, `x-ratelimit-remaining-requests`, `x-ratelimit-reset-requests` (and `-tokens`), `retry-after`, `retry-after-ms` |
| Azure OpenAI | as OpenAI, `code` is the status as a string | as OpenAI |
| Anthropic | `{"type": "error", "error": {"type", "message"}, "request_id"}`; 529 is `overloaded_error` | `anthropic-ratelimit-requests-*`, `anthropic-ratelimit-tokens-*`, `retry-after` |
| Gemini / Vertex | `{"error": {"code", "message", "status"}}`; retryable errors carry a `RetryInfo` detail | `retry-after` |
| Bedrock | `{"message"}` with an `x-amzn-errortype` header (`ThrottlingException`, `ValidationException`, ...); mid-stream errors are exception frames | `retry-after` |
| Cohere | `{"id", "message"}` | `retry-after` |
| Ollama | `{"error"}` | `retry-after` |

Profiles can inject 400, 401, 403, 404, 429, 500, 502, 503, 504 and 529 (`errors.http.<status>.base_prob`), each with optional load drift.

## Usage accounting

Each response reports usage in the provider's own fields:

- **Prompt and completion tokens.** simllm's tokenizer is deterministic and roughly GPT-like.
- **Cached prompt tokens.** These come from a per-profile prefix cache:
  - OpenAI reports them in `prompt_tokens_details.cached_tokens`.
  - Anthropic and Bedrock report `cache_read_input_tokens` and `cache_creation_input_tokens` when the request marks `cache_control` / `cachePoint`.
  - Gemini reports `cachedContentTokenCount`.
- **Reasoning tokens.** These come from the profile's `reasoning` block or the request's reasoning effort:
  - OpenAI: `completion_tokens_details.reasoning_tokens`
  - Responses API: `output_tokens_details.reasoning_tokens`
  - Gemini: `thoughtsTokenCount`

## Control headers

| Header | Direction | Meaning |
|---|---|---|
| `x-simllm-fault` | request | Comma-separated list of `abort`, `refusal`, `timeout`, or an HTTP status to return |
| `x-simllm-profile` | response | The profile that served the request |
| `x-simllm-replay: hit` | response | The response came from a `--replay` recording |
| `x-request-id` / `request-id` / `x-amzn-requestid` | response | The request id, in each provider's spelling |

## Model names

A request's `model` picks the profile in this order:

1. The profile with that exact name.
2. A profile listing the name in its `aliases`.
3. The name's last path segment, so `models/gemini-2.0-flash` and `projects/.../models/x` both work.
4. The name without an Ollama-style `:tag`.

If none of these match, the first profile answers, unless `server.strict_models` is set, in which case the request gets a 404. Responses echo the model name the client sent.

## Not yet served

These are tracked as issues:

- Speech output as opus, aac and flac ([#44](https://github.com/goodput-dev/simllm/issues/44))
- Anthropic Message Batches and Files APIs ([#45](https://github.com/goodput-dev/simllm/issues/45))
- OpenAI Realtime, Assistants, vector stores, fine-tuning and image streaming ([#46](https://github.com/goodput-dev/simllm/issues/46))
- Gemini cachedContents, files and Live API ([#47](https://github.com/goodput-dev/simllm/issues/47))
- Bedrock SigV4 verification, ApplyGuardrail and CountTokens ([#48](https://github.com/goodput-dev/simllm/issues/48))
