"""One approved request per worker. Only this parent can reach the dstack agent."""

import base64
import ctypes
import errno
import hmac
import http.client
import os
import resource
import signal
import socket
import subprocess
import sys
import tempfile
import time
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

from protocol import (
    EVIDENCE,
    MAX_FILES,
    OUTPUT,
    REPLY,
    REQUEST,
    admission_key,
    answer_bytes,
    binding,
    decode,
    decode_response,
    encode,
    evidence_bytes,
    path,
    payload,
    require,
    unpack,
)


def materialize(files, root):
    require(isinstance(files, list) and 0 < len(files) <= MAX_FILES)
    for entry in files:
        require(isinstance(entry, list) and len(entry) == 3)
        name, executable, data = entry
        require(
            isinstance(name, str)
            and isinstance(executable, bool)
            and isinstance(data, str)
        )
        dest = root / path(name)
        dest.parent.mkdir(parents=True, exist_ok=True)
        with dest.open("xb") as handle:
            handle.write(unpack(data))
        dest.chmod(0o755 if executable else 0o644)


def isolate():
    # Single-threaded fork. Fail before exec if any part of the sandbox is unavailable.
    lib = ctypes.CDLL("libseccomp.so.2")
    lib.seccomp_init.restype = ctypes.c_void_p
    # Native ABI only. Keep the system calls needed by short Bash and Python jobs.
    context = ctypes.c_void_p(lib.seccomp_init(0x50000 | errno.EPERM))
    require(context.value)
    allowed = b"""
        access arch_prctl brk capget chdir chmod clock_getres clock_gettime clock_nanosleep
        clone close close_range copy_file_range dup dup2 dup3 execve exit exit_group
        faccessat faccessat2 fadvise64 fchdir fchmod fchmodat fcntl fdatasync flock
        fork fstat fstatfs fsync ftruncate futex getcwd getdents64 getegid geteuid
        getgid getgroups getpgid getpgrp getpid getppid getrandom getrlimit getrusage
        getsid gettid gettimeofday getuid ioctl kill lseek lstat madvise mkdir mkdirat
        mmap mprotect mremap munmap nanosleep newfstatat open openat pipe pipe2 poll
        ppoll prctl pread64 prlimit64 pselect6 pwrite64 read readlink readlinkat readv
        rename renameat renameat2 restart_syscall rmdir rseq rt_sigaction rt_sigprocmask
        rt_sigreturn rt_sigsuspend rt_sigtimedwait sched_getaffinity sched_yield select
        set_robust_list set_tid_address sigaltstack stat statfs statx sysinfo tgkill
        time times truncate umask uname unlink unlinkat utimensat vfork wait4 waitid
        write writev
    """
    for syscall in allowed.split():
        nr = lib.seccomp_syscall_resolve_name(syscall)
        require(nr >= 0 and lib.seccomp_rule_add(context, 0x7FFF0000, nr, 0) == 0)
    # The C library retries with clone when clone3 is unavailable.
    require(
        lib.seccomp_rule_add(
            context,
            0x50000 | errno.ENOSYS,
            lib.seccomp_syscall_resolve_name(b"clone3"),
            0,
        )
        == 0
    )
    os.chroot("/jail")
    os.chdir("/work")
    os.setgroups([])
    os.setgid(65534)
    os.setuid(65534)
    resource.setrlimit(resource.RLIMIT_FSIZE, (OUTPUT + 1, OUTPUT + 1))
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
    require(lib.seccomp_load(context) == 0)


