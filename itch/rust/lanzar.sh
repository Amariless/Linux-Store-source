#!/bin/sh
# Abre un juego de itch.io instalado con Linux Store. Se copia tal cual a
# ~/.local/share/linux-store/itch/ y no necesita ni Linux Store ni butler: lo
# instalado se sigue abriendo aunque itch.io cambie o la tienda ya no esté.
#
#   lanzar.sh NÚMERO    el del juego; sus datos están en fichas/NÚMERO, uno por
#                       línea y sin interpretar nunca nada de lo que ponga:
#                       carpeta del juego, carpeta en la que se abre, programa,
#                       aislado (1/0), con internet (1/0) y sus argumentos.
#
# Aislado: el juego ve los programas del sistema (sin poder cambiarlos), su
# carpeta y una carpeta personal solo suya, donde guarda las partidas. No ve tus
# archivos. Sale con 77 si este equipo no permite aislar.
set -u
umask 077
base=$(cd -- "$(dirname -- "$0")" && pwd -P) || exit 70
id=${1:-}
case $id in '' | *[!0-9]*) exit 64 ;; esac
PATH=/usr/local/bin:/usr/bin:/bin:/usr/games:/run/current-system/sw/bin
export PATH

{
  IFS= read -r folder && IFS= read -r work && IFS= read -r program && IFS= read -r isolated && IFS= read -r network
} <"$base/fichas/$id" || exit 66
[ -x "$program" ] || exit 66

# Lo escrito por el juego, por si no se abre.
mkdir -p "$base/registros" "$base/datos/$id"
exec >"$base/registros/$id.log" 2>&1 </dev/null
echo $$ >"$base/registros/$id.pid"

home=$(cd -- "$HOME" && pwd -P) || exit 70
run=${XDG_RUNTIME_DIR:-/run/user/$(id -u)}

set --
if [ "$isolated" = 1 ]; then
  command -v bwrap >/dev/null && bwrap --ro-bind / / true || exit 77
  set -- bwrap --new-session --unshare-pid --unshare-uts --proc /proc --dev /dev --tmpfs /tmp --ro-bind /usr /usr --ro-bind /etc /etc
  for d in /bin /sbin /lib /lib32 /lib64 /libx32; do
    if [ -L "$d" ]; then
      set -- "$@" --symlink "$(readlink "$d")" "$d"
    elif [ -d "$d" ]; then
      set -- "$@" --ro-bind "$d" "$d"
    fi
  done
  # Gráfica, sonido y mandos.
  for d in /dev/dri /dev/snd /dev/input /dev/nvidia*; do
    [ -e "$d" ] && set -- "$@" --dev-bind "$d" "$d"
  done
  for d in /sys /nix /gnu /run/udev /run/opengl-driver /run/opengl-driver-32 /run/current-system /run/systemd/resolve /run/NetworkManager/resolv.conf /run/resolvconf /var/cache/fontconfig /tmp/.X11-unix; do
    [ -e "$d" ] && set -- "$@" --ro-bind "$d" "$d"
  done
  for d in "${WAYLAND_DISPLAY:-wayland-0}" pipewire-0 pulse; do
    case $d in /*) ;; *) d=$run/$d ;; esac
    [ -e "$d" ] && set -- "$@" --ro-bind "$d" "$d"
  done
  set -- "$@" --bind "$base/datos/$id" "$home" --bind "$folder" "$folder"
  [ -f "${XAUTHORITY:-}" ] && set -- "$@" --ro-bind "$XAUTHORITY" "$XAUTHORITY"
  [ "$network" = 1 ] || set -- "$@" --unshare-net
  set -- "$@" --chdir "$work" --
fi
set -- "$@" "$program"
line=0
while IFS= read -r arg; do
  line=$((line + 1))
  [ "$line" -gt 5 ] && set -- "$@" "$arg"
done <"$base/fichas/$id"

# Del entorno, solo lo que necesita un juego: ni claves ni rutas de otros.
keep="LANG LANGUAGE LC_ALL LC_CTYPE LC_MESSAGES TZ USER LOGNAME DISPLAY WAYLAND_DISPLAY XAUTHORITY XDG_SESSION_TYPE XDG_CURRENT_DESKTOP PULSE_SERVER XCURSOR_THEME XCURSOR_SIZE SDL_VIDEODRIVER SDL_GAMECONTROLLERCONFIG DRI_PRIME __NV_PRIME_RENDER_OFFLOAD __GLX_VENDOR_LIBRARY_NAME __VK_LAYER_NV_optimus VK_ICD_FILENAMES VK_DRIVER_FILES MANGOHUD"
[ "$isolated" = 1 ] || keep="$keep DBUS_SESSION_BUS_ADDRESS XDG_DATA_DIRS XDG_CONFIG_DIRS XDG_DATA_HOME XDG_CONFIG_HOME XDG_CACHE_HOME XDG_STATE_HOME"
for v in $keep; do
  value=$(printenv "$v") && set -- "$v=$value" "$@"
done
cd -- "$work" || exit 66
# Los AppImage no se pueden montar desde dentro: se descomprimen.
exec env -i "HOME=$home" "PATH=/usr/local/bin:/usr/bin:/bin:/usr/games:/run/current-system/sw/bin" "XDG_RUNTIME_DIR=$run" APPIMAGE_EXTRACT_AND_RUN=1 "$@"
