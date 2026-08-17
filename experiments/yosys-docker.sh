#!/usr/bin/env bash
# yosys out of the OpenROAD image, for a machine that has docker and no yosys:
#
#   COLD_YOSYS=experiments/yosys-docker.sh ./cold synth
#
# Same trick as synth/openroad-docker.sh -- the repository keeps its path.
set -e
root=$(cd "$(dirname "$0")/.." && pwd)
image=${COLD_ORFS_IMAGE:-openroad/orfs:latest}
exec docker run --rm -v "$root:$root" -w "$PWD" -u "$(id -u):$(id -g)" "$image" yosys "$@"
