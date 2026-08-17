#!/usr/bin/env bash
set -e
cd "$(dirname "$0")/.."

repo=https://github.com/eembc/coremark
rev=1f483d5b8316753a742cbf5590caf5bd0a4e4777

dir=third_party/coremark
if [ -e "$dir/core_main.c" ]; then
  have=$(git -C "$dir" rev-parse HEAD)
  if [ "$have" = "$rev" ]; then
    echo "already here: $dir at $rev"
    exit 0
  fi
  echo "note: $dir is at $have, not the pinned $rev"
  echo "delete it and run this again to move to the pinned revision."
  exit 0
fi

mkdir -p third_party
if [ ! -d "$dir/.git" ]; then
  git clone --quiet "$repo" "$dir"
fi
git -C "$dir" checkout --quiet "$rev"

echo "wrote $dir at $rev"
echo
echo "run \`cold bench coremark\` -- or \`cold bench\` for the whole suite."
