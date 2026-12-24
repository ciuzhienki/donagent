"""Check a worker's one request and cleanup without starting a container or a task."""

import hmac
import http.client
import signal
import socket
import subprocess
import tempfile
from concurrent.futures import ThreadPoolExecutor
from io import BytesIO
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

import worker
from protocol import EVIDENCE, OUTPUT, REQUEST, decode, encode, require


def exchange(key, request, admission):
    def supervise(channel):
        with (
            channel,
            channel.makefile("rb") as reader,
            channel.makefile("wb") as writer,
        ):
            worker.supervise(key, reader, writer)

    left, right = socket.socketpair()
    left.settimeout(5)
    right.settimeout(5)
    with ThreadPoolExecutor(max_workers=1) as pool:
        task = pool.submit(supervise, right)
        with left, left.makefile("rb") as reader, left.makefile("wb") as writer:
            result = worker.submit(request, admission, reader, writer)
        task.result()
        return result


def serve(request, key, server=None):
    # Use the real HTTP handler over a local socket pair, without binding a port.
    if server is None:
        server = SimpleNamespace(key=b"x" * 32, used=False)
    server.submit = lambda data, mac: exchange(server.key, data, mac)
    left, right = socket.socketpair()
    with left, right:
        left.settimeout(5)
        conn = http.client.HTTPConnection("worker")
        conn.sock = left
        mac = hmac.digest(key, request, "sha256").hex()
        conn.request("POST", "/run", request, {"X-Admission": mac})
        worker.Job(right, ("localhost", 8080), server)
        response = conn.getresponse()
        require(response.status == 200 and server.used)
        return decode(response.read())


def check_evidence():
    # Both platforms use the local dstack guest agent.
    with (
        patch.object(socket, "socket") as guest,
        patch.object(http.client, "HTTPConnection") as connection,
    ):
        agent = connection.return_value
        reply = agent.getresponse.return_value
        valid = encode({"attestation": "ee"})
        reply.status, reply.length, reply.read.return_value = 200, 0, valid
        require(worker.attest("aa") == "ee")
        guest.assert_called_once_with(socket.AF_UNIX)
        channel = guest.return_value.__enter__.return_value
        channel.connect.assert_called_once_with("/var/run/dstack.sock")
        require(agent.sock is channel)
        require(agent.request.call_args.args[:2] == ("POST", "/Attest"))
        require(decode(agent.request.call_args.args[2]) == {"report_data": "aa"})
        for status, left, data in (
            (503, 0, valid),
            (200, 1, valid),
            (200, 0, encode({"attestation": ""})),
            (200, 0, encode({"attestation": "f"})),
            (200, 0, encode({"attestation": "gg"})),
            (200, 0, encode({"attestation": "e" * (EVIDENCE + 1)})),
            (200, 0, b'{"attestation":"aa","attestation":"ee"}'),
        ):
            reply.status, reply.length, reply.read.return_value = status, left, data
            try:
                worker.attest("aa")
            except ValueError:
                continue
            raise AssertionError("invalid evidence")


