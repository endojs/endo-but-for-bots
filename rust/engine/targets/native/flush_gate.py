"""Suspend one QEMU state-device flush and confirm it over QMP."""

import json
import math
from os import fspath
import re
import socket
from time import monotonic


def drive_args(disk, socket_path):
    """Place blkdebug directly below the raw node used by virtio-blk."""
    qmp_path = fspath(socket_path).replace(",", ",,")
    return [
        "-qmp", f"unix:{qmp_path},server=on,wait=off",
        "-blockdev", json.dumps({
            "driver": "file", "node-name": "data", "filename": fspath(disk),
        }),
        "-blockdev", "driver=blkdebug,node-name=debug,image=data",
        "-blockdev", "driver=raw,node-name=state,file=debug",
    ]


class FlushGate:
    def __init__(self, socket_path, tag, timeout):
        if not re.fullmatch(r"[a-zA-Z0-9_-]+", tag):
            raise ValueError("invalid flush breakpoint tag")
        if not math.isfinite(timeout) or timeout <= 0:
            raise ValueError("flush gate requires a positive finite timeout")
        self._path = fspath(socket_path)
        self._tag = tag
        self._timeout = timeout
        self._socket = None
        self._buffer = b""
        self._next_id = 0
        self._state = "new"

    def _set_deadline(self, deadline):
        remaining = deadline - monotonic()
        if remaining <= 0:
            raise TimeoutError("QMP flush gate timed out")
        self._socket.settimeout(remaining)

    def _receive(self, deadline):
        while b"\n" not in self._buffer:
            self._set_deadline(deadline)
            chunk = self._socket.recv(65536)
            if not chunk:
                raise RuntimeError("QMP closed before the flush gate reply")
            self._buffer += chunk
        line, _, self._buffer = self._buffer.partition(b"\n")
        try:
            message = json.loads(line)
        except ValueError as error:
            raise RuntimeError("QMP returned invalid JSON") from error
        if not isinstance(message, dict):
            raise RuntimeError("QMP returned a non-object message")
        return message

    def _request(self, execute, deadline, **arguments):
        request_id = self._next_id
        self._next_id += 1
        command = {"execute": execute, "id": request_id}
        if arguments:
            command["arguments"] = arguments
        self._set_deadline(deadline)
        self._socket.sendall(json.dumps(command).encode("utf8") + b"\n")
        while True:
            self._set_deadline(deadline)
            reply = self._receive(deadline)
            if "event" in reply and "id" not in reply:
                continue
            if type(reply.get("id")) is not int or reply["id"] != request_id:
                raise RuntimeError(f"QMP returned an unexpected reply for {execute}: {reply}")
            if "error" in reply:
                raise RuntimeError(f"QMP {execute} failed: {reply['error']}")
            if "return" not in reply:
                raise RuntimeError(f"QMP {execute} did not return a result")
            return reply["return"]

    def _monitor(self, action, deadline):
        # Using the device's existing backend avoids draining the held
        # request when HMP disposes of a temporary backend for a node name.
        device = "/machine/peripheral/state-device/virtio-backend"
        command = f'qemu-io -d {device} "{action} {self._tag}"'
        result = self._request("human-monitor-command", deadline, **{"command-line": command})
        if result != "":
            raise RuntimeError(f"QMP flush gate {action} failed: {result!r}")

    def arm(self):
        """Connect after the guest's pre-sync witness and arm the next flush."""
        if self._state != "new":
            raise RuntimeError("flush gate can only be armed once")
        deadline = monotonic() + self._timeout
        self._socket = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        try:
            self._set_deadline(deadline)
            self._socket.connect(self._path)
            greeting = self._receive(deadline)
            if not isinstance(greeting.get("QMP"), dict):
                raise RuntimeError("missing QMP greeting")
            if self._request("qmp_capabilities", deadline) != {}:
                raise RuntimeError("unexpected QMP capabilities reply")
            self._monitor("break flush_to_os", deadline)
        except (OSError, RuntimeError):
            self.close()
            raise
        self._state = "armed"

    def wait_held(self):
        """Wait for QEMU to confirm a request is suspended under this tag."""
        if self._state != "armed":
            raise RuntimeError("flush gate must be armed before waiting")
        try:
            self._monitor("wait_break", monotonic() + self._timeout)
        except (OSError, RuntimeError):
            self.close()
            raise
        self._state = "held"

    def release(self):
        """Resume the held request on the control boot."""
        if self._state != "held":
            raise RuntimeError("flush gate must be held before release")
        try:
            self._monitor("resume", monotonic() + self._timeout)
        except (OSError, RuntimeError):
            self.close()
            raise
        self._state = "released"

    def close(self):
        """Disconnect from QMP without releasing the request or its breakpoint."""
        self._state = "closed"
        if self._socket is not None:
            self._socket.close()
            self._socket = None
