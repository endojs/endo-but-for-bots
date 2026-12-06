"""Bound one subprocess and report its peak RSS using wait4."""
import os
import signal
import sys

pid = os.posix_spawnp(sys.argv[2], sys.argv[2:], os.environ, setpgroup=0)


def stop_child(*_):
    try:
        os.killpg(pid, signal.SIGKILL)
    except ProcessLookupError:
        pass


signal.signal(signal.SIGALRM, stop_child)
signal.alarm(int(sys.argv[1]))
_, status, usage = os.wait4(pid, 0)
signal.alarm(0)
peak_bytes = usage.ru_maxrss if sys.platform == "darwin" else usage.ru_maxrss * 1024
print(f"peak_rss_bytes={peak_bytes}", flush=True)
sys.exit(os.waitstatus_to_exitcode(status))
