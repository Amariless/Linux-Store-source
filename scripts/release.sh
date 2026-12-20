#!/usr/bin/env bash
# Publica una versión de Linux Store en Amariless/Linux-Store. Las apps
# instaladas avisan solas y se actualizan desde dentro.
#
#   scripts/release.sh 1.2.0 "Novedades de la versión" [--draft]
#
# Compila el binario, el AppImage, el .deb y el .rpm, firma los dos primeros con
# ~/.tauri/linux-store-updater.key (nunca sale de este equipo), comprueba todo
# con el mismo código del actualizador y crea la release. Con --draft queda como
# borrador: nadie la ve hasta publicarla.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

REPO="Amariless/Linux-Store"
# Las versiones hasta la 1.1.1 solo aceptan URLs con el nombre viejo del repo:
# el latest.json lo mantiene (GitHub redirige al nombre nuevo).
LEGACY_URL="https://github.com/Amariless/Linux-Store-releases"
KEY="${TAURI_SIGNING_KEY_FILE:-$HOME/.tauri/linux-store-updater.key}"
VERSION="${1:-}"
NOTES="${2:-}"
DRAFT="${3:-}"
if [[ ! "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || [ -z "$NOTES" ] || [[ -n "$DRAFT" && "$DRAFT" != "--draft" ]]; then
  echo 'Uso: scripts/release.sh X.Y.Z "notas" [--draft]' >&2
  exit 1
fi
if [ "$NOTES" = "Qué cambia en esta versión" ]; then
  echo "Escribe las notas de verdad: es lo que verá el aviso dentro de la app." >&2
  exit 1
fi
cmp -s "$KEY.pub" src-tauri/updater.pub || { echo "src-tauri/updater.pub no es la clave pública de $KEY." >&2; exit 1; }
if gh release view "v$VERSION" --repo "$REPO" >/dev/null 2>&1; then
  echo "La versión $VERSION ya existe en $REPO." >&2
  exit 1
fi

sed -i -E '0,/"version": "[^"]+"/s//"version": "'"$VERSION"'"/' package.json src-tauri/tauri.conf.json
sed -i -E '0,/^version = "[^"]+"/s//version = "'"$VERSION"'"/' src-tauri/Cargo.toml

npx svelte-check --threshold error
# En un contenedor con glibc antigua (Debian 12, Ubuntu 22.04…). Comprueba que
# no queden rutas personales dentro del binario.
scripts/build-portable.sh

ASSET="linux-store-x86_64"
APPIMAGE="linux-store-x86_64.AppImage"
OUT="dist-release/v$VERSION"
rm -rf "$OUT"
mkdir -p "$OUT"
cp src-tauri/target/portable/salida/* "$OUT/"
for f in "$ASSET" "$APPIMAGE"; do
  npx tauri signer sign -f "$KEY" -p "" "$OUT/$f" >/dev/null
done
node - "$OUT" "$VERSION" "$LEGACY_URL/releases/download/v$VERSION" "$NOTES" "$ASSET" "$APPIMAGE" <<'JS'
const fs = require("fs");
const [out, version, base, notes, bin, appimage] = process.argv.slice(2);
const file = (f) => ({ signature: fs.readFileSync(`${out}/${f}.sig`, "utf8").trim(), url: `${base}/${f}` });
const platforms = { "linux-x86_64": file(bin), "linux-x86_64-appimage": file(appimage) };
fs.writeFileSync(`${out}/latest.json`, JSON.stringify({ version, notes, pub_date: new Date().toISOString(), platforms }, null, 2));
JS

# Lo mismo que hará la app al actualizarse, con la clave de verdad.
(cd src-tauri && LS_RELEASE_DIR="$PWD/../$OUT" cargo test --lib -- --ignored --exact selfupdate::tests::release_preparada)

gh release create "v$VERSION" --repo "$REPO" --title "Linux Store $VERSION" --notes "$NOTES" $DRAFT \
  "$OUT"/*
