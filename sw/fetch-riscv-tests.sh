#!/usr/bin/env bash
# sw/fetch-riscv-tests.sh -- the official RISC-V instruction tests.
#
# Optional but strongly recommended. sw/tests is what we wrote and therefore
# tests what we thought of; riscv-tests is what the specification says, written
# by people who did not see this core. `cold test` runs both as one suite once
# this has been run.
#
#   ./sw/fetch-riscv-tests.sh
#
# The revisions are pinned, because a test suite that changes underneath you
# turns "the core regressed" and "the suite moved" into the same message.
set -e
cd "$(dirname "$0")/.."

repo=https://github.com/riscv-software-src/riscv-tests
# riscv-tests at the revision this harness was checked against, and its env
# submodule, which carries the p/ environment: the linker script that puts the
# image at 0x8000_0000 and the trap handler that writes the verdict to tohost.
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
# No --depth: a shallow clone cannot check out an arbitrary commit, and the
# whole repository is a few megabytes.
if [ ! -d "$dir/.git" ]; then
  git clone --quiet "$repo" "$dir"
fi
git -C "$dir" checkout --quiet "$rev"

# env/ is a submodule, and the tests do not build without it. Only that one:
# the others are for suites (benchmarks, debug) this harness does not run. The
# revision comes from $rev's gitlink, so this pins itself; $env_rev is here to
# say out loud which one that is.
git -C "$dir" submodule update --init --quiet env
got_env=$(git -C "$dir/env" rev-parse HEAD)
if [ "$got_env" != "$env_rev" ]; then
  echo "note: env is at $got_env, expected $env_rev"
fi

echo "wrote $dir at $rev"
echo
echo "run \`cold test\` -- the suite is now part of it."
