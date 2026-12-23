#!/usr/bin/env bash
# Compila Linux Store en un contenedor con glibc antigua y deja en
# src-tauri/target/portable/salida el binario, el .deb, el .rpm y el AppImage.
# No publica ni instala nada.
#
#   scripts/build-portable.sh            todo
#   scripts/build-portable.sh deb,rpm    solo esos paquetes
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
BUNDLES="${1:-deb,rpm,appimage}"
IMAGE=linux-store-build
CACHE="$PWD/src-tauri/target/portable"
OUT="$CACHE/salida"
MAX_GLIBC=2.35

docker build -q -t "$IMAGE" packaging/build >/dev/null
mkdir -p "$CACHE/home" "$CACHE/target"
rm -rf "$OUT" "$CACHE/target/release/bundle"
mkdir -p "$OUT"

# Dentro, las rutas son /src y /cache: ninguna ruta personal llega al binario.
docker run --rm --user "$(id -u):$(id -g)" \
  -v "$PWD:/src" -v "$CACHE:/cache" \
  -e HOME=/cache/home -e CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-6}" -e CARGO_HOME=/cache/cargo -e CARGO_TARGET_DIR=/cache/target \
  "$IMAGE" bash -euo pipefail -c '
    umask 022
    npx tauri build --bundles "$1"
    cp /cache/target/release/linux-store /cache/salida/linux-store-x86_64
    find /cache/target/release/bundle -maxdepth 2 -type f \( -name "*.deb" -o -name "*.rpm" -o -name "*.AppImage" \) -exec cp {} /cache/salida/ \;
    img=$(find /cache/salida -name "*.AppImage")
    [ -z "$img" ] || bash packaging/build/fix-appimage.sh "$img"
  ' _ "$BUNDLES"

cd "$OUT"
for f in *.deb; do [ -e "$f" ] && mv "$f" linux-store_amd64.deb; done
for f in *.rpm; do [ -e "$f" ] && mv "$f" linux-store.x86_64.rpm; done
for f in *.AppImage; do [ -e "$f" ] && mv "$f" linux-store-x86_64.AppImage; done

need=$(objdump -T linux-store-x86_64 | grep -oE 'GLIBC_[0-9.]+' | sort -Vu | tail -1)
if [ "$(printf '%s\n%s\n' "${need#GLIBC_}" "$MAX_GLIBC" | sort -V | tail -1)" != "$MAX_GLIBC" ]; then
  echo "El binario pide $need: más que $MAX_GLIBC." >&2
  exit 1
fi
if grep -aqF "$HOME" linux-store-x86_64; then
  echo "El binario contiene rutas de $HOME." >&2
  exit 1
fi
echo "Listo ($need como mucho):"
ls -lh
