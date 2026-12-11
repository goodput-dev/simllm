# Installation

Install SimLLM using pre-built binaries, Docker, or build from source.

## Pre-built Binaries

Each tagged release publishes one archive per target, named
`simllm-<tag>-<target>.tar.gz`, containing the `simllm` and `simllm-traffic`
binaries. Targets:

| Platform | `<target>` |
|---|---|
| Linux x86_64 (glibc) | `x86_64-unknown-linux-gnu` |
| Linux x86_64 (static, musl) | `x86_64-unknown-linux-musl` |
| macOS Apple Silicon | `aarch64-apple-darwin` |

Pick the tag from the [releases page](https://github.com/goodput-dev/simllm/releases), then:

```bash
TAG=v0.1.0                          # the release you want
TARGET=x86_64-unknown-linux-gnu     # from the table above
curl -LO https://github.com/goodput-dev/simllm/releases/download/$TAG/simllm-$TAG-$TARGET.tar.gz
curl -LO https://github.com/goodput-dev/simllm/releases/download/$TAG/SHA256SUMS.txt
sha256sum --ignore-missing -c SHA256SUMS.txt
tar xzf simllm-$TAG-$TARGET.tar.gz
sudo mv simllm simllm-traffic /usr/local/bin/
```

Every archive is also cosign-signed with an SBOM and SLSA provenance; see
[verifying a release](https://github.com/goodput-dev/simllm/blob/main/docs/PROVENANCE.md).
Other platforms (Linux ARM64, macOS Intel, Windows): build from source.

Verify the installation:

```bash
simllm --version
```

## Docker

No container image is published yet. Build one from the repository's Dockerfile:

```bash
docker build -f docker/Dockerfile -t simllm .
docker run -p 8080:8080 \
  -v $(pwd)/simllm.example.yaml:/etc/simllm/config.yaml \
  simllm
```

The image's default command is `simllm serve --config /etc/simllm/config.yaml`.

## Build from Source

### Prerequisites

- A recent stable Rust toolchain
- Cargo

### Build Steps

```bash
# Clone the repository
git clone https://github.com/goodput-dev/simllm
cd simllm

# Build in release mode (both binaries)
cargo build --release --bins

# The binaries are target/release/simllm and target/release/simllm-traffic
./target/release/simllm --version
```

### Development Build

For development with faster compile times:

```bash
cargo build
./target/debug/simllm --version
```

## Verify Installation

After installation, verify SimLLM is working:

```bash
# Check version
simllm --version

# Show help
simllm --help

# Start with example config
simllm serve --config simllm.example.yaml
```

## Next Steps

- [Quick Start](quickstart.md) - Run your first test
- [First Configuration](first-config.md) - Create a custom config
