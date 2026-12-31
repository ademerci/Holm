#!/usr/bin/env bash
# ci.md N2: runs "$@" without a network. A new network namespace with `lo` up and one dummy interface
# that has an address and a broadcast address (nearby discovery sends broadcasts), then back to the
# runner's user with the same environment.
set -euo pipefail
user=$(id -un)
envfile=$(mktemp)
export -p > "$envfile"
sudo unshare -n -- bash -euo pipefail -c '
  ip link set lo up
  ip link add holm0 type dummy
  ip addr add 10.213.0.1/24 broadcast 10.213.0.255 dev holm0
  ip link set holm0 up
  user=$1; envfile=$2; shift 2
  exec sudo -u "$user" -- bash -c ". \"\$0\"; cd \"$PWD\"; exec \"\$@\"" "$envfile" "$@"
' netcut "$user" "$envfile" "$@"
