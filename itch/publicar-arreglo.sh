#!/usr/bin/env bash
# Firma itch.json para arreglar las apps ya instaladas. Ver LEEME.md.
exec "$(dirname "${BASH_SOURCE[0]}")/../scripts/publicar-arreglo.sh" itch "$@"
