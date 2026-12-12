# Installation

Install SimLLM using pre-built binaries, Docker, or build from source.

## Install script (Linux, macOS)

```bash
curl -fsSL https://raw.githubusercontent.com/goodput-dev/simllm/main/install.sh | sh
```

The script picks the archive for your OS and CPU, checks it against the published
`.sha256`, and installs `simllm` and `simllm-traffic` into `~/.local/bin`.
Environment variables: `INSTALL_DIR` (target directory), `SIMLLM_VERSION`
(a tag such as `v0.1.0`; default latest), `SIMLLM_LIBC` (`musl`, the default and
fully static, or `gnu`).

## Homebrew

```bash
brew install goodput-dev/tap/simllm
```

## Pre-built Binaries

Each tagged release publishes one archive per target, named
`simllm-<target>.tar.gz`, containing `simllm`, `simllm-traffic`, the licence,
the README and two example configs (`examples/simllm.demo.yaml`,
`examples/simllm.ci.yaml`). Every archive has a `.sha256` next to it.

| Platform | `<target>` |
|---|---|
| Linux x86_64 (glibc 2.35+) | `x86_64-unknown-linux-gnu` |
| Linux x86_64 (static, musl) | `x86_64-unknown-linux-musl` |
| Linux aarch64 (glibc 2.35+) | `aarch64-unknown-linux-gnu` |
| Linux aarch64 (static, musl) | `aarch64-unknown-linux-musl` |
| macOS Intel | `x86_64-apple-darwin` |
| macOS Apple Silicon | `aarch64-apple-darwin` |

```bash
TARGET=x86_64-unknown-linux-musl     # from the table above
curl -fLO https://github.com/goodput-dev/simllm/releases/latest/download/simllm-$TARGET.tar.gz
curl -fLO https://github.com/goodput-dev/simllm/releases/latest/download/simllm-$TARGET.tar.gz.sha256
sha256sum -c simllm-$TARGET.tar.gz.sha256      # macOS: shasum -a 256 -c
tar xzf simllm-$TARGET.tar.gz
mv simllm-$TARGET/simllm simllm-$TARGET/simllm-traffic ~/.local/bin/
```

Every archive is also cosign-signed with an SBOM and SLSA provenance; see
[verifying a release](https://github.com/goodput-dev/simllm/blob/main/docs/PROVENANCE.md).
Windows: build from source.

Verify the installation:

```bash
simllm --version
```

## Docker

A multi-arch image (linux/amd64, linux/arm64) is published to GHCR on every release:

```bash
docker run --rm -p 8080:8080 ghcr.io/goodput-dev/simllm                     # demo profiles
docker run --rm -p 8080:8080 -e SIMLLM_CONFIG=/etc/simllm/ci.yaml \
  ghcr.io/goodput-dev/simllm                                               # CI fault profiles
docker run --rm -p 8080:8080 -v "$PWD/simllm.yaml:/etc/simllm/config.yaml:ro" \
  ghcr.io/goodput-dev/simllm                                               # your own config
```

The image runs `simllm serve` with `SIMLLM_CONFIG=/etc/simllm/config.yaml` (the
demo config), has a `HEALTHCHECK` on `/health`, and also contains
`simllm-traffic`. To build it from source instead:
`docker build -f docker/Dockerfile -t simllm .`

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