def execute(command):
    with tempfile.TemporaryFile() as result:
        child = subprocess.Popen(
            ["/bin/bash", "-c", command],
            stdin=subprocess.DEVNULL,
            stdout=result,
            stderr=subprocess.DEVNULL,
            env={"PATH": "/usr/bin:/bin", "HOME": "/tmp"},
            start_new_session=True,
            close_fds=True,
            preexec_fn=isolate,  # noqa: PLW1509 - single threaded PID 1
        )
        try:
            require(child.wait(timeout=60) == 0)
        finally:
            try:
                os.killpg(child.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            child.wait(timeout=5)
        # Ignore the listener. The filter forbids leaving the task group, even for an orphaned writer.
        try:
            os.waitpid(-child.pid, os.WNOHANG)
        except ChildProcessError:
            pass
        else:
            raise ValueError("background task")
        result.seek(0)
        return result.read(OUTPUT + 1)


def attest(report):
    with socket.socket(socket.AF_UNIX) as channel:
        channel.settimeout(30)
        channel.connect("/var/run/dstack.sock")
        conn = http.client.HTTPConnection("dstack")
        conn.sock = channel
        conn.request(
            "POST",
            "/Attest",
            encode({"report_data": report}),
            {"Content-Type": "application/json"},
        )
        evidence = decode_response(conn.getresponse(), EVIDENCE + 512)["attestation"]
        evidence_bytes(evidence)
        return evidence


def solve(request):
    job = decode(request)
    require(request == payload(job))
    require(abs(time.time() - job["issued_at"]) <= 120)
    materialize(job["files"], Path("/jail/work"))
    answer = answer_bytes(execute(job["command"]))
    evidence = attest(binding(request, answer))
    return encode(
        {"attestation": evidence, "answer": base64.b64encode(answer).decode()}
    )


def supervise(key, reader, writer):
    # The listener has no key. Check the frame again here before decoding any files or running a command.
    while header := reader.read(4):
        size = int.from_bytes(header, "big")
        require(len(header) == 4 and 0 < size <= REQUEST)
        admission = reader.read(64)
        request = reader.read(size)
        require(len(request) == size)
        mac = hmac.digest(key, request, "sha256").hex().encode()
        if not hmac.compare_digest(mac, admission):
            writer.write(b"N")
            writer.flush()
            continue
        writer.write(b"Y")
        writer.flush()
        writer.write(solve(request))
        return


def submit(request, admission, reader, writer):
    writer.write(len(request).to_bytes(4, "big") + admission.encode("ascii") + request)
    writer.flush()
    status = reader.read(1)
    if status == b"N":
        return None
    require(status == b"Y")
    result = reader.read(REPLY + 1)
    require(0 < len(result) <= REPLY)
    return result


class Job(BaseHTTPRequestHandler):
    def setup(self):
        super().setup()
        self.connection.settimeout(30)
        signal.alarm(30)

    def handle(self):
        try:
            super().handle()
        finally:
            signal.alarm(0)

    def log_message(self, *args):
        pass

    def do_POST(self):
        self.close_connection = True
        try:
            require(not self.server.used and self.path == "/run")
            require("Transfer-Encoding" not in self.headers)
            (length,) = self.headers.get_all("Content-Length", [])
            (admission,) = self.headers.get_all("X-Admission", [])
            require(len(admission) == 64 and admission.isascii())
            size = int(length)
            require(0 < size <= REQUEST)
            request = self.rfile.read(size)
            require(len(request) == size)
            self.server.used = True
            signal.alarm(115)
            result = self.server.submit(request, admission)
            self.server.used = result is not None
            require(result)
        except Exception:  # noqa: BLE001 - opaque errors on the public listener
            self.send_error(400, "No answer")
            return
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(result)))
        self.end_headers()
        self.wfile.write(result)


def listen():
    require(os.getuid() == os.getgid() == 65532 and not os.getgroups())
    require("DONAGENT_TEE_KEY" not in os.environ)
    with HTTPServer(("0.0.0.0", 8080), Job) as server:
        server.submit = lambda request, admission: submit(
            request, admission, sys.stdin.buffer, sys.stdout.buffer
        )
        server.used = False

        def expire(*_):
            if server.used:
                os._exit(1)
            raise TimeoutError()

        signal.signal(signal.SIGALRM, expire)
        signal.signal(signal.SIGTERM, lambda *_: os._exit(1))
        deadline = time.monotonic() + 900
        while not server.used and time.monotonic() < deadline:
            server.timeout = max(0, deadline - time.monotonic())
            server.handle_request()


def main():
    require(os.getpid() == 1 and os.getuid() == 0)
    key = admission_key(os.environ.pop("DONAGENT_TEE_KEY"))
    # PID 1 must handle these signals explicitly, even if the listener stalls.
    signal.signal(signal.SIGTERM, lambda *_: os._exit(1))
    signal.signal(signal.SIGALRM, lambda *_: os._exit(1))
    signal.alarm(1050)
    with subprocess.Popen(
        [sys.executable, "-B", __file__, "--listen"],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        env={},
        user=65532,
        group=65532,
        extra_groups=(),
    ) as listener:
        with listener.stdin, listener.stdout:
            supervise(key, listener.stdout, listener.stdin)
        require(listener.wait(timeout=35) == 0)


if __name__ == "__main__":
    if sys.argv[1:] == ["--listen"]:
        listen()
    else:
        main()
