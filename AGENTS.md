# AGENTS.md

simllm is a synthetic, fully offline LLM provider for testing gateways and clients: realistic streaming, latency, refusals and errors behind OpenAI, Anthropic, Gemini, Bedrock, Cohere, Azure and Ollama compatible endpoints.

## Commands

These are the commands CI runs (`.github/workflows/ci.yml`), with the latest stable Rust:

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features --workspace
cargo deny check                      # licences, advisories, sources (deny.toml)
```

SDK conformance suite (official provider SDKs, pinned, against a local simllm):

```bash
cargo build -p simllm-server --bin simllm
pip install -r conformance/requirements.txt
python -m pytest conformance -v
```

Run the server locally: `cargo run -p simllm-server --bin simllm -- serve --config simllm.example.yaml`.

## Project layout

- `crates/simllm-server`: the `simllm` binary; HTTP router, one module per provider dialect (`src/dialects/`), the request engine (`src/engine/`), integration tests in `tests/`.
- `crates/simllm-core`: config, provider profiles, distributions and API types.
- `crates/simllm-generator`: token streams, timing and synthetic content.
- `crates/simllm-traffic`: the `simllm-traffic` load generator and its dashboard.
- `crates/simllm-bench`: `simllm bench`, load testing against a gateway.
- `crates/simllm-proxy`: capture proxy that records real traffic for profile fitting and replay.
- `crates/simllm-fitter`: `simllm fit`, turns traces into a profile YAML.
- `crates/simllm-telemetry`, `crates/simllm-store`, `crates/simllm-ipc`: Prometheus/OpenTelemetry wiring, the sled-backed store, worker pool messaging.
- `conformance/`: pytest suite using the real provider SDKs.
- `docs/`: short reference notes linked from the README. `documentation/`: MkDocs sources.
- `examples/`: demo and CI configs. `docker/`: Dockerfiles and compose templates. `scripts/screenshots/`: regenerates the images in `docs/assets/`.

## Conventions

- Errors go back in each provider's own wire format: build a `Fault` (`crates/simllm-server/src/engine/fault.rs`) and render it for the request's dialect; don't return ad hoc JSON.
- Output must stay deterministic for a given seed (`server.seed`, `server.seed_from_request`): draw randomness from the request's RNG, not `rand::rng()`.
- A new endpoint or wire-format change needs a test in `conformance/` using the official SDK, not only a Rust test.
- Commit messages use `<type>: <description>` with `feat`, `fix`, `docs`, `test`, `refactor`, `perf` or `chore` (`documentation/docs/development/contributing.md`).
- Update the docs page that describes any behaviour you change.

## What not to touch

- `.github/workflows/release.yml`, `docker/Dockerfile.release`, `install.sh` and signing or provenance steps: they publish signed releases and need maintainer secrets.
- `Cargo.lock`, except when your change adds or updates a dependency.
- `deny.toml` ignores and allow-lists, unless the issue asks for it.
- Images in `docs/assets/`: regenerate them with `scripts/screenshots/run.sh` rather than editing.
- README claims and positioning: open an issue instead.

## Picking work

- Issues ready for agents: https://github.com/goodput-dev/simllm/issues?q=is%3Aissue+is%3Aopen+label%3Aagent-ready
- Project board: https://github.com/orgs/goodput-dev/projects/1
- Comment on the issue to claim it before starting. One issue per PR.
- Run the format, lint and test commands above (and the conformance suite if you touched an endpoint) before opening a PR.
