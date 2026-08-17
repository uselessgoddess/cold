#!/usr/bin/env bash
# OpenROAD, for machines that do not have one. There is no package to install
# on most distributions, but there is an image, so `COLD_OPENROAD` can name
# this script and `cold place` will not know the difference:
#
#   COLD_OPENROAD=synth/openroad-docker.sh cold place
#
# The repository is mounted at the path it already has, so every file name the
# harness writes into the Tcl means the same thing inside the container.
set -e
root=$(cd "$(dirname "$0")/.." && pwd)
image=${COLD_ORFS_IMAGE:-openroad/orfs:latest}
openroad=/OpenROAD-flow-scripts/tools/install/OpenROAD/bin/openroad

# -gui wants a display, and the container only has one if the host lends it.
gui=
for arg in "$@"; do
  [ "$arg" = "-gui" ] && gui=1
done

args=(--rm -v "$root:$root" -w "$PWD" -u "$(id -u):$(id -g)")
[ -t 0 ] && args+=(-i -t)
if [ -n "$gui" ]; then
  args+=(-e "DISPLAY=$DISPLAY" -v /tmp/.X11-unix:/tmp/.X11-unix --net host)
fi

exec docker run "${args[@]}" "$image" "$openroad" "$@"
