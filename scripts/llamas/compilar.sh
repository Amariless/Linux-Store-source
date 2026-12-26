#!/bin/bash
# Compila la app con símbolos, la interfaz sin comprimir, el inspector web y un
# perfilador dentro. Lo hace en una copia temporal: nada de esto está en el
# código ni en las dependencias de lo que se publica.
#
#   scripts/llamas/compilar.sh SALIDA
set -euo pipefail
out=$(realpath -m "$1")
root=$(cd "$(dirname "$0")/../.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cd "$root"
git ls-files -z --cached --others --exclude-standard | while IFS= read -rd '' f; do [ -e "$f" ] && printf '%s\0' "$f"; done | tar c --null -T - | tar x -C "$tmp"
ln -s "$root/node_modules" "$tmp/node_modules"
cp scripts/llamas/perfil.rs "$tmp/src-tauri/src/perfil.rs"
cd "$tmp"
sed -i 's/^libc = "0.2"$/&\npprof = { version = "0.15", default-features = false }\nrustc-demangle = "0.1"/; s/^tauri = { version = "2", features = \[\] }$/tauri = { version = "2", features = ["devtools"] }/' src-tauri/Cargo.toml
sed -i 's/^pub mod perf;$/&\nmod perfil;/; s/^pub fn run() {$/&\n    perfil::install();/' src-tauri/src/lib.rs
grep -q '"devtools"' src-tauri/Cargo.toml && grep -q 'perfil::install' src-tauri/src/lib.rs
npx vite build --minify false
cd src-tauri
export CARGO_TARGET_DIR="$root/src-tauri/target/perfil" CARGO_PROFILE_RELEASE_STRIP=none CARGO_PROFILE_RELEASE_DEBUG=line-tables-only
nice cargo build --release --offline -j"${JOBS:-6}" --features custom-protocol
cp "$CARGO_TARGET_DIR/release/linux-store" "$out"
