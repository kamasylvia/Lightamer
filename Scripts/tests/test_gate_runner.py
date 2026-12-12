#!/usr/bin/env python3
"""Tests for gate-runner.py: the CPU limit readout and `exec --log`.

Standard library only. A fake Docker API answers on 127.0.0.1, so no request
leaves the machine. Run with:
  uv run python3 -B -m unittest Scripts/tests/test_gate_runner.py
"""
import sys

sys.dont_write_bytecode = True

import contextlib
import importlib.util
import io
import json
import os
import struct
import tempfile
import threading
import unittest
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from unittest import mock

EXEC_ID = "0123456789abcdef0123456789abcdef"
DOCKER = "/api/endpoints/1/docker"
CONTAINER_PATH = DOCKER + "/containers/lightamer-ci"
OUT_1 = b"hello from the container\n"
OUT_2 = b"0123456789"
STDOUT = OUT_1 + OUT_2  # 35 bytes; the stderr frame is not part of it
STDERR = b"a warning on stderr\n"
CONTAINER = {
    "Name": "/lightamer-ci",
    "Config": {"Image": "img"},
    "State": {"Status": "running", "Running": True, "StartedAt": "t"},
    "RestartCount": 0,
    "HostConfig": {"Memory": 1000, "NanoCpus": 3000000000},
    "Mounts": [],
}


def _frame(kind, payload):
    """Docker multiplexing: 1-byte stream type, 3 pad bytes, big-endian size."""
    return bytes([kind, 0, 0, 0]) + struct.pack(">I", len(payload)) + payload


STREAM = _frame(1, OUT_1) + _frame(2, STDERR) + _frame(1, OUT_2)


def _make_handler(requests):
    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def _body(self):
            length = int(self.headers.get("Content-Length") or 0)
            return self.rfile.read(length) if length else b""

        def _record(self, body=b""):
            requests.append({
                "method": self.command,
                "path": self.path,
                "key": self.headers.get("X-API-Key"),
                "body": body,
            })

        def _send(self, status, payload):
            self.send_response(status)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(payload)))
            self.end_headers()
            self.wfile.write(payload)

        def do_POST(self):
            body = self._body()
            self._record(body)
            if self.path == CONTAINER_PATH + "/exec":
                self._send(200, json.dumps({"Id": EXEC_ID}).encode())
            elif self.path == DOCKER + "/exec/" + EXEC_ID + "/start":
                self._send(200, STREAM)
            else:
                self._send(404, b"{}")

        def do_GET(self):
            self._record()
            if self.path == DOCKER + "/exec/" + EXEC_ID + "/json":
                self._send(200, json.dumps({"ExitCode": 3, "Running": False}).encode())
            elif self.path == CONTAINER_PATH + "/json":
                self._send(200, json.dumps(CONTAINER).encode())
            else:
                self._send(404, b"{}")

    return Handler


class GateRunnerTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        path = Path(__file__).resolve().parents[1] / "gate-runner.py"
        spec = importlib.util.spec_from_file_location("gate_runner", path)
        cls.module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(cls.module)
        cls.loaded = (cls.module.GATE_DIR, cls.module._origin, cls.module._OPENER)

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        # A path that does not exist yet, so a run without --log can be shown
        # to create nothing at all.
        self.module.GATE_DIR = os.path.join(self.tmp.name, "gate")
        self.requests = []
        self.server = ThreadingHTTPServer(("127.0.0.1", 0), _make_handler(self.requests))
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)
        self.thread.start()
        self.origin = "http://127.0.0.1:%d" % self.server.server_address[1]
        self.module._origin = lambda: self.origin
        # No proxy: a http_proxy in the terminal would otherwise send the
        # loopback requests to it.
        self.module._OPENER = urllib.request.build_opener(
            urllib.request.ProxyHandler({}), self.module._NoRedirect)
        patcher = mock.patch.dict(os.environ, {
            "PORTAINER_URL_QNAP": "http://fake.ts.net",
            "PORTAINER_ACCESS_TOKEN_QNAP": "test-key",
        })
        patcher.start()
        self.addCleanup(patcher.stop)
        self.addCleanup(self._restore)

    def tearDown(self):
        self.server.shutdown()
        self.server.server_close()
        self.thread.join(5)

    def _restore(self):
        self.module.GATE_DIR, self.module._origin, self.module._OPENER = self.loaded

    def run_main(self, *argv):
        """Run main() with argv; returns (exit code, stdout, exit message)."""
        out = io.StringIO()
        with mock.patch.object(sys, "argv", ["gate-runner.py", *argv]), \
                contextlib.redirect_stdout(out):
            try:
                self.module.main()
            except SystemExit as stop:
                value = stop.code
                code = 0 if value is None else (value if isinstance(value, int) else 1)
                message = None if isinstance(value, int) or value is None else value
            else:
                code, message = 0, None
        return code, out.getvalue(), message

    def log_files(self):
        return sorted(os.listdir(self.module.GATE_DIR))

    def test_state_reads_nano_cpus(self):
        code, output, _ = self.run_main("state")
        self.assertEqual(code, 0)
        self.assertEqual(json.loads(output)["nano_cpus"], 3000000000)

    def test_exec_log_streams_to_a_file_and_echoes_its_tail(self):
        code, output, _ = self.run_main("exec", "--log", "--tail", "6", "echo hi")
        self.assertEqual(code, 1)
        names = self.log_files()
        self.assertEqual(len(names), 1, names)
        self.assertTrue(names[0].startswith("exec-"), names[0])
        self.assertTrue(names[0].endswith(".log"), names[0])
        log_path = os.path.join(self.module.GATE_DIR, names[0])
        with open(log_path, "rb") as saved:
            self.assertEqual(saved.read(), STDOUT)
        self.assertTrue(output.startswith("456789\n"), output)
        self.assertIn(f"[gate-runner] exec exit=3 log={log_path} bytes=35", output)
        self.assertEqual({r["key"] for r in self.requests}, {"test-key"})
        created = [r for r in self.requests
                   if r["method"] == "POST" and r["path"] == CONTAINER_PATH + "/exec"]
        self.assertEqual(len(created), 1)
        self.assertEqual(json.loads(created[0]["body"])["Cmd"], ["sh", "-lc", "echo hi"])

    def test_exec_without_log_writes_no_file(self):
        code, output, _ = self.run_main("exec", "--tail", "100", "echo hi")
        self.assertEqual(code, 1)
        self.assertFalse(os.path.exists(self.module.GATE_DIR))
        self.assertEqual(output,
                         STDOUT.decode() + "\n[gate-runner] exec exit=3 bytes=35\n")

    def test_log_takes_no_argument(self):
        code, output, message = self.run_main("exec", "--log", "../escape", "echo hi")
        self.assertEqual(code, 1)
        self.assertFalse(os.path.exists(self.module.GATE_DIR))
        self.assertEqual(output, "")
        self.assertTrue(message.startswith("usage:"), message)
        self.assertEqual(self.requests, [])

    def test_two_logged_runs_keep_separate_files(self):
        for _ in range(2):
            code, _, _ = self.run_main("exec", "--log", "echo hi")
            self.assertEqual(code, 1)
        names = self.log_files()
        self.assertEqual(len(names), 2, names)
        self.assertNotEqual(names[0], names[1])
        for name in names:
            with open(os.path.join(self.module.GATE_DIR, name), "rb") as saved:
                self.assertEqual(saved.read(), STDOUT)


if __name__ == "__main__":
    unittest.main()
