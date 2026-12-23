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
# Lo que abre el AppImage. Es estático: no necesita libfuse2, que muchas distros
# ya no traen. Versión fija; si el archivo cambiara, la suma no coincidiría.
ADD https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64 /opt/appimage-runtime
RUN echo "2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d  /opt/appimage-runtime" | sha256sum -c && chmod 644 /opt/appimage-runtime
WORKDIR /src
