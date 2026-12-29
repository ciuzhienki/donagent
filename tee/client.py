"""GitHub side. No project program runs here. A local, pinned dstack verifier checks the quote."""

import base64
import hmac
import http.client
import io
import ipaddress
import re
import secrets
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from protocol import (
    MAX_FILES,
    REPLY,
    REQUEST,
    VARIANT,
    VERSION,
    admission_key,
    answer_bytes,
    binding,
    decode,
    decode_response,
    digest,
    encode,
    evidence_bytes,
    path,
    payload,
    phala_host,
    require,
    same,
    unpack,
)

VERIFIER = "ghcr.io/dstack-tee/dstack-verifier@sha256:b8ffcfaedb06db2a11c18d8f34df8dd45bce8a51cf1571aee7da928049c2eed8"
LIMIT = 240


def inputs(repo, base):
    def git(*args):
        return subprocess.check_output(
            ["git", *args], cwd=repo, stderr=subprocess.DEVNULL
        )

    require(git("rev-parse", "HEAD").decode().strip() == base)
    entries = git("ls-tree", "-rlz", base).split(b"\0")[:-1]
    require(0 < len(entries) <= MAX_FILES)
    files = []
    size = 0
    for item in entries:
        info, name = item.split(b"\t", 1)
        mode, kind, oid, length = info.split()
        require(kind == b"blob" and mode in (b"100644", b"100755"))
        size += 4 * ((int(length) + 2) // 3)
        require(size <= REQUEST)
        files.append((path(name.decode()), mode == b"100755", oid))
    # Read objects directly to avoid checkout filters.
    objects = subprocess.check_output(
        ["git", "cat-file", "--batch"],
        cwd=repo,
        input=b"".join(oid + b"\n" for _, _, oid in files),
    )
    batch = io.BytesIO(objects)
    result = []
    for name, executable, oid in files:
        header = batch.readline()
        found, kind, length = header.split()
        require(found == oid and kind == b"blob")
        end = int(length)
        result.append([name, executable, base64.b64encode(batch.read(end)).decode()])
        require(batch.read(1) == b"\n")
    return result


def make_request(plan, repo, run, attempt):
    platform = plan["platform"]
    job = plan["policy"]["jobs"][plan["job"]]
    require(
        platform in VARIANT
        and plan["machine"] == "tdx"
        and plan["guest"] is False
        and plan["rehearsal"] is False
        and plan["answer"] is None
        and plan["elsewhere"] is False
        and plan["signers"] == {}
        and plan["run"] == job["tee"]["command"]
        and plan["policy"]["environment"]["test"] == job["check"]
        and plan["paths"] == job["paths"]
        and len(plan["paths"]) == 1
    )
    files = inputs(repo, plan["base"])
    return {
        "version": VERSION,
        "platform": platform,
        "pins": job["tee"][platform],
        "run_id": run,
        "attempt": attempt,
        "issued_at": int(time.time()),
        "challenge": secrets.token_hex(32),
        "plan_sha256": digest(encode(plan)),
        "base": plan["base"],
        "job": plan["job"],
        "task": plan["task"],
        "repository": plan["repository"],
        "command": plan["run"],
        "output": path(plan["paths"][0]),
        "files": files,
    }


def remote(platform, endpoint, request, key):
    # The inputs are public. Authenticate admission separately from the returned evidence.
    # Only fixed ports and literal public IPs or a Phala gateway. No proxies or redirects.
    if platform == "phala":
        phala_host(endpoint)
        conn = http.client.HTTPSConnection(endpoint, 443, timeout=105)
    else:
        require(platform == "gcp")
        ip = ipaddress.IPv4Address(endpoint)
        require(ip.is_global and not ip.is_multicast and not ip.is_reserved)
        conn = http.client.HTTPConnection(str(ip), 8080, timeout=105)
    try:
        conn.request(
            "POST",
            "/run",
            request,
            {
                "X-Admission": hmac.digest(key, request, "sha256").hex(),
                "Content-Type": "application/json",
            },
        )
        return decode_response(conn.getresponse(), REPLY)
    finally:
        conn.close()


def verify(attestation):
    # One shot. Only the verifier input is mounted. Its result file dies with the container.
    evidence_bytes(attestation)
    name = "donagent-verify-" + secrets.token_hex(16)
    with tempfile.TemporaryDirectory() as temp:
        source = Path(temp) / "request.json"
        source.write_bytes(encode({"attestation": attestation}))
        source.chmod(0o644)
        try:
            report = subprocess.check_output(
                [
                    "docker",
                    "run",
                    "--rm",
                    "--name",
                    name,
                    "--memory=2g",
                    "--pids-limit=256",
                    "--cap-drop=ALL",
                    "--security-opt=no-new-privileges",
                    "-v",
                    f"{source}:/tmp/request.json:ro",
                    VERIFIER,
                    "--config",
                    "/etc/dstack/dstack-verifier.toml",
                    "--verify",
                    "/tmp/request.json",
                ],
                timeout=125,
                stderr=subprocess.DEVNULL,
            )
            return decode(report)
        except BaseException:
            subprocess.run(
                ["docker", "rm", "-f", name],
                check=False,
                timeout=10,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
            raise


def result(job, request, reply):
    # Reject a malformed answer before running the hardware verifier.
    answer = answer_bytes(unpack(reply["answer"]))
    proof = {
        k: job[k]
        for k in ("platform", "pins", "output", "challenge", "run_id", "attempt")
    }
    proof.update(
        request_sha256=digest(request),
        answer_sha256=digest(answer),
        evidence_sha256=digest(evidence_bytes(reply["attestation"])),
    )
    return answer, proof


def measurements(instance, device, aggregate):
    require(
        re.fullmatch("[0-9a-f]{40}", instance)
        and instance != "0" * 40
        and re.fullmatch("[0-9a-f]{64}", device)
        and device not in ("0" * 64, digest(b""))
        and re.fullmatch("[0-9a-f]{64}", aggregate)
        and aggregate != "0" * 64
    )
    return {"instance": instance, "device": device, "aggregate": aggregate}


def archived(evidence, proof):
    require(evidence["verifier"] == VERIFIER)
    job = evidence["request"]
    request = payload(job)
    answer, fields = result(job, request, evidence)
    recorded = measurements(proof["instance"], proof["device"], proof["aggregate"])
    require(same(fields | recorded, proof))
    return request, answer, fields


def check(job, request, answer, report):
    platform = job["platform"]
    facts = report["details"]
    app = facts["app_info"]
    require(
        report["is_valid"] is True
        and facts["quote_verified"] is True
        and facts["event_log_verified"] is True
        and facts["os_image_hash_verified"] is True
        and (facts["os_image_is_dev"] is None or facts["os_image_is_dev"] is False)
        and facts["tee_variant"] == VARIANT[platform]
        and facts["key_provider"]["name"] == "kms"
        and re.fullmatch(r"(?:[0-9a-f]{2})+", facts["key_provider"]["id"])
        and (platform != "phala" or facts["acpi_tables_verified"] is True)
        and facts["tcb_status"] == "UpToDate"
        and facts["advisory_ids"] == []
        and facts["report_data"] == binding(request, answer)
    )
    pins = {
        "kms": digest(bytes.fromhex(facts["key_provider"]["id"])),
        "os": app["os_image_hash"],
        "compose": app["compose_hash"],
        "measurement": app["mr_system"],
    }
    require(all(re.fullmatch("[0-9a-f]{64}", value) for value in pins.values()))
    require(same(pins, job["pins"]))
    return measurements(app["instance_id"], app["device_id"], app["mr_aggregated"])


def run(directory, endpoint, run_id, attempt, key):
    plan = decode((directory / "plan.json").read_bytes())
    job = make_request(plan, directory / "files", run_id, attempt)
    started = time.monotonic()
    request = payload(job)
    reply = remote(job["platform"], endpoint, request, key)
    answer, proof = result(job, request, reply)
    attestation = reply["attestation"]
    require(time.monotonic() - started <= LIMIT)
    report = verify(attestation)
    proof.update(check(job, request, answer, report))
    require(time.monotonic() - started <= LIMIT)
    # Keep evidence separate from the patch. The runner signs its digest with the record.
    (directory / "tdx.json").write_bytes(
        encode(
            {
                "request": job,
                "attestation": attestation,
                "answer": reply["answer"],
                "verifier": VERIFIER,
            }
        )
    )
    (directory / "ledger.json").write_bytes(encode({"tee": proof}))
    (directory / "tdx.answer").write_bytes(answer)


if __name__ == "__main__":
    # Socket timeouts apply to individual reads. The whole operation has one deadline.
    def expire(*_):
        raise TimeoutError()

    signal.signal(signal.SIGALRM, expire)
    signal.alarm(LIMIT)
    try:
        try:
            key = admission_key(sys.stdin.read())
        except ValueError:
            sys.exit(
                "Missing or invalid DONAGENT_TEE_KEY. Check the donagent environment "
                "and the caller's secret mapping. No request was sent."
            )
        run(
            Path(sys.argv[1]),
            sys.argv[2],
            int(sys.argv[3]),
            int(sys.argv[4]),
            key,
        )
    except (TimeoutError, subprocess.TimeoutExpired):
        sys.exit("TDX verification timed out. Check the worker and remove the lease.")
    except Exception:  # noqa: BLE001 - never echo untrusted responses into Actions commands
        sys.exit(
            "TDX verification failed. Check the endpoint, admission key, workload, measurements and verifier."
        )
    finally:
        signal.alarm(0)
