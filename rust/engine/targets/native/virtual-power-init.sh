#!/bin/sh
# PID 1 in the isolated VM. Only the disposable state disk is writable.
set -eu
test "$$" -eq 1 || exit 1
export PATH=/opt/node/bin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
test -c /dev/console || mount -t devtmpfs devtmpfs /dev
exec </dev/console >/dev/console 2>&1
trap 'echo IH-ERROR' EXIT
mount -t proc proc /proc
mount -t sysfs sysfs /sys
mount -t tmpfs -o mode=1777,nosuid,nodev tmpfs /tmp
export HOME=/tmp
if command -v ip >/dev/null; then
  ip link set lo up
elif command -v busybox >/dev/null; then
  busybox ip link set lo up
fi
mount -t ext4 -o data=ordered /dev/vda /state
echo "IH-STACK $(uname -r) $(node --version) $(grep ' /state ' /proc/mounts) $(cat /sys/block/vda/queue/write_cache)"
cd /app
export THIXOTROPE_IRONHORSE_WORKER=/app/worker
node packages/thixotrope/test/ironhorse/virtual-power.mjs "$1" /state/daemon
umount /state
echo IH-CLOSED
trap - EXIT
exec sleep infinity
