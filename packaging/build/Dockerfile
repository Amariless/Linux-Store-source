# Base para compilar Linux Store: Ubuntu 22.04 tiene una glibc antigua (2.35),
# así el programa abre también en Debian 12, Ubuntu 22.04 y Mint 21. Node y
# Rust salen de sus imágenes oficiales, sin ejecutar instaladores descargados.
FROM node:24-bookworm-slim AS node
FROM rust:1.98-slim-bullseye AS rust

FROM ubuntu:22.04
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update -q && apt-get install -y -q --no-install-recommends \
      build-essential ca-certificates desktop-file-utils file libgtk-3-dev librsvg2-dev \
      libwebkit2gtk-4.1-dev patchelf pkg-config xdg-utils \
    && rm -rf /var/lib/apt/lists/*
COPY --from=node /usr/local/bin/ /usr/local/bin/
COPY --from=node /usr/local/lib/node_modules/ /usr/local/lib/node_modules/
COPY --from=rust /usr/local/rustup/ /usr/local/rustup/
COPY --from=rust /usr/local/cargo/bin/ /usr/local/cargo/bin/
ENV RUSTUP_HOME=/usr/local/rustup PATH=/usr/local/cargo/bin:/usr/local/bin:/usr/bin:/bin \
    APPIMAGE_EXTRACT_AND_RUN=1 NO_STRIP=true
WORKDIR /src
