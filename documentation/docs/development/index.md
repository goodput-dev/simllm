# Development

Contribute to SimLLM development.

## Overview

SimLLM is written in Rust and organized as a Cargo workspace of focused crates.
It produces two binaries:

- `simllm` — the server (and `bench`, `fit`, `proxy` subcommands), from `crates/simllm-server`
- `simllm-traffic` — the traffic generator, from `crates/simllm-traffic`

## Crate Structure

```
simllm/
├── Cargo.toml              # Workspace root
└── crates/
    ├── simllm-core/        # Core types, distributions, config
    ├── simllm-store/       # Persistence layer
    ├── simllm-generator/   # Response generation engine
    ├── simllm-ipc/         # Inter-process communication
    ├── simllm-telemetry/   # Prometheus metrics + OpenTelemetry tracing
    ├── simllm-server/      # HTTP server + CLI (bin: simllm)
    ├── simllm-bench/       # Built-in load-testing benchmark
    ├── simllm-fitter/      # Profile fitting from trace data
    ├── simllm-proxy/       # Capture proxy for learning profiles
    └── simllm-traffic/     # Traffic generator with TUI (bin: simllm-traffic)
```

## Sections

| Section | Description |
|---------|-------------|
| [Contributing](contributing.md) | How to contribute |
| [Building](building.md) | Build from source |
| [Roadmap](roadmap.md) | Project roadmap |

## Quick Start

```bash
# Clone
git clone https://github.com/goodput-dev/simllm.git
cd simllm

# Build (produces simllm and simllm-traffic)
cargo build --release

# Run tests
cargo test

# Run the server
./target/release/simllm serve --config simllm.example.yaml
```

## Tech Stack

| Component | Technology |
|-----------|------------|
| Language | Rust (edition per workspace) |
| HTTP Server | axum |
| Serialization | serde, serde_yaml, serde_json |
| Metrics | `metrics` + `metrics-exporter-prometheus` |
| Tracing | tracing, opentelemetry |
| Distributions | rand, rand_distr |
| TUI | (traffic generator dashboard) |

## Trust & Supply Chain

SimLLM is built to be a *verifiable* test dependency: a single dependency-light
binary with no phone-home, plus cosign-signed releases, a CycloneDX SBOM, and
SLSA build provenance. Supply-chain posture is gated in CI by `cargo-deny`
(RUSTSEC advisories + license allow-list + source provenance), CodeQL, and
OpenSSF Scorecard. See
[`SECURITY.md`](https://github.com/goodput-dev/simllm/blob/main/SECURITY.md) and
[`docs/PROVENANCE.md`](https://github.com/goodput-dev/simllm/blob/main/docs/PROVENANCE.md).
