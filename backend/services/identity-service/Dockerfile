# Multi-Stage Dockerfile for CineVerse Identity Service using cargo-chef
FROM lukemathwalker/cargo-chef:latest-rust-1.85-bookworm AS chef
WORKDIR /app

FROM chef AS planner
COPY . .
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS builder
COPY --from=planner /app/recipe.json recipe.json
# Build dependencies - caching layer
RUN cargo chef cook --release --recipe-path recipe.json

# Build application
COPY . .
RUN cargo build --release --bin identity-service

# Minimal runtime container
FROM debian:bookworm-slim AS runtime
WORKDIR /app

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    curl \
    && rm -rf /var/lib/apt/lists/*

# Run as non-root user
RUN useradd -m -u 10001 -U cineverse
USER cineverse:cineverse

COPY --from=builder /app/target/release/identity-service /app/identity-service

ENV PORT=5001
EXPOSE 5001

ENTRYPOINT ["/app/identity-service"]
