FROM lukemathwalker/cargo-chef:latest-rust-1-bookworm AS chef
WORKDIR /app

FROM chef AS planner
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS builder
COPY --from=planner /app/recipe.json recipe.json
RUN cargo chef cook --release --locked --recipe-path recipe.json
COPY Cargo.toml Cargo.lock ./
COPY src ./src
ARG VISION_BUILD_SHA
RUN cargo build --release --locked

FROM debian:bookworm-slim
RUN useradd --system --uid 10001 --create-home appuser && mkdir -p /config && chown 10001:10001 /config
COPY --from=builder /app/target/release/arr-manager /usr/local/bin/arr-manager
USER appuser
EXPOSE 8080
CMD ["arr-manager"]
