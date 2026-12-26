FROM rust:1.100-bookworm AS builder
WORKDIR /build
COPY Cargo.toml Cargo.lock rust-toolchain.toml build.rs ./
COPY src ./src
COPY migrations ./migrations
ARG CARGO_MIRROR
ARG CARGO_HTTP_PROXY
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/build/target \
    if [ -n "$CARGO_MIRROR" ]; then \
      mkdir -p .cargo && printf '[source.crates-io]\nreplace-with="build-mirror"\n[source.build-mirror]\nregistry="%s"\n' "$CARGO_MIRROR" > .cargo/config.toml; \
    fi \
    && \
    cargo +1.100.0 build --release --locked --jobs 1 \
    && cp /build/target/release/center-ai /build/center-ai

FROM postgres:18-bookworm
ARG BUILD_APT_DIRECT=false
RUN if [ "$BUILD_APT_DIRECT" = true ]; then unset HTTP_PROXY HTTPS_PROXY ALL_PROXY http_proxy https_proxy all_proxy; fi \
    && apt-get update && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && mkdir -p /app/static /app/backups && chown -R postgres:postgres /app
WORKDIR /app
COPY --from=builder /build/center-ai /app/center-ai
COPY index.html i18n.js app.js data.js boot.js api.js style.css /app/static/
ENV APP_BIND=0.0.0.0:8080 APP_STATIC_DIR=/app/static APP_BACKUP_DIR=/app/backups
USER postgres
EXPOSE 8080
HEALTHCHECK --interval=15s --timeout=3s --start-period=15s --retries=3 CMD curl --fail --silent http://127.0.0.1:8080/readyz || exit 1
ENTRYPOINT ["/app/center-ai"]