def check(job):
    check_evidence()
    # The public listener gets two pipes and no credentials.
    with (
        patch.dict(worker.os.environ, DONAGENT_TEE_KEY="aa" * 32),
        patch.object(worker.os, "getpid", return_value=1),
        patch.object(worker.os, "getuid", return_value=0),
        patch.object(worker.signal, "signal"),
        patch.object(worker.signal, "alarm"),
        patch.object(worker.subprocess, "Popen") as start,
    ):
        listener = start.return_value.__enter__.return_value
        listener.stdout = BytesIO()
        listener.stdin = BytesIO()
        listener.wait.return_value = 0
        worker.main()
        options = start.call_args.kwargs
        require(options["user"] == options["group"] == 65532)
        require(options["extra_groups"] == () and options["env"] == {})
        require(options["stdin"] == options["stdout"] == subprocess.PIPE)
        require("DONAGENT_TEE_KEY" not in worker.os.environ)

    # On the same pipe a bad MAC permits another try. The first valid job ends the session.
    key = b"x" * 32
    mac = hmac.digest(key, b"test", "sha256").hex().encode()
    frame = (4).to_bytes(4, "big") + mac + b"test"
    reply = BytesIO()
    with patch.object(worker, "solve", return_value=b"answer") as solve:
        worker.supervise(key, BytesIO(frame[:-1] + b"X" + frame + frame), reply)
        require(reply.getvalue() == b"NYanswer")
        solve.assert_called_once_with(b"test")

    # A broken listener cannot send a short or oversized frame to the solver.
    with patch.object(worker, "solve") as solve:
        for frame in (
            b"\x01",
            bytes(4),
            (REQUEST + 1).to_bytes(4, "big"),
            (4).to_bytes(4, "big") + bytes(64) + b"abc",
        ):
            try:
                worker.supervise(b"x" * 32, BytesIO(frame), BytesIO())
            except ValueError:
                continue
            raise AssertionError("invalid frame")
        solve.assert_not_called()
    # An incorrect key leaves the worker idle. A failed task consumes its one turn.
    server = SimpleNamespace(key=b"x" * 32, used=False)
    with patch.object(worker, "solve", side_effect=ValueError) as solve:
        for key in (b"y" * 32, server.key, server.key):
            try:
                serve(b"test", key, server)
            except ValueError:
                require(server.used == (key == server.key))
            else:
                raise AssertionError("unexpected answer")
        solve.assert_called_once_with(b"test")

    # A worker only asks for hardware evidence after accepting all files and stdout.
    materialize = worker.materialize
    with (
        tempfile.TemporaryDirectory() as directory,
        patch.object(
            worker, "materialize", lambda files, _: materialize(files, Path(directory))
        ),
        patch.object(worker, "execute") as execute,
        patch.object(worker, "attest") as attest,
    ):
        for change in (
            {"issued_at": 1},
            {"files": [[None, False, ""]]},
            {"files": [["a", 1, ""]]},
            {"files": [["a", False]]},
            {"files": [["a", False, None]]},
        ):
            try:
                worker.solve(encode({**job, **change}))
            except ValueError:
                pass
            else:
                raise AssertionError("invalid request")
        execute.assert_not_called()
        # Each request has a fresh working directory in a real deployment.
        for index, answer in enumerate((b"", b"a\0", b"\xff", b"a" * (OUTPUT + 1))):
            execute.return_value = answer
            try:
                worker.solve(encode(dict(job, files=[[str(index), False, ""]])))
            except ValueError:
                pass
            else:
                raise AssertionError("invalid answer")
        require(execute.call_count == 4)
        attest.assert_not_called()

    # The worker must close the output and stop the process group even on failure.
    for status, leftover in (
        (0, None),
        (1, None),
        (subprocess.TimeoutExpired("test", 60), None),
        (0, (0, 0)),
        (0, (123, 0)),
    ):
        with (
            patch.object(worker.subprocess, "Popen") as start,
            patch.object(worker.os, "killpg") as stop,
            patch.object(worker.os, "waitpid") as reap,
        ):
            child = start.return_value
            child.pid = 123
            child.wait.side_effect = [status, 0]
            if status == 0 and leftover is None:
                stop.side_effect = ProcessLookupError()
            reap.side_effect = [leftover or ChildProcessError()]
            try:
                worker.execute("test")
            except (ValueError, subprocess.TimeoutExpired):
                require(status != 0 or leftover is not None)
            else:
                require(status == 0 and leftover is None)
            stop.assert_called_once_with(child.pid, signal.SIGKILL)
            child.wait.assert_any_call(timeout=60)
            child.wait.assert_called_with(timeout=5)
            require(
                child.wait.call_count == 2 and start.call_args.kwargs["stdout"].closed
            )
            if status == 0:
                reap.assert_called_once_with(-child.pid, worker.os.WNOHANG)
