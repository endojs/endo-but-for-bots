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
  wal-inflight|wal-released|service-files)
    mount -t tracefs tracefs /sys/kernel/tracing
    if [ "$1" != service-files ]; then
      stty -echo
    fi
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
  writes-*|daemon-writes|status-writes|arrays-baseline|arrays-reserved|service|service-files|service-size|workspace-arrays) options=data=ordered,noatime ;;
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
  service|service-files|service-size|workspace-arrays)
    mount -t cgroup2 cgroup2 /sys/fs/cgroup
    printf '+io\n' > /sys/fs/cgroup/cgroup.subtree_control
    service_cgroup=/sys/fs/cgroup/thixotrope
    mkdir "$service_cgroup"
    test -r "$service_cgroup/io.stat"
    state=/state/daemon
    mkdir -m 0700 "$state"
    service_log=/tmp/thixotrope.log
    : > "$service_log"
    sh -ec '
      printf "%s\n" "$$" > "$1/cgroup.procs"
      exec node packages/thixotrope/bin/thix.js serve "$2"
    ' sh "$service_cgroup" "$state" > "$service_log" 2>&1 &
    service_pid=$!
    service_error() {
      if [ -w "$service_cgroup/cgroup.freeze" ]; then
        echo 0 > "$service_cgroup/cgroup.freeze"
      fi
      kill -TERM "$service_pid" 2>/dev/null || :
      cat "$service_log"
      echo IH-ERROR
    }
    evaluate_workspace() {
      printf '%s\n' "$1" | node packages/thixotrope/bin/thix.js attach "$state"
    }
    freeze_service() {
      echo 1 > "$service_cgroup/cgroup.freeze"
      until grep -qx 'frozen 1' "$service_cgroup/cgroup.events"; do sleep 0.01; done
    }
    trap service_error EXIT
    while ! grep -Fxq "Thixotrope listening at $state/control.sock" "$service_log"; do
      kill -0 "$service_pid"
      sleep 0.1
    done
    printf 'ironhorse-guest-service-smoke-v1\n' > /tmp/service-revision
    # Give startup's OCapN frames and writes time to settle before measuring.
    if [ "$1" = service-files ]; then
      sleep 12
      node packages/thixotrope/test/ironhorse/service-files.mjs start
      durations="1000 2000 30000 30000"
    elif [ "$1" = service-size ] || [ "$1" = workspace-arrays ]; then
      expression='6 * 7'
      if [ "$1" = workspace-arrays ]; then
        expression="inventory.set('answer', 42), inventory.get('answer')"
      fi
      # Let workers reach their first idle sleep before the quiet control.
      sleep 30
      tries=0
      until node packages/thixotrope/bin/thix.js status "$state" 2>/tmp/status.log |
        node -e '
          const { workers } = JSON.parse(require("node:fs").readFileSync(0, "utf8"));
          const ready = workers.length > 0 && workers.every(w =>
            w.awake === false && w.pending === false && !w.pendingSnapshot && w.snapshot?.ref);
          process.exitCode = ready ? 0 : 1;
        '
      do
        tries=$((tries + 1))
        test "$tries" -lt 20
        sleep 2
      done
      durations="1000 8000 40000 1000"
    else
      sleep 1
      durations="1000 20000 20000 20000"
    fi
    window=0
    for duration in $durations; do
      window=$((window + 1))
      if [ -n "${expression:-}" ] && [ "$window" = 2 ]; then
        # The independent client must fall within the measured wake window.
        # The checker rejects a transition in any gap between windows.
        (
          sleep 3
          answer=$(evaluate_workspace "$expression")
          test "$answer" = 42
        ) &
        client_pid=$!
      fi
      observation=$(node packages/thixotrope/scripts/sample-ironhorse-service.mjs \
        "$state" "$service_pid" /tmp/service-revision "$duration")
      if [ -n "${client_pid:-}" ]; then
        wait "$client_pid"
        unset client_pid
      fi
      printf 'IH-SERVICE %s\n' "$observation"
      if [ "$1" = workspace-arrays ] && { [ "$window" = 1 ] || [ "$window" = 3 ]; }; then
        freeze_service
        capture=$(node packages/thixotrope/test/ironhorse/workspace-arrays.mjs)
        echo 0 > "$service_cgroup/cgroup.freeze"
        printf 'IH-WORKSPACE %s\n' "$capture"
      fi
    done
    if [ "$1" = workspace-arrays ]; then
      # Verify persistence after all observations so this extra wake stays outside them.
      restored=$(evaluate_workspace "inventory.get('answer')")
      test "$restored" = 42
      printf 'IH-INVENTORY %s\n' "$restored"
    fi
    if [ "$1" = service-files ]; then
      # Shutdown itself may deliver to the control worker. Inspect the
      # closed files first while every service process is stopped.
      freeze_service
      node packages/thixotrope/test/ironhorse/service-files.mjs finish
      node packages/thixotrope/test/ironhorse/service-files.mjs report
      echo 0 > "$service_cgroup/cgroup.freeze"
    fi
    kill -TERM "$service_pid"
    wait "$service_pid"
    test ! -S "$state/control.sock"
    rmdir "$service_cgroup"
    trap 'echo IH-ERROR' EXIT
    ;;
  status-writes)
    node packages/thixotrope/test/ironhorse/status-writes.mjs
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
