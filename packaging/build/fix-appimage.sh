#!/usr/bin/env bash
# Quita del AppImage las bibliotecas de Wayland que mete linuxdeploy y lo
# vuelve a armar. Con libwayland-client dentro, WebKitGTK usa esa copia con el
# Mesa del sistema, que espera otra, y la ventana abre en negro.
# Uso (dentro del contenedor): fix-appimage.sh archivo.AppImage
set -euo pipefail
APPIMAGE="$(readlink -f "${1:?uso: fix-appimage.sh archivo.AppImage}")"
PLUGIN="${XDG_CACHE_HOME:-$HOME/.cache}/tauri/linuxdeploy-plugin-appimage.AppImage"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

mkdir "$WORK/tool" "$WORK/src" "$WORK/check"
(cd "$WORK/tool" && "$PLUGIN" --appimage-extract >/dev/null)
(cd "$WORK/src" && "$APPIMAGE" --appimage-extract >/dev/null)
find "$WORK/src/squashfs-root" -name 'libwayland-client.so*' -delete
# Al extraer se pierden los permisos de lectura de los demás usuarios.
chmod -R a+rX "$WORK/src/squashfs-root"

# Se conserva el «runtime» del original (sus primeros bytes): no se baja nada.
head -c "$("$APPIMAGE" --appimage-offset)" "$APPIMAGE" > "$WORK/runtime"
ARCH=x86_64 "$WORK/tool/squashfs-root/usr/bin/appimagetool" --runtime-file "$WORK/runtime" "$WORK/src/squashfs-root" "$WORK/nuevo.AppImage" >"$WORK/log" 2>&1 || { cat "$WORK/log" >&2; exit 1; }
chmod +x "$WORK/nuevo.AppImage"

(cd "$WORK/check" && "$WORK/nuevo.AppImage" --appimage-extract >/dev/null)
if [ ! -x "$WORK/check/squashfs-root/AppRun" ] || find "$WORK/check" -name 'libwayland-client.so*' | grep -q .; then
  echo "El AppImage no ha quedado bien." >&2
  exit 1
fi
mv "$WORK/nuevo.AppImage" "$APPIMAGE"
