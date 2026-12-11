# syntax=docker/dockerfile:1

# Builds the browser client (`scripts/build-web.sh`) and serves the static
# result. Railway builds this image; nothing runs at request time except Caddy.
FROM rust:slim-bookworm AS build

RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl python3 \
 && rm -rf /var/lib/apt/lists/*

COPY --from=oven/bun:1 /usr/local/bin/bun /usr/local/bin/bun

# The repo pins `stable`; install that toolchain with the wasm target instead
# of relying on the image's numbered default toolchain.
RUN rustup toolchain install stable --profile minimal --no-self-update \
 && rustup target add --toolchain stable wasm32-unknown-unknown

# A wasm-bindgen CLI matching the crate (0.2.129).
ARG TARGETARCH
RUN case "$TARGETARCH" in \
      amd64) triple=x86_64-unknown-linux-musl ;; \
      arm64) triple=aarch64-unknown-linux-musl ;; \
      *) echo "unsupported architecture: $TARGETARCH" >&2; exit 1 ;; \
    esac \
 && curl -fsSL \
      "https://github.com/rustwasm/wasm-bindgen/releases/download/0.2.129/wasm-bindgen-0.2.129-${triple}.tar.gz" \
    | tar -xz -C /usr/local/bin --strip-components=1

WORKDIR /app

COPY Cargo.toml Cargo.lock rust-toolchain.toml package.json bun.lock ./
COPY crates ./crates
COPY scripts ./scripts
COPY web ./web

RUN bun install --frozen-lockfile --production

RUN ./scripts/build-web.sh

FROM caddy:2-alpine

COPY Caddyfile /etc/caddy/Caddyfile
COPY --from=build /app/site /srv

EXPOSE 8080
