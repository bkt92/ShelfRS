# syntax=docker/dockerfile:1

# Stage 1: Build Svelte 5 frontend SPA
FROM node:20-bookworm-slim AS frontend
WORKDIR /app/frontend
COPY frontend/package.json frontend/package-lock.json ./
RUN npm ci
COPY frontend/ ./
RUN npm run build

# Stage 2: Build Rust release binary + standalone metadata scraper plugins
FROM rust:1-bookworm AS builder
RUN apt-get update && apt-get install -y --no-install-recommends \
    libsqlite3-dev libssl-dev pkg-config \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY crates/ ./crates/
COPY assets/ ./assets/
COPY metadata_plugins/ ./metadata_plugins/
COPY --from=frontend /app/frontend/dist ./frontend/dist
RUN cargo build --release --bin shelfrs && \
    cargo build --release -p shelf-meta-plugins && \
    cp target/release/shelf-plugin-amazon metadata_plugins/amazon/plugin && \
    cp target/release/shelf-plugin-scholar metadata_plugins/scholar/plugin && \
    chmod +x metadata_plugins/amazon/plugin metadata_plugins/scholar/plugin && \
    rm -f metadata_plugins/build-plugins.sh

# Stage 3: Minimal non-root runtime base
FROM debian:bookworm-slim AS runtime-base
RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates curl libsqlite3-0 libssl3 zlib1g libzstd1 \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --system --gid 1000 shelfrs \
    && useradd --system --uid 1000 --gid shelfrs --home-dir /data --shell /usr/sbin/nologin shelfrs \
    && mkdir -p /data /library /app/metadata_plugins \
    && chown -R shelfrs:shelfrs /data /library /app

WORKDIR /app
COPY --from=builder /app/target/release/shelfrs /app/shelfrs
COPY --from=builder --chown=shelfrs:shelfrs /app/metadata_plugins /app/metadata_plugins

EXPOSE 8083
VOLUME ["/data", "/library"]

HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
  CMD curl -fsS http://127.0.0.1:8083/health || exit 1

ENTRYPOINT ["/app/shelfrs"]
CMD ["-p", "/data/app.db", "--library", "/library", "-i", "0.0.0.0", "--port", "8083"]

# Optional variant with Calibre CLI tools (ebook-convert, calibredb) bundled
# Build with: docker build --target runtime-calibre -t shelfrs:calibre .
FROM runtime-base AS runtime-calibre
RUN apt-get update && apt-get install -y --no-install-recommends \
    calibre \
    && rm -rf /var/lib/apt/lists/*
USER shelfrs

# Default lightweight runtime stage (kept last for plain `docker build .`)
FROM runtime-base AS runtime
USER shelfrs
