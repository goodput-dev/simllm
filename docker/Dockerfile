# simllm container image, built from source.
#   docker build -f docker/Dockerfile -t simllm .
# The release workflow builds the published image (ghcr.io/goodput-dev/simllm)
# from the release binaries instead, with docker/Dockerfile.release.

FROM rust:1-slim-bookworm AS builder
WORKDIR /app
COPY . .
RUN cargo build --release --bin simllm --bin simllm-traffic

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd -r -s /bin/false simllm \
    && mkdir -p /etc/simllm /var/lib/simllm && chown simllm:simllm /var/lib/simllm
COPY --from=builder /app/target/release/simllm /app/target/release/simllm-traffic /usr/local/bin/
COPY examples/demo/simllm.yaml /etc/simllm/config.yaml
COPY examples/ci/simllm.yaml /etc/simllm/ci.yaml
USER simllm
WORKDIR /var/lib/simllm
ENV SIMLLM_CONFIG=/etc/simllm/config.yaml
EXPOSE 8080
HEALTHCHECK --interval=5s --timeout=3s --start-period=2s --retries=10 \
    CMD curl -fs http://127.0.0.1:8080/health || exit 1
ENTRYPOINT ["simllm"]
CMD ["serve"]
