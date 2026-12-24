#!/usr/bin/env bash
# El recorrido entero (entrar, instalar, abrir aislado, actualizar, quitar) con
# el butler de verdad y un itch.io de mentira. No necesita cuenta y no toca nada
# tuyo: usa una carpeta personal aparte, que se borra al terminar. Baja butler
# (10 MB) de itch.io.
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
tmp=$(mktemp -d "${TMPDIR:-/tmp}/itch-prueba.XXXXXX")
server=
trap '[ -z "$server" ] || kill "$server" 2>/dev/null || true; rm -rf "${tmp:?}"' EXIT
python3 "$root/itch/pruebas/itch_falso.py" >"$tmp/direccion" &
server=$!
for _ in $(seq 50); do [ -s "$tmp/direccion" ] && break; sleep 0.1; done
site=$(cat "$tmp/direccion")
mkdir -p "$tmp/home/.config/linux-store" "$tmp/run"
echo "{\"site\": \"$site\"}" >"$tmp/home/.config/linux-store/itch.json"
cd "$root/src-tauri"
# Se compila antes, con la carpeta personal de siempre (la de cargo).
bin=$(cargo test -j6 --lib --no-run --message-format=json 2>/dev/null | python3 -c 'import json,sys
for l in sys.stdin:
    if l.startswith("{") and json.loads(l).get("executable"): print(json.loads(l)["executable"])' | tail -1)
env -u XDG_CONFIG_HOME -u XDG_DATA_HOME -u XDG_CACHE_HOME -u XDG_STATE_HOME -u DISPLAY -u WAYLAND_DISPLAY \
  HOME="$tmp/home" XDG_RUNTIME_DIR="$tmp/run" "$bin" itch_completo --ignored --nocapture
