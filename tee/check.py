"""Exercise the actual plan, Git tree, pack, import, and record without Docker or a cloud."""

import base64
import http.client
import subprocess
import sys
from pathlib import Path
from unittest.mock import patch

import audit
import check_machine
import check_worker
import client
import worker
from protocol import (
    EVIDENCE,
    OUTPUT,
    decode,
    digest,
    encode,
    payload,
    require,
    unpack,
)


def refused(function, *args):
    try:
        function(*args)
    except (KeyError, ValueError, subprocess.SubprocessError):
        return
    raise AssertionError("unexpected acceptance")


def transport():
    for invalid in (b"", b"invalid-admission-key", b"a" * 63):
        result = subprocess.run(
            [sys.executable, "-EB", client.__file__, "unused", "unused", "1", "1"],
            input=invalid,
            capture_output=True,
            check=False,
        )
        require(
            result.returncode == 1
            and not result.stdout
            and b"DONAGENT_TEE_KEY" in result.stderr
            and b"No request was sent" in result.stderr
            and (not invalid or invalid not in result.stderr)
        )
    gateway = "worker-8080.dstack-pha-node.phala.network"
    numbered = "a" * 40 + "-8080.dstack-pha1-prod5.phala.network"
    ip = "1.2.3.4"
    with (
        patch.object(http.client, "HTTPSConnection") as https,
        patch.object(http.client, "HTTPConnection") as plain,
    ):
        for platform, endpoint in (
            ("gcp", "127.0.0.1"),
            ("gcp", "169.254.169.254"),
            ("gcp", gateway),
            ("phala", ip),
            ("phala", "phala.network"),
            ("phala", "https://outside.example"),
            ("phala", numbered + ".example"),
            ("phala", numbered.replace("-8080.", "-8081.")),
            ("phala", numbered.replace("pha1-", "phaX-")),
        ):
            refused(client.remote, platform, endpoint, b"", b"")
        https.assert_not_called()
        plain.assert_not_called()
        for platform, endpoint, connect, port in (
            ("phala", gateway, https, 443),
            ("phala", numbered, https, 443),
            ("gcp", ip, plain, 8080),
        ):
            connect.reset_mock()
            connection = connect.return_value
            response = connection.getresponse.return_value
            response.status = 200
            response.length = 0
            reply = {"answer": "eA==", "attestation": "ab"}
            response.read.return_value = encode(reply)
            args = (platform, endpoint, b"contents", b"x" * 32)
            require(client.remote(*args) == reply)
            connect.assert_called_once_with(endpoint, port, timeout=105)
            response.read.assert_called_once_with(client.REPLY + 1)
            connection.close.assert_called_once()
            for status, left, data in (
                (302, 0, b"{}"),
                (200, 1, b"{}"),
                (200, 0, b"{}" + b" " * client.REPLY),
                (200, 0, b'{"answer":"one","answer":"two"}'),
            ):
                response.status, response.length, response.read.return_value = (
                    status,
                    left,
                    data,
                )
                refused(client.remote, *args)
            require(connection.close.call_count == 5)


def verifier():
    with (
        patch.object(subprocess, "check_output") as run,
        patch.object(subprocess, "run") as remove,
    ):
        for malformed in ("", "f", "0g", "ab cd", "ab" * EVIDENCE):
            refused(client.verify, malformed)
        run.assert_not_called()
        for invalid in (b'{"is_valid":', b'{"is_valid":false,"is_valid":true}'):
            run.return_value = invalid
            refused(client.verify, "ab")
            remove.assert_called_once()
            remove.reset_mock()
        run.return_value = b'{"is_valid":true}'
        require(client.verify("ab") == {"is_valid": True})
        remove.assert_not_called()
        run.side_effect = subprocess.TimeoutExpired("docker", 125)
        refused(client.verify, "ab")
        command = run.call_args.args[0]
        require(client.VERIFIER in command and run.call_args.kwargs["timeout"] == 125)
        require(
            remove.call_args.args[0]
            == ["docker", "rm", "-f", command[command.index("--name") + 1]]
        )
        require(remove.call_args.kwargs["timeout"] > 0)


