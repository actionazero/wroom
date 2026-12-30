# syntax=docker/dockerfile:1.7
# Wroom headless/VPS image — multi-arch (amd64 + arm64) build and runtime stages on Ubuntu 24.04.

FROM node:22-bookworm-slim AS frontend
WORKDIR /src/desktop
COPY desktop/package.json desktop/package-lock.json ./
RUN --mount=type=cache,target=/root/.npm npm ci
COPY desktop/ ./
RUN npm run build

FROM ubuntu:24.04 AS build
ENV DEBIAN_FRONTEND=noninteractive \
    CARGO_HOME=/usr/local/cargo \
    RUSTUP_HOME=/usr/local/rustup \
    PATH=/usr/local/cargo/bin:$PATH
RUN --mount=type=cache,target=/var/cache/apt,sharing=locked \
    --mount=type=cache,target=/var/lib/apt/lists,sharing=locked \
    apt-get update && apt-get install -y --no-install-recommends \
      ca-certificates curl build-essential pkg-config \
      libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev librsvg2-dev \
      libssl-dev libsqlite3-dev patchelf clang libclang-dev \
 && curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
    | sh -s -- -y --profile minimal --default-toolchain stable
WORKDIR /src
COPY agent-kit /src/agent-kit
COPY desktop/src-tauri /src/desktop/src-tauri
COPY desktop/src/renderer/assets/logo.png /src/desktop/src/renderer/assets/logo.png
COPY --from=frontend /src/desktop/dist /src/desktop/dist
WORKDIR /src/desktop/src-tauri
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    cargo build --release --locked

FROM ubuntu:24.04
ENV DEBIAN_FRONTEND=noninteractive \
    HOME=/home/wroom \
    XDG_DATA_HOME=/data \
    WROOM_API_ENABLED=1 \
    WROOM_API_PORT=47821 \
    WROOM_API_ACCESS=lan
RUN --mount=type=cache,target=/var/cache/apt,sharing=locked \
    --mount=type=cache,target=/var/lib/apt/lists,sharing=locked \
    apt-get update && apt-get install -y --no-install-recommends \
      libwebkit2gtk-4.1-0 libgtk-3-0t64 libsoup-3.0-0 librsvg2-2 libssl3t64 \
      ca-certificates xvfb fonts-dejavu-core libayatana-appindicator3-1 libasound2t64 \
      ffmpeg python3 bubblewrap openssl sqlite3 xdg-utils \
 && useradd -m -d /home/wroom wroom \
 && mkdir -p /data && chown -R wroom:wroom /data /home/wroom
COPY --from=build /src/desktop/src-tauri/target/release/wroom /usr/bin/wroom
COPY packaging/docker/entrypoint.sh /usr/local/bin/wroom-entrypoint
RUN chmod 755 /usr/local/bin/wroom-entrypoint
USER wroom
VOLUME ["/data"]
EXPOSE 47821
ENTRYPOINT ["/usr/local/bin/wroom-entrypoint"]
