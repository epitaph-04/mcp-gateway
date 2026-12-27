FROM rust:1.100-trixie AS builder
# Bundles the dashboard assets; keep in step with the `topcoat` version in Cargo.toml.
RUN cargo install topcoat-cli --version 0.12.1 --locked
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN cargo build --release --locked && topcoat asset bundle --release

FROM debian:trixie-slim
RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates wget \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=builder /app/target/release/mcp-gateway ./mcp-gateway
# The dashboard loads its assets from `assets/` next to the binary.
COPY --from=builder /app/target/release/assets ./assets
COPY config.yaml ./
EXPOSE 8051
ENTRYPOINT ["./mcp-gateway"]