def standin(platform, attestation):
    return {
        "is_valid": True,
        "details": {
            "app_info": {
                "device_id": "1" * 64,
                "mr_system": "f" * 64,
                "instance_id": "a" * 40,
                "os_image_hash": "f" * 64,
                "compose_hash": "f" * 64,
                "mr_aggregated": "f" * 64,
            },
            "report_data": attestation,
            "key_provider": {"name": "kms", "id": "ab"},
            "tee_variant": "dstack-tdx" if platform == "phala" else "dstack-gcp-tdx",
            "tcb_status": "UpToDate",
            "advisory_ids": [],
            "event_log_verified": True,
            "quote_verified": True,
            "os_image_hash_verified": True,
            "acpi_tables_verified": True,
            "os_image_is_dev": None,
        },
    }


def recheck(directory):
    archive = audit.read(directory / "tdx.json", client.REQUEST + client.REPLY + 1024)
    record = audit.read(directory / "record.json", client.REQUEST)
    refused(audit.read, directory / "record.json", 1)
    checked = standin(archive["request"]["platform"], archive["attestation"])
    with patch.object(client, "verify", return_value=checked) as verify:
        audit.audit(archive, record)
        verify.assert_called_once_with(archive["attestation"])
        verify.reset_mock()
        for changed in (
            dict(archive, verifier="different"),
            dict(archive, answer="eA=="),
            dict(archive, attestation="cd"),
            dict(archive, request=dict(archive["request"], attempt=2)),
        ):
            refused(audit.audit, changed, record)
        incomplete = record["tee"].copy()
        del incomplete["device"]
        for changed in (
            dict(record, base="wrong"),
            dict(record, guest=True),
            dict(record, rehearsal=True),
            dict(record, seconds=7),
            dict(record, signer={}),
            dict(record, run=dict(record["run"], attempt=True)),
            dict(record, change=dict(record["change"], files=2)),
            dict(record, tests=dict(record["tests"], passed=False)),
            dict(record, tests=dict(record["tests"], environment="")),
            dict(record, cloud=dict(record["cloud"], base_exit=True)),
            dict(record, cloud=dict(record["cloud"], requested_sha256=digest(b""))),
            dict(record, tee=dict(record["tee"], output="elsewhere.txt")),
            dict(record, tee=dict(record["tee"], aggregate="0" * 64)),
            dict(record, tee=incomplete),
        ):
            refused(audit.audit, archive, changed)
        verify.assert_not_called()
        other = dict(record["tee"], instance="b" * 40)
        refused(audit.audit, archive, dict(record, tee=other))
        verify.assert_called_once_with(archive["attestation"])


def simulate(directory):
    jail = directory / "mock"
    jail.mkdir()
    evidence = {}
    materialize = worker.materialize

    def remote(platform, endpoint, request, key):
        require(platform == plan["platform"] and key == b"x" * 32)
        with (
            patch.object(
                worker, "materialize", lambda files, _: materialize(files, jail)
            ),
            patch.object(worker, "execute", return_value=b"answer\n") as execute,
            patch.object(
                worker, "attest", lambda report: evidence.setdefault("data", report)
            ),
        ):
            refused(check_worker.serve, request, b"y" * 32)
            execute.assert_not_called()
            reply = check_worker.serve(request, key)
            execute.assert_called_once_with("bash count")
        require((jail / "count").read_bytes() == b"echo answer\n")
        return reply

    def verify(attestation):
        require(attestation == evidence["data"])
        return standin(plan["platform"], attestation)

    plan = decode((directory / "plan.json").read_bytes())
    with patch.object(client, "verify", verify), patch.object(client, "remote", remote):
        client.run(directory, "mock", 1, 1, b"x" * 32)
    artifact = decode((directory / "tdx.json").read_bytes())
    job = artifact["request"]
    report = verify(artifact["attestation"])
    request = encode(job)
    proof = decode((directory / "ledger.json").read_bytes())["tee"]
    require(
        digest(request) == proof["request_sha256"]
        and digest(unpack(artifact["answer"])) == proof["answer_sha256"]
    )
    with patch("builtins.print"):
        check_machine.check(directory)
    deadlines(directory, artifact, report)
    failures(artifact, report)
    check_worker.check(job)
    transport()
    verifier()

    packed_answer(directory, artifact)


def deadlines(directory, artifact, report):
    job = artifact["request"]
    # Nothing should be available for import after a timeout on either leg.
    scratch = directory / "timeout"
    scratch.mkdir()
    (scratch / "plan.json").write_bytes((directory / "plan.json").read_bytes())
    for times in ([0, 241], [0, 60, 241]):
        with (
            patch.object(client, "remote", return_value=artifact),
            patch.object(client, "verify", return_value=report) as checked,
            patch.object(client, "make_request", return_value=job),
            patch.object(client.time, "monotonic", side_effect=times),
        ):
            refused(client.run, scratch, "mock", 1, 1, b"x" * 32)
            require(checked.call_count == len(times) - 2)
            require(list(scratch.iterdir()) == [scratch / "plan.json"])


