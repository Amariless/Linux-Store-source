#!/usr/bin/env bash
# Prepara un arreglo a distancia de itch.io: el itch.json de esta carpeta,
# firmado. Las apps instaladas lo cogen solas, sin actualizarse.
#
#   1. Corrige itch/itch.json y súbele el número de "revision".
#   2. itch/publicar-arreglo.sh
#   3. Ejecuta la orden que escribe al final para publicarlo.
#
# Firma con la misma clave que las versiones (scripts/release.sh). Nunca sale de
# este equipo. No publica nada por su cuenta.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
KEY="${TAURI_SIGNING_KEY_FILE:-$HOME/.tauri/linux-store-updater.key}"
OUT="dist-release/itch-arreglo.json"

[ -f "$KEY" ] || { echo "Falta la clave de firma: $KEY" >&2; exit 1; }
[ -n "${TAURI_SIGNING_KEY_FILE:-}" ] || cmp -s "$KEY.pub" src-tauri/updater.pub || { echo "src-tauri/updater.pub no es la clave pública de $KEY." >&2; exit 1; }
[ "${1:-}" = --sin-comprobar ] || python3 itch/pruebas/comprobar.py --butler

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
python3 -c 'import json; c = json.load(open("itch/itch.json")); c.pop("_", None); print(json.dumps(c), end="")' >"$tmp/datos"
npx tauri signer sign -f "$KEY" -p "" "$tmp/datos" >/dev/null
mkdir -p dist-release
python3 - "$tmp" "$OUT" <<'PY'
import json, pathlib, sys
d = pathlib.Path(sys.argv[1])
data = (d / "datos").read_text()
pathlib.Path(sys.argv[2]).write_text(json.dumps({"data": data, "signature": (d / "datos.sig").read_text().strip()}))
print(f"Arreglo número {json.loads(data)['revision']} listo en {sys.argv[2]}.")
PY
echo "La app solo lo usa si ese número es mayor que el de su propio itch.json. Para publicarlo en la última versión:"
echo "  gh release upload \"\$(gh release view --repo Amariless/Linux-Store --json tagName -q .tagName)\" $OUT --repo Amariless/Linux-Store --clobber"
