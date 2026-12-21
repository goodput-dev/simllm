# Changelog

All notable changes to simllm are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- `errors.timeout.hang_ms` and a `hang` profile, for testing how a gateway handles an upstream that never answers; the docs now cover 504 retries.
- `serve` lists every provider dialect in its startup banner.

### Changed

- The store waits briefly for its lock and explains which process holds it, instead of failing at once.
- `simllm bench` shows the real version in the dashboard header.
- Dependency updates, including `tower-http` 0.7.

## [0.2.1] - 2026-12-13

### Added

- Google's OpenAI-compatible endpoints for the Gemini API and Vertex AI.

### Fixed

- Load gauges are set at scrape time, and inter-token latency is recorded for streamed responses.

## [0.2.0] - 2026-12-13

### Added

- Full OpenAI surface (chat, completions, responses, embeddings, images, audio, moderations, files, batches, models) on a dialect-independent generation engine.
- Provider dialects for Gemini and Vertex AI, Bedrock, Cohere, Azure OpenAI and Ollama.
- Record and replay: `simllm proxy --record` and `simllm serve --replay`.
- OTLP GenAI trace emitter and a separate `prometheus.listen` listener.
- `simllm-traffic` applies scenario phases, retries and abandonment, and serves `/metrics`.
- `simllm bench` routes Portkey with headers, polls real server endpoints and can benchmark ultrallm.
- Docs: endpoint and dialect support table, fixtures, record/replay and GenAI traces.

### Fixed

- Request bodies are parsed with axum's JSON parser.
- `simllm-bench` no longer prints the generated master key in a test assertion.

## [0.1.0] - 2026-12-12

First public release.

### Added

- `simllm serve`: a synthetic OpenAI- and Anthropic-compatible provider with streaming, per-profile latency distributions, failure injection and refusals.
- `simllm-traffic`: traffic generator with personas, built-in scenarios and a terminal dashboard.
- `simllm fit` and `simllm proxy` for building provider profiles from real traffic.
- Signed release archives for Linux and macOS, an SBOM, SLSA provenance and the `ghcr.io/goodput-dev/simllm` image.

[Unreleased]: https://github.com/goodput-dev/simllm/compare/v0.2.1...HEAD
[0.2.1]: https://github.com/goodput-dev/simllm/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/goodput-dev/simllm/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/goodput-dev/simllm/releases/tag/v0.1.0
