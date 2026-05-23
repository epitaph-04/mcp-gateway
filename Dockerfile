FROM oven/bun:1.3 AS fr-builder
WORKDIR /app
COPY dashboard-ui ./dashboard-ui
WORKDIR /app/dashboard-ui
RUN bun install
RUN bun run build --emptyOutDir

FROM rust:1.95 AS builder
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN cargo build --release

FROM debian:trixie-slim
RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates wget \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=builder /app/target/release/mcp-gateway ./mcp-gateway
COPY config.yaml ./
COPY --from=fr-builder /app/public ./public
EXPOSE 8051
ENTRYPOINT ["./mcp-gateway"]
