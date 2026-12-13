#!/usr/bin/env bash
# Publica una versión de Linux Store en Amariless/Linux-Store-releases. Las apps
# instaladas avisan solas y se actualizan desde dentro.
#
#   scripts/release.sh 1.2.0 "Novedades de la versión" [--draft]
#
# Compila, quita las rutas personales del binario, lo firma con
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

export RUSTFLAGS="--remap-path-prefix=$HOME=~"
export CFLAGS="-ffile-prefix-map=$HOME=~"
npx svelte-check --threshold error
npx tauri build --no-bundle
BIN=src-tauri/target/release/linux-store
if grep -aqF "$HOME" "$BIN"; then
  echo "El binario contiene rutas de $HOME: no se publica." >&2
  exit 1
fi

ASSET="linux-store-x86_64"
OUT="dist-release/v$VERSION"
rm -rf "$OUT"
mkdir -p "$OUT"
cp "$BIN" "$OUT/$ASSET"
npx tauri signer sign -f "$KEY" -p "" "$OUT/$ASSET" >/dev/null
node - "$OUT" "$VERSION" "$LEGACY_URL/releases/download/v$VERSION/$ASSET" "$NOTES" <<'JS'
const fs = require("fs");
const [out, version, url, notes] = process.argv.slice(2);
const signature = fs.readFileSync(`${out}/linux-store-x86_64.sig`, "utf8").trim();
fs.writeFileSync(`${out}/latest.json`, JSON.stringify({ version, notes, pub_date: new Date().toISOString(), platforms: { "linux-x86_64": { signature, url } } }, null, 2));
JS

# Lo mismo que hará la app al actualizarse, con la clave de verdad.
(cd src-tauri && env -u RUSTFLAGS -u CFLAGS LS_RELEASE_DIR="$PWD/../$OUT" cargo test --lib -- --ignored --exact selfupdate::tests::release_preparada)

gh release create "v$VERSION" --repo "$REPO" --title "Linux Store $VERSION" --notes "$NOTES" $DRAFT \
  "$OUT/$ASSET" "$OUT/$ASSET.sig" "$OUT/latest.json"
