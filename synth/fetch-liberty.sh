#!/usr/bin/env bash
# Kept for the fingers that already know this name. The liberty is one of the
# files synth/fetch-platform.sh brings, and it still lands in synth/lib.
set -e
case "${1:-}" in
  sky130) set -- sky130hd ;;
esac
exec "$(dirname "$0")/fetch-platform.sh" "$@"
