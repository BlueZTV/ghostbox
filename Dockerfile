# syntax=docker/dockerfile:1

FROM rust:1.85-bookworm AS builder
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo 'fn main() {}' > src/main.rs && echo '' > src/lib.rs \
    && cargo build --release --locked \
    && rm -rf src
COPY src ./src
COPY tests ./tests
RUN cargo build --release --locked

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ffmpeg ca-certificates curl python3 python3-pip \
    && pip3 install --no-cache-dir --break-system-packages yt-dlp \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --home-dir /app --shell /usr/sbin/nologin ghostbox \
    && mkdir -p /app /library /data \
    && chown -R ghostbox:ghostbox /app /data

COPY --from=builder /src/target/release/ghostbox /usr/local/bin/ghostbox
COPY --from=builder /src/target/release/ghostbox-mcp /usr/local/bin/ghostbox-mcp
COPY ghostbox-web /app/ghostbox-web
COPY tools /app/tools

ENV GHOSTBOX_BIND=0.0.0.0 \
    GHOSTBOX_PORT=8420 \
    GHOSTBOX_LIB_DIR=/library \
    GHOSTBOX_DATA_DIR=/data \
    GHOSTBOX_WEB_DIR=/app/ghostbox-web \
    GHOSTBOX_ADD_CREATOR_CMD="python3 /app/tools/add_creator.py"

EXPOSE 8420
VOLUME ["/data"]
HEALTHCHECK --interval=30s --timeout=5s --start-period=20s --retries=3 \
    CMD curl -fsS http://127.0.0.1:8420/healthz || exit 1
USER ghostbox
ENTRYPOINT ["/usr/local/bin/ghostbox"]
