#!/usr/bin/env python3
"""Run a gate in the `lightamer-ci` container on QNAP through Portainer's Docker
API proxy.

The endpoint and the container are pinned. The Portainer address is not in
this file: it comes from the environment variable named by ORIGIN_ENV and is
checked before use (plain http, a host under `.ts.net`, nothing else in the
URL). Redirects are refused. `exec` writes no local file unless given
`--log`: then it streams the output into one file in the gate directory, named
by the tool and created exclusively, and echoes that file's tail. `put` takes
a bare name, never a path, and finds the tar as `<name>.tar` inside one fixed
directory (`lightamer-gate` under the local temp directory). The remote
directory must be a normalised absolute path under `/tmp` or
`/mnt/lightamer` (the named volume).

Secrets stay in the environment and are never printed:
  PORTAINER_URL_QNAP               the Portainer address (see ORIGIN_ENV)
  PORTAINER_ACCESS_TOKEN_QNAP      (fallback PORTAINER_ACCESS_TOKEN) the API key
The maintainer loads both in-process from a credential store with a private
helper that is not part of this repository. The key never appears in a command
line: requests go through urllib with the header set in-process, and the upload
hands it to curl on stdin (`--config -`).

Usage (Python 3, standard library only):
  python3 gate-runner.py state
  python3 gate-runner.py exec [--log] [--tail N] '<shell command>'
  python3 gate-runner.py put <tar-name> <dir-in-container>
  python3 gate-runner.py start '<shell command>'

`exec` runs the command to completion, echoes the last `--tail` bytes of its
output and exits with the remote exit code. With `--log` the output is streamed
into `exec-<timestamp>.log` under the gate directory (exclusive create; the name
never comes from the command line) and the footer gives that path and the file
size. `start` runs it detached (setsid + nohup) and returns at once; put
redirects in the command itself. `put` creates the directory, then uploads the
tar into it with curl (urllib breaks on ~29 MB).
"""
import io
import json
import os
import re
import struct
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request

ORIGIN_ENV = "PORTAINER_URL_QNAP"
TOKEN_ENV = "PORTAINER_ACCESS_TOKEN_QNAP"
TOKEN_ENV_FALLBACK = "PORTAINER_ACCESS_TOKEN"
AUTH_HEADER = "X-API-Key"
DOCKER = "/api/endpoints/1/docker"
PREFIX = DOCKER + "/containers/lightamer-ci"
EXEC_ID = re.compile(r"\A[0-9a-f]{16,128}\Z")
REMOTE_ROOTS = ("/tmp/", "/mnt/lightamer/")
SAFE_PATH = re.compile(r"\A/[A-Za-z0-9._/-]*\Z")
# Letters, digits, dot, dash, underscore; a dot first is refused, so `..` never matches.
SAFE_NAME = re.compile(r"\A[A-Za-z0-9][A-Za-z0-9._-]{0,80}\Z")
GATE_DIR = os.path.join(tempfile.gettempdir(), "lightamer-gate")


class _NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        raise urllib.error.HTTPError(req.full_url, code, "redirect refused", headers, fp)


_OPENER = urllib.request.build_opener(_NoRedirect)


def _token():
    token = os.environ.get(TOKEN_ENV) or os.environ.get(TOKEN_ENV_FALLBACK)
    if not token:
        sys.exit(f"gate-runner: {TOKEN_ENV} is not set")
    return token


def _origin():
    """The Portainer address, checked before any request is built from it.

    Only a plain-http URL on a tailnet (`.ts.net`) host is accepted: no user
    info, no path beyond `/`, no query, no fragment. Anything else stops the
    tool without printing the value.
    """
    raw = os.environ.get(ORIGIN_ENV, "")
    parts = urllib.parse.urlsplit(raw)
    host = parts.hostname or ""
    if (parts.scheme != "http" or not host.endswith(".ts.net") or parts.username is not None
            or parts.password is not None or parts.query or parts.fragment
            or parts.path not in ("", "/")):
        sys.exit(f"gate-runner: {ORIGIN_ENV} must be an http URL on a .ts.net host")
    return raw.rstrip("/")


