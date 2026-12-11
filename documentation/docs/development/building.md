# Building from Source

Build SimLLM from source code.

## Prerequisites

### Required

- **Rust 1.75+**: Install via [rustup](https://rustup.rs/)
- **Git**: For cloning the repository
- **C compiler**: For some dependencies (gcc/clang)

### Optional

- **Docker**: For container builds
- **Make**: For convenience commands
- **Python 3**: For documentation

### Install Rust

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source $HOME/.cargo/env
rustup update
```

### Verify Installation

```bash
rustc --version
# rustc 1.75.0 (82e1608df 2023-12-21)

cargo --version
# cargo 1.75.0 (1d8b05cdd 2023-11-20)
```

## Clone Repository

```bash
git clone https://github.com/goodput-dev/simllm.git
cd simllm
```

## Build

### Debug Build

```bash
cargo build
```

Binary: `target/debug/simllm`

### Release Build

```bash
cargo build --release
```

Binaries: `target/release/simllm` and `target/release/simllm-traffic`.

### Build a Single Binary

```bash
cargo build --release --bin simllm
cargo build --release --bin simllm-traffic
```

### Build All Targets

```bash
cargo build --all-targets --workspace
```

## Build Options

### Target Platforms

```bash
# List available targets
rustup target list

# Add target
rustup target add x86_64-unknown-linux-musl

# Build for specific target
cargo build --target x86_64-unknown-linux-musl --release
```

### Cross-Compilation

```bash
# Install cross
cargo install cross

# Build for different platforms
cross build --target aarch64-unknown-linux-gnu --release
cross build --target x86_64-unknown-linux-musl --release
```

## Testing

### Run Tests

```bash
# All tests
cargo test

# Specific package
cargo test -p simllm-core

# Specific test
cargo test test_lognormal_distribution

# With output
cargo test -- --nocapture

# Release mode tests
cargo test --release
```

### Test Coverage

```bash
# Install llvm-cov
cargo install cargo-llvm-cov

# Generate coverage
cargo llvm-cov --html
# Report at target/llvm-cov/html/index.html
```

## Linting

### Clippy

```bash
# Run clippy
cargo clippy

# With all targets
cargo clippy --all-targets

# Treat warnings as errors
cargo clippy -- -D warnings
```

### Format

```bash
# Check formatting
cargo fmt -- --check

# Fix formatting
cargo fmt
```

## Documentation

### Build Docs

```bash
# Build documentation
cargo doc

# Open in browser
cargo doc --open

# Include private items
cargo doc --document-private-items
```

### User Documentation

```bash
cd documentation
pip install -r requirements.txt
mkdocs build
# Output in documentation/site/
```

## Docker Build

### Using Dockerfile

The image is built from `docker/Dockerfile` (multi-stage: `rust:1.75-slim`
builder → `debian:bookworm-slim` runtime, non-root `simllm` user):

```bash
docker build -t simllm:local -f docker/Dockerfile .
```

### Multi-Stage Build

```dockerfile
# Build stage
FROM rust:1.75-slim AS builder

WORKDIR /app
COPY . .

RUN cargo build --release

# Runtime stage
FROM debian:bookworm-slim

RUN apt-get update && apt-get install -y ca-certificates && rm -rf /var/lib/apt/lists/*

COPY --from=builder /app/target/release/simllm /usr/local/bin/

RUN useradd -r -s /bin/false simllm
USER simllm

ENTRYPOINT ["simllm"]
```

### Multi-Architecture

```bash
# Enable buildx
docker buildx create --use

# Build for multiple platforms
docker buildx build \
  --platform linux/amd64,linux/arm64 \
  -f docker/Dockerfile \
  -t simllm:latest \
  --push .
```

## Static Binary (Linux)

### Using musl

```bash
# Add target
rustup target add x86_64-unknown-linux-musl

# Install musl tools
apt-get install musl-tools

# Build static binary
cargo build --target x86_64-unknown-linux-musl --release
```

### Verify Static Linking

```bash
ldd target/x86_64-unknown-linux-musl/release/simllm
# not a dynamic executable
```

## Optimization

### Release Profile

A release build (`cargo build --release`) applies Cargo's optimized profile. If
you want to tune size/speed further for your own builds, you can add a
`[profile.release]` section to the workspace `Cargo.toml`, for example:

```toml
[profile.release]
opt-level = 3
lto = true
codegen-units = 1
strip = true
```

### Binary Size

```bash
# Check size
ls -lh target/release/simllm

# Strip symbols (if not done by profile)
strip target/release/simllm

# Use UPX compression (optional)
upx --best target/release/simllm
```

### Compile Time

```bash
# Use faster linker
# .cargo/config.toml
[target.x86_64-unknown-linux-gnu]
linker = "clang"
rustflags = ["-C", "link-arg=-fuse-ld=lld"]

# Incremental builds
CARGO_INCREMENTAL=1 cargo build
```

## Development Tools

### Install Recommended Tools

```bash
# Formatters and linters
rustup component add rustfmt clippy

# Faster linker
cargo install lld

# Coverage
cargo install cargo-llvm-cov

# Benchmarking
cargo install cargo-criterion

# Cross-compilation
cargo install cross

# Watch mode
cargo install cargo-watch
```

### Watch Mode

```bash
# Rebuild on changes
cargo watch -x build

# Run tests on changes
cargo watch -x test

# Run the server with config on changes
cargo watch -x 'run -- serve --config simllm.example.yaml'
```

## Benchmarking

### Run Benchmarks

```bash
cargo bench
```

### Criterion Benchmarks

```rust
// benches/distribution.rs
use criterion::{criterion_group, criterion_main, Criterion};

fn benchmark_lognormal(c: &mut Criterion) {
    let dist = LogNormal::from_percentiles(200.0, 500.0);
    let mut rng = rand::thread_rng();

    c.bench_function("lognormal_sample", |b| {
        b.iter(|| dist.sample(&mut rng))
    });
}

criterion_group!(benches, benchmark_lognormal);
criterion_main!(benches);
```

## Troubleshooting

### Build Errors

```bash
# Clean and rebuild
cargo clean
cargo build

# Update dependencies
cargo update

# Check for outdated dependencies
cargo outdated
```

### Linking Errors

```bash
# Install system dependencies
apt-get install build-essential pkg-config libssl-dev

# macOS
brew install openssl
export OPENSSL_DIR=$(brew --prefix openssl)
```

### Memory Issues

```bash
# Reduce parallelism
cargo build -j 2

# Use release mode for faster builds
cargo build --release
```

## Continuous Integration

SimLLM's CI (`.github/workflows/ci.yml`) runs three jobs: **lint** (fmt +
clippy), **test** (`cargo test --all-features --workspace`), and **security**
(`cargo-deny check` — RUSTSEC advisories, license allow-list, banned crates, and
source provenance, configured in `deny.toml`). CodeQL (`codeql.yml`) and OpenSSF
Scorecard (`scorecard.yml`) run separately, and releases are signed/attested via
`release.yml`.

### GitHub Actions (matches the repo)

```yaml
name: CI

on:
  push:
    branches: [main]
  pull_request:
    branches: [main]

jobs:
  lint:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
      - uses: dtolnay/rust-toolchain@stable
        with:
          components: clippy, rustfmt
      - uses: Swatinem/rust-cache@v2
      - run: cargo fmt --all -- --check
      - run: cargo clippy --all-targets --all-features -- -D warnings

  test:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
      - uses: dtolnay/rust-toolchain@stable
      - uses: Swatinem/rust-cache@v2
      - run: cargo test --all-features --workspace

  security:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
      - uses: EmbarkStudios/cargo-deny-action@v2
        with:
          command: check
```

### Build Artifacts

```yaml
      - name: Upload binary
        uses: actions/upload-artifact@v3
        with:
          name: simllm
          path: target/release/simllm
```
