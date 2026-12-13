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
case "$1" in
  wal-inflight|wal-released)
    mount -t tracefs tracefs /sys/kernel/tracing
    stty -echo
    ;;
esac
export HOME=/tmp
if command -v ip >/dev/null; then
  ip link set lo up
elif command -v busybox >/dev/null; then
  busybox ip link set lo up
fi
options=data=ordered
case "$1" in
  writes-*|daemon-writes|arrays-baseline|arrays-reserved) options=data=ordered,noatime ;;
esac
mount -t ext4 -o "$options" /dev/vda /state
test "$(findmnt -nr -o MAJ:MIN --mountpoint /state)" = "$(cat /sys/block/vda/dev)"
echo "IH-STACK $(uname -r) $(node --version) $(grep ' /state ' /proc/mounts) $(cat /sys/block/vda/queue/write_cache)"
cd /app
export THIXOTROPE_IRONHORSE_WORKER=/app/worker
case "$1" in
  arrays-baseline|arrays-reserved)
    if [ "$1" = arrays-baseline ]; then
      export THIXOTROPE_IRONHORSE_WORKER=/app/baseline-worker
    fi
    node packages/thixotrope/scripts/measure-ironhorse-arrays.mjs --device-writes
    ;;
  daemon-writes)
    node packages/thixotrope/scripts/measure-ironhorse-daemon.mjs
    ;;
  writes-*)
    mode_and_size=${1#writes-}
    node packages/thixotrope/scripts/measure-ironhorse-checkpoints.mjs \
      --device-writes "${mode_and_size%-*}" "${mode_and_size##*-}"
    ;;
  *)
    action=$1
    shift
    node packages/thixotrope/test/ironhorse/virtual-power.mjs "$action" /state/daemon "$@"
    ;;
esac
umount /state
echo IH-CLOSED
trap - EXIT
exec sleep infinity
