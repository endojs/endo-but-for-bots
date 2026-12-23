"""Exercise QMP request and lifecycle handling without a QEMU process."""

import json
from pathlib import Path
import unittest
from unittest.mock import patch

from flush_gate import FlushGate, drive_args


DEVICE = "/machine/peripheral/state-device/virtio-backend"
GREETING = {"QMP": {"version": {}, "capabilities": []}}
CAPABILITIES = {"id": 0, "return": {}}
ARMED = {"id": 1, "return": ""}
HELD = {"id": 2, "return": ""}
RELEASED = {"id": 3, "return": ""}


def wire(*messages):
    return b"".join(json.dumps(message).encode("utf8") + b"\r\n" for message in messages)


def sent(connection):
    return [json.loads(request.args[0]) for request in connection.sendall.call_args_list]


def monitor_request(request_id, command):
    return {
        "execute": "human-monitor-command",
        "id": request_id,
        "arguments": {"command-line": f'qemu-io -d {DEVICE} "{command} witness"'},
    }


class FlushGateTest(unittest.TestCase):
    def test_drive_places_debug_between_raw_and_file(self):
        args = drive_args(Path("/tmp/test, disk"), Path("/tmp/qmp, socket"))
        self.assertEqual(args[:3], ["-qmp", "unix:/tmp/qmp,, socket,server=on,wait=off", "-blockdev"])
        self.assertEqual(json.loads(args[3]), {
            "driver": "file", "node-name": "data", "filename": "/tmp/test, disk",
        })
        self.assertEqual(args[4:], [
            "-blockdev", "driver=blkdebug,node-name=debug,image=data",
            "-blockdev", "driver=raw,node-name=state,file=debug",
        ])

    def test_releases_only_after_the_matching_hold_reply(self):
        greeting = wire(GREETING)
        with patch("flush_gate.socket.socket") as create_socket:
            connection = create_socket.return_value
            connection.recv.side_effect = [
                greeting[:5], greeting[5:] + wire(CAPABILITIES, ARMED),
                wire({"event": "STOP"}, HELD, RELEASED),
            ]
            gate = FlushGate(Path("/tmp/qmp"), "witness", 3)
            create_socket.assert_not_called()
            gate.arm()
            with self.assertRaisesRegex(RuntimeError, "held before release"):
                gate.release()
            gate.wait_held()
            gate.release()
            gate.close()
            gate.close()
        connection.connect.assert_called_once_with("/tmp/qmp")
        connection.close.assert_called_once()
        self.assertEqual(sent(connection), [
            {"execute": "qmp_capabilities", "id": 0},
            monitor_request(1, "break flush_to_os"),
            monitor_request(2, "wait_break"),
            monitor_request(3, "resume"),
        ])
        for call in connection.settimeout.call_args_list:
            self.assertGreater(call.args[0], 0)
            self.assertLessEqual(call.args[0], 3)

    def test_closing_while_held_does_not_resume(self):
        with patch("flush_gate.socket.socket") as create_socket:
            connection = create_socket.return_value
            connection.recv.return_value = wire(GREETING, CAPABILITIES, ARMED, HELD)
            gate = FlushGate("/tmp/qmp", "witness", 3)
            gate.arm()
            gate.wait_held()
            gate.close()
        connection.close.assert_called_once()
        self.assertEqual(sent(connection)[-1], monitor_request(2, "wait_break"))

    def test_hold_rejects_transport_and_monitor_failures(self):
        for reply, kind, reason in (
            (b"", RuntimeError, "closed before"),
            (b"[bad\r\n", RuntimeError, "invalid JSON"),
            (wire({"return": "", "id": 1}), RuntimeError, "unexpected reply"),
            (wire({"error": {"desc": "QMP failure"}, "id": 2}), RuntimeError, "QMP failure"),
            (wire({"return": "Error: monitor failure", "id": 2}), RuntimeError, "monitor failure"),
            (TimeoutError("timed out"), TimeoutError, "timed out"),
        ):
            with self.subTest(reply=reply), patch("flush_gate.socket.socket") as create_socket:
                connection = create_socket.return_value
                connection.recv.side_effect = [wire(GREETING, CAPABILITIES, ARMED), reply]
                gate = FlushGate("/tmp/qmp", "witness", 3)
                gate.arm()
                with self.assertRaisesRegex(kind, reason):
                    gate.wait_held()
                with self.assertRaisesRegex(RuntimeError, "held before release"):
                    gate.release()
                connection.close.assert_called_once()
                self.assertEqual(sent(connection)[-1], monitor_request(2, "wait_break"))
