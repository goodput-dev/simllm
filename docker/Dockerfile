# SimLLM Docker Image
# Multi-stage build for minimal image size

FROM rust:1-slim-bookworm AS builder

# Install build dependencies
RUN apt-get update && apt-get install -y \
    pkg-config \
    libssl-dev \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app

# Copy source
COPY . .

# Build release binary
RUN cargo build --release --bin simllm

# Runtime stage
FROM debian:bookworm-slim

# Install runtime dependencies
RUN apt-get update && apt-get install -y \
    ca-certificates \
    curl \
    && rm -rf /var/lib/apt/lists/*

# Copy binary from builder
COPY --from=builder /app/target/release/simllm /usr/local/bin/simllm

# Create non-root user
RUN useradd -r -s /bin/false simllm

# Create config directory
RUN mkdir -p /etc/simllm && chown simllm:simllm /etc/simllm

# Create data directory
RUN mkdir -p /var/lib/simllm && chown simllm:simllm /var/lib/simllm

# Switch to non-root user
USER simllm

# Expose ports
# 8080 - API server
# 9090 - Prometheus metrics
EXPOSE 8080 9090

# Health check
HEALTHCHECK --interval=10s --timeout=3s --start-period=5s --retries=3 \
    CMD curl -f http://localhost:8080/health || exit 1

# Default entrypoint
ENTRYPOINT ["simllm"]
CMD ["serve", "--config", "/etc/simllm/config.yaml"]
