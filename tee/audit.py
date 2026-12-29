# usage: python3 -EB tee/audit.py tdx.json record.json
"""Recheck the evidence against the predicate of an already verified GitHub attestation."""

import re
import subprocess
import sys
from pathlib import Path

import client
from protocol import REQUEST, decode, digest, require, same


def audit(evidence, record):
    job = evidence["request"]
    proof = record["tee"]
    request, answer, summary = client.archived(evidence, proof)
    tests = record["tests"]
    cloud = record["cloud"]
    require(
        record["machine"] == "tdx"
        and record["rehearsal"] is False
        and record["guest"] is False
        and record.get("seconds") is None
        and record.get("signer") is None
        and same(record["change"]["files"], 1)
        and tests["passed"] is True
        and tests["command"].strip()
        and tests["image"].strip()
        and re.fullmatch("[0-9a-f]{64}", tests["environment"])
        and same(cloud["base_exit"], 1)
        and cloud["requested_sha256"] == digest(job["command"].encode())
        and all(
            same(job[field], record["run"][field]) for field in ("run_id", "attempt")
        )
        and all(
            same(job[field], record[field])
            for field in ("repository", "task", "base", "job")
        )
    )
    checked = client.verify(evidence["attestation"])
    summary.update(client.check(job, request, answer, checked))
    require(same(summary, proof))


def read(name, limit):
    with Path(name).open("rb") as stream:
        data = stream.read(limit + 1)
    require(len(data) <= limit)
    return decode(data)


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit("usage: python3 -EB tee/audit.py tdx.json record.json")
    try:
        archive = read(sys.argv[1], REQUEST + client.REPLY + 1024)
        record = read(sys.argv[2], REQUEST)
        audit(archive, record)
    except (OSError, subprocess.SubprocessError):
        sys.exit("TDX audit could not finish. Check the two files and Docker.")
    except Exception:  # noqa: BLE001 - keep untrusted fields out of terminal output
        sys.exit("TDX audit failed. Check the evidence, record and measurements.")
    print(
        "TDX evidence matches this record. Verify its GitHub signature and current project policy separately."
    )
