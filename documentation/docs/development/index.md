# Development

Contribute to SimLLM development.

## Overview

SimLLM is written in Rust and organized as a Cargo workspace with multiple crates.

## Crate Structure

```
simllm/
├── Cargo.toml              # Workspace root
├── crates/
│   ├── simllm-core/        # Core types and config
│   ├── simllm-store/       # Persistence (sled)
│   ├── simllm-generator/   # Token generation
│   ├── simllm-ipc/         # Worker pool
│   ├── simllm-server/      # HTTP server (axum)
│   └── simllm-telemetry/   # Observability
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
git clone https://github.com/example/simllm
cd simllm

# Build
cargo build --release

# Run tests
cargo test

# Run
./target/release/simllm --config simllm.example.yaml
```

## Tech Stack

| Component | Technology |
|-----------|------------|
| Language | Rust |
| HTTP Server | axum |
| Persistence | sled |
| Serialization | serde, serde_json |
| Metrics | metrics, prometheus |
| Tracing | tracing, opentelemetry |
| Distributions | rand, rand_distr |