def _url(path):
    return _origin() + PREFIX + path


def _exec_url(exec_id, suffix):
    """Exec instances live under the daemon, not under the container path."""
    if not EXEC_ID.match(exec_id):
        sys.exit("gate-runner: unexpected exec id")
    return _origin() + DOCKER + "/exec/" + exec_id + suffix


def _open(method, path, payload=None, timeout=60, url=None):
    data = None if payload is None else json.dumps(payload).encode()
    request = urllib.request.Request(url or _url(path), data=data, method=method)
    request.add_header(AUTH_HEADER, _token())
    if data is not None:
        request.add_header("Content-Type", "application/json")
    try:
        return _OPENER.open(request, timeout=timeout)
    except urllib.error.HTTPError as error:
        body = error.read()[:300].decode("utf-8", "replace")
        sys.exit(f"gate-runner: HTTP {error.code} on {method} {path}: {body}")


def _json(method, path, payload=None, timeout=60, url=None):
    with _open(method, path, payload, timeout, url) as response:
        return json.loads(response.read())


def _remote_exec(argv, timeout=60):
    """Create one exec instance from an argument list (no shell); returns its id."""
    return _json("POST", "/exec", {"AttachStdout": True, "AttachStderr": True, "Cmd": argv},
                 timeout)["Id"]


def _demux(stream, out, err):
    """Split Docker's multiplexed stream: 8-byte header (type, 3 pad, BE size) + payload."""
    while True:
        header = stream.read(8)
        if not header:
            return
        if len(header) < 8:
            err.write(header)
            return
        kind, size = header[0], struct.unpack(">I", header[4:8])[0]
        chunk = b""
        while len(chunk) < size:
            part = stream.read(size - len(chunk))
            if not part:
                break
            chunk += part
        (out if kind != 2 else err).write(chunk)


def _start_and_wait(exec_id, out, err, timeout):
    """Start an already-created exec instance and return its exit code."""
    with _open("POST", "", {"Detach": False, "Tty": False}, timeout=timeout,
               url=_exec_url(exec_id, "/start")) as response:
        _demux(response, out, err)
    return _json("GET", "", url=_exec_url(exec_id, "/json")).get("ExitCode")


def cmd_exec(args):
    tail, rest, keep = 2000, [], False
    while args:
        if args[0] == "--tail" and len(args) > 1:
            tail, args = int(args[1]), args[2:]
        elif args[0] == "--log":
            keep, args = True, args[1:]
        else:
            rest.append(args.pop(0))
    if len(rest) != 1:
        sys.exit("usage: gate-runner.py exec [--log] [--tail N] '<shell command>'")
    if not keep:
        exec_id = _remote_exec(["sh", "-lc", rest[0]])
        out = io.BytesIO()
        code = _start_and_wait(exec_id, out, io.BytesIO(), 3600)
        data = out.getvalue()
        sys.stdout.write(data[-tail:].decode("utf-8", "replace"))
        print(f"\n[gate-runner] exec exit={code} bytes={len(data)}")
        sys.exit(0 if code == 0 else 1)
    # Streamed to the file as it arrives: a long log never sits in memory.
    # The exec is created first, so an HTTP failure leaves no empty log.
    exec_id = _remote_exec(["sh", "-lc", rest[0]])
    with open(_new_log_path(), "xb") as out, open(os.devnull, "wb") as err:
        log_path = out.name
        code = _start_and_wait(exec_id, out, err, 3600)
    with open(log_path, "rb") as saved:
        saved.seek(0, os.SEEK_END)
        size = saved.tell()
        saved.seek(max(0, size - tail))
        sys.stdout.write(saved.read().decode("utf-8", "replace"))
    print(f"\n[gate-runner] exec exit={code} log={log_path} bytes={size}")
    sys.exit(0 if code == 0 else 1)


def _new_log_path():
    """A fresh log file in the gate directory, named by the tool.

    The name comes from the clock, not from the command line, so nothing a
    caller types ever reaches `open`. The file is created exclusively: a
    leftover of the same name, or a symbolic link planted there, makes the
    open fail instead of being followed.
    """
    os.makedirs(GATE_DIR, exist_ok=True)
    return os.path.join(GATE_DIR, f"exec-{time.time_ns()}.log")


