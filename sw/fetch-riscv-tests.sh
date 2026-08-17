#!/usr/bin/env bash
set -e
cd "$(dirname "$0")/.."

repo=https://github.com/riscv-software-src/riscv-tests
rev=ec8e5a29845b97b515299b89c523831b41367cda
env_rev=6de71edb142be36319e380ce782c3d1830c65d68

dir=third_party/riscv-tests
if [ -e "$dir/env/p/link.ld" ]; then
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

git -C "$dir" submodule update --init --quiet env
got_env=$(git -C "$dir/env" rev-parse HEAD)
if [ "$got_env" != "$env_rev" ]; then
  echo "note: env is at $got_env, expected $env_rev"
fi

echo "wrote $dir at $rev"
echo
echo "run \`cold test\` -- the suite is now part of it."