def failures(artifact, report):
    job = artifact["request"]
    request = payload(job)
    answer = unpack(artifact["answer"])
    for field, value in (
        ("challenge", "x"),
        ("base", "x"),
        ("command", " "),
        ("files", []),
        ("attempt", True),
        ("run_id", 0),
        ("issued_at", 0),
        ("task", dict(job["task"], kind="pull")),
        ("pins", dict(job["pins"], kms="")),
    ):
        refused(payload, {**job, field: value})
    with patch.object(worker, "materialize") as files:
        refused(worker.solve, encode(dict(job, issued_at=1)))
        files.assert_not_called()
    # A second, well-formed request cannot use the evidence of the first.
    for name, value in (
        ("challenge", digest(request)),
        ("base", digest(answer)),
        ("command", "true"),
        ("files", [["input", False, ""]]),
        ("attempt", 2),
    ):
        other = {**job, name: value}
        refused(client.check, other, payload(other), answer, report)
    for data in (b"", b"a\0b", b"\xff", b"a" * (OUTPUT + 1)):
        refused(
            client.result,
            job,
            request,
            dict(artifact, answer=base64.b64encode(data).decode()),
        )
    # A valid hardware report cannot supply the project's missing approvals.
    refused(client.check, dict(job, pins={}), request, answer, report)
    refused(client.check, job, request, b"different", report)
    refused(client.check, job, request, answer, dict(report, is_valid=False))
    for field, value in (
        (
            "tee_variant",
            "dstack-gcp-tdx" if job["platform"] == "phala" else "dstack-tdx",
        ),
        ("tcb_status", "OutOfDate"),
        ("advisory_ids", ["issue"]),
        ("event_log_verified", False),
        ("key_provider", {"name": "local"}),
        ("key_provider", {"name": "kms", "id": "cd"}),
        ("os_image_is_dev", True),
        ("quote_verified", False),
        ("os_image_hash_verified", False),
    ):
        refused(
            client.check,
            job,
            request,
            answer,
            {"is_valid": True, "details": {**report["details"], field: value}},
        )
    details = report["details"].copy()
    if job["platform"] == "phala":
        details["acpi_tables_verified"] = False
        refused(client.check, job, request, answer, dict(report, details=details))
    del details["acpi_tables_verified"]
    acpi = (job, request, answer, dict(report, details=details))
    if job["platform"] == "phala":
        refused(client.check, *acpi)
    else:
        client.check(*acpi)
    for field in (
        "os_image_hash",
        "compose_hash",
        "mr_system",
        "mr_aggregated",
        "device_id",
        "instance_id",
    ):
        details = report["details"].copy()
        details["app_info"] = {
            **details["app_info"],
            field: "0" * len(details["app_info"][field]),
        }
        refused(client.check, job, request, answer, dict(report, details=details))


def packed_answer(directory, artifact):
    compute = ["scripts/contribute/compute", directory]
    (directory / "tdx.json").write_bytes(encode(dict(artifact, verifier="other")))
    require(
        subprocess.run(compute, check=False, stderr=subprocess.DEVNULL).returncode != 0
    )
    require(
        (directory / "files/.git").is_dir()
        and not (directory / "files/count.txt").exists()
    )
    (directory / "tdx.json").write_bytes(encode(artifact))
    subprocess.check_call(compute)
    pack = [
        directory / "bin/donagent",
        "pack",
        "--plan",
        directory / "plan.json",
        "--git",
        directory / "base.git",
        "--files",
        directory / "files",
        "--answer",
        directory / "answer.txt",
        "--output",
        directory,
    ]
    packed = [sys.executable, "-EB", "tee/import.py", directory, "packed"]
    subprocess.check_call(pack)
    subprocess.check_call(packed)
    (directory / "files/count.txt").write_bytes(b"different\n")
    subprocess.check_call(pack)
    require(
        subprocess.run(packed, check=False, stderr=subprocess.DEVNULL).returncode != 0
    )
    (directory / "files/count.txt").write_bytes(b"answer\n")
    subprocess.check_call(pack)


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[2] == "audit":
        recheck(Path(sys.argv[1]))
    else:
        simulate(Path(sys.argv[1]))