def cmd_state():
    info = _json("GET", "/json")
    state, config, host = info.get("State", {}), info.get("Config", {}), info.get("HostConfig", {})
    print(json.dumps({
        "name": info.get("Name"),
        "image": config.get("Image"),
        "status": state.get("Status"),
        "running": state.get("Running"),
        "started_at": state.get("StartedAt"),
        "restart_count": info.get("RestartCount"),
        "memory_bytes": host.get("Memory"),
        "nano_cpus": host.get("NanoCpus"),
        "mounts": [
            {"source": m.get("Source"), "destination": m.get("Destination"), "rw": m.get("RW")}
            for m in info.get("Mounts", [])
        ],
    }, indent=1))


def _tar_in_gate_dir(name):
    """`<name>.tar` inside the gate directory, from a bare name.

    The name cannot contain a separator (the allowed characters exclude both
    `/` and the backslash) and cannot start with a dot, so it addresses exactly
    one entry of that directory and nothing above it. A symbolic link there is
    refused.
    """
    matched = SAFE_NAME.match(name)
    if not matched:
        sys.exit("gate-runner: the tar name is a bare name (letters, digits, dot, dash, underscore)")
    os.makedirs(GATE_DIR, exist_ok=True)
    candidate = os.path.join(GATE_DIR, matched.group(0) + ".tar")
    if os.path.islink(candidate) or not os.path.isfile(candidate):
        sys.exit("gate-runner: no plain .tar file of that name in the gate directory")
    return candidate


def _remote_dir(path):
    normal = os.path.normpath(path)
    if normal != path or ".." in normal.split("/") or not SAFE_PATH.match(normal) \
            or not normal.startswith(REMOTE_ROOTS):
        sys.exit("gate-runner: the directory must be a normalised absolute path under /tmp or /mnt/lightamer")
    return normal


def cmd_put(args):
    if len(args) != 2:
        sys.exit("usage: gate-runner.py put <tar-name> <dir-in-container>")
    tar, target = _tar_in_gate_dir(args[0]), _remote_dir(args[1])
    sink = io.BytesIO()
    if _start_and_wait(_remote_exec(["mkdir", "-p", target]), sink, sink, 120) != 0:
        sys.exit("gate-runner: could not create the remote directory")
    # curl reads its one config line from stdin, so the key never reaches argv.
    config = "header = " + json.dumps(AUTH_HEADER + ": " + _token()) + "\n"
    url = _url("/archive?") + urllib.parse.urlencode({"path": target})
    result = subprocess.run(
        ["curl", "-sS", "--fail-with-body", "--config", "-", "-X", "PUT",
         "-H", "Content-Type: application/x-tar", "--max-redirs", "0",
         "--data-binary", "@" + tar, "--write-out", "uploaded %{size_upload} bytes in %{time_total}s\n", url],
        input=config.encode(),
    )
    sys.exit(result.returncode)


def cmd_start(args):
    if len(args) != 1:
        sys.exit("usage: gate-runner.py start '<shell command>'")
    exec_id = _remote_exec(["setsid", "nohup", "sh", "-c", args[0]])
    # The daemon answers 204 with an empty body; `_json` would choke on it.
    with _open("POST", "", {"Detach": True, "Tty": False}, url=_exec_url(exec_id, "/start")) as response:
        response.read()
    print("[gate-runner] started (detached)")


def main():
    args = sys.argv[1:]
    if args and args[0] == "exec" and len(args) > 1 and args[1] == "--":
        args = [args[0]] + args[2:]
    if not args:
        sys.exit(__doc__.strip())
    if args[0] == "state":
        cmd_state()
    elif args[0] == "exec":
        cmd_exec(args[1:])
    elif args[0] == "put":
        cmd_put(args[1:])
    elif args[0] == "start":
        cmd_start(args[1:])
    else:
        sys.exit(__doc__.strip())


if __name__ == "__main__":
    main()
