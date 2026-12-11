# Installation

Install SimLLM using pre-built binaries, Docker, or build from source.

## Pre-built Binaries

Download the latest release for your platform:

=== "Linux (x86_64)"

    ```bash
    curl -LO https://github.com/goodput-dev/simllm/releases/latest/download/simllm-linux-amd64
    chmod +x simllm-linux-amd64
    mv simllm-linux-amd64 /usr/local/bin/simllm
    ```

=== "Linux (ARM64)"

    ```bash
    curl -LO https://github.com/goodput-dev/simllm/releases/latest/download/simllm-linux-arm64
    chmod +x simllm-linux-arm64
    mv simllm-linux-arm64 /usr/local/bin/simllm
    ```

=== "macOS (Apple Silicon)"

    ```bash
    curl -LO https://github.com/goodput-dev/simllm/releases/latest/download/simllm-darwin-arm64
    chmod +x simllm-darwin-arm64
    mv simllm-darwin-arm64 /usr/local/bin/simllm
    ```

=== "macOS (Intel)"

    ```bash
    curl -LO https://github.com/goodput-dev/simllm/releases/latest/download/simllm-darwin-amd64
    chmod +x simllm-darwin-amd64
    mv simllm-darwin-amd64 /usr/local/bin/simllm
    ```

Verify the installation:

```bash
simllm --version
```

## Docker

Pull the official Docker image:

```bash
docker pull simllm/simllm:latest
```

Run with a configuration file:

```bash
docker run -p 8080:8080 \
  -v $(pwd)/simllm.yaml:/config/simllm.yaml \
  simllm/simllm:latest \
  --config /config/simllm.yaml
```

## Build from Source

### Prerequisites

- Rust 1.75 or later
- Cargo

### Build Steps

```bash
# Clone the repository
git clone https://github.com/goodput-dev/simllm
cd simllm

# Build in release mode
cargo build --release

# The binary is at target/release/simllm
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
simllm --config simllm.example.yaml
```

## Next Steps

- [Quick Start](quickstart.md) - Run your first test
- [First Configuration](first-config.md) - Create a custom config
