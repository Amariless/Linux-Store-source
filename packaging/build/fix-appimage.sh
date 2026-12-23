#!/usr/bin/env bash
# Vuelve a armar el AppImage que hace linuxdeploy: sin sus bibliotecas de
# Wayland, con el runtime estático del contenedor y mejor comprimido. Con libwayland-client dentro, WebKitGTK usa esa copia con el
# Mesa del sistema, que espera otra, y la ventana abre en negro.
# Uso (dentro del contenedor): fix-appimage.sh archivo.AppImage
set -euo pipefail
APPIMAGE="$(readlink -f "${1:?uso: fix-appimage.sh archivo.AppImage}")"
RUNTIME=/opt/appimage-runtime
PLUGIN="${XDG_CACHE_HOME:-$HOME/.cache}/tauri/linuxdeploy-plugin-appimage.AppImage"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

mkdir "$WORK/tool" "$WORK/src" "$WORK/check"
(cd "$WORK/tool" && "$PLUGIN" --appimage-extract >/dev/null)
(cd "$WORK/src" && "$APPIMAGE" --appimage-extract >/dev/null)
find "$WORK/src/squashfs-root" -name 'libwayland-client.so*' -delete
# Descripciones de GTK para lenguajes interpretados: aquí no las lee nadie.
rm -rf "$WORK/src/squashfs-root/usr/lib/girepository-1.0"
# Al extraer se pierden los permisos de lectura de los demás usuarios.
chmod -R a+rX "$WORK/src/squashfs-root"

TOOL="$WORK/tool/squashfs-root/usr/bin/appimagetool"
OPTS=()
for o in -Xcompression-level 22 -b "${BLOCK:-256K}"; do OPTS+=(--mksquashfs-opt "$o"); done
ARCH=x86_64 "$TOOL" --comp zstd "${OPTS[@]}" --runtime-file "$RUNTIME" "$WORK/src/squashfs-root" "$WORK/nuevo.AppImage" >"$WORK/log" 2>&1 || { cat "$WORK/log" >&2; exit 1; }
chmod +x "$WORK/nuevo.AppImage"

(cd "$WORK/check" && "$WORK/nuevo.AppImage" --appimage-extract >/dev/null)
if [ ! -x "$WORK/check/squashfs-root/AppRun" ] || find "$WORK/check" -name 'libwayland-client.so*' | grep -q .; then
  echo "El AppImage no ha quedado bien." >&2
  exit 1
fi
# Tiene que abrirse sin libfuse2 ni ninguna otra biblioteca del sistema.
if LC_ALL=C ldd "$WORK/nuevo.AppImage" 2>&1 | grep -q '=>'; then
  echo "El runtime del AppImage no es estático." >&2
  exit 1
fi
mv "$WORK/nuevo.AppImage" "$APPIMAGE"
