# Multi-Stage Dockerfile for CineVerse User Activity Service using cargo-chef

FROM lukemathwalker/cargo-chef:latest-rust-1.85-bookworm AS chef
WORKDIR /app

FROM chef AS planner
COPY . .
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS builder
COPY --from=planner /app/recipe.json recipe.json
RUN cargo chef cook --release --recipe-path recipe.json

COPY . .
RUN cargo build --release --bin user-activity-service

FROM debian:bookworm-slim AS runtime
WORKDIR /app

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    curl \
    && rm -rf /var/lib/apt/lists/*

RUN useradd -m -u 10001 -U cineverse
USER cineverse:cineverse

COPY --from=builder /app/target/release/user-activity-service /app/user-activity-service

ENV PORT=5003
EXPOSE 5003

ENTRYPOINT ["/app/user-activity-service"]
