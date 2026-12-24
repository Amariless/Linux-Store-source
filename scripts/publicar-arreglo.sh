#!/usr/bin/env bash
# Prepara un arreglo a distancia de una tienda que ha cambiado: el archivo de
# datos de su carpeta, firmado. Las apps instaladas lo cogen solas, sin
# actualizarse (src-tauri/src/fixes.rs).
#
#   1. Corrige itch/itch.json o curseforge/curseforge.json y súbele "revision".
#   2. itch/publicar-arreglo.sh  o  curseforge/publicar-arreglo.sh
#   3. Ejecuta la orden que escribe al final para publicarlo.
#
# Firma con la misma clave que las versiones (scripts/release.sh). Nunca sale de
# este equipo. No publica nada por su cuenta.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
KEY="${TAURI_SIGNING_KEY_FILE:-$HOME/.tauri/linux-store-updater.key}"
STORE="${1:?Falta la tienda: itch o curseforge}"
case "$STORE" in itch) CHECK=--butler ;; curseforge) CHECK= ;; *) echo "No conozco la tienda $STORE." >&2; exit 1 ;; esac
OUT="dist-release/$STORE-arreglo.json"

[ -f "$KEY" ] || { echo "Falta la clave de firma: $KEY" >&2; exit 1; }
[ -n "${TAURI_SIGNING_KEY_FILE:-}" ] || cmp -s "$KEY.pub" src-tauri/updater.pub || { echo "src-tauri/updater.pub no es la clave pública de $KEY." >&2; exit 1; }
[ "${2:-}" = --sin-comprobar ] || python3 "$STORE/pruebas/comprobar.py" $CHECK

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
python3 -c 'import json, sys; c = json.load(open(sys.argv[1])); c.pop("_", None); print(json.dumps(c), end="")' "$STORE/$STORE.json" >"$tmp/datos"
npx tauri signer sign -f "$KEY" -p "" "$tmp/datos" >/dev/null
mkdir -p dist-release
python3 - "$tmp" "$OUT" <<'PY'
import json, pathlib, sys
d = pathlib.Path(sys.argv[1])
data = (d / "datos").read_text()
pathlib.Path(sys.argv[2]).write_text(json.dumps({"data": data, "signature": (d / "datos.sig").read_text().strip()}))
print(f"Arreglo número {json.loads(data)['revision']} listo en {sys.argv[2]}.")
PY
echo "La app solo lo usa si ese número es mayor que el de su propio $STORE.json. Para publicarlo en la última versión:"
echo "  gh release upload \"\$(gh release view --repo Amariless/Linux-Store --json tagName -q .tagName)\" $OUT --repo Amariless/Linux-Store --clobber"
