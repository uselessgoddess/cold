#!/usr/bin/env bash
set -e
cd "$(dirname "$0")/.."

repo=https://github.com/embench/embench-iot
rev=09c2ed8c3b7008c95d08b038de4a3f6dc103ed70

dir=third_party/embench
if [ -e "$dir/support/main.c" ]; then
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
echo "run \`cold bench\` -- the benchmarks appear as embench-<name>."
