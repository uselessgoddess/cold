#!/usr/bin/env bash
# sw/fetch-embench.sh -- Embench IoT, the suite that is a suite.
#
# Optional. CoreMark and Dhrystone are each one program, and one program can be
# tuned for; Embench is nineteen small real workloads -- a regex matcher, an AES
# round, a Huffman coder, a JPEG decoder -- chosen so that no single trick makes
# all of them faster. That is what makes it the interesting one to point a new
# core at: an idea that helps four of them and hurts six is a discovery, and it
# is a discovery neither of the other two benchmarks can make.
#
#   ./sw/fetch-embench.sh
#
# The port lives in sw/embench and the benchmark sources are used exactly as
# published. Embench's own scripts drive a compiler and a stopwatch through
# Python; nothing here uses them -- `cold bench` compiles these sources like any
# other program and counts cycles, which is the measurement the Python is trying
# to approximate.
set -e
cd "$(dirname "$0")/.."

repo=https://github.com/embench/embench-iot
# Pinned, like the others: "the score moved" must only ever mean the core moved.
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
