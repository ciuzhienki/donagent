"""Import a single verified file and check its exact bytes again after Git packs it."""

import subprocess
import sys
from pathlib import Path

import client
from protocol import decode, digest, encode, require, same


def apply(directory, packed):
    plan = decode((directory / "plan.json").read_bytes())
    proof = decode((directory / "ledger.json").read_bytes())["tee"]
    evidence = decode((directory / "tdx.json").read_bytes())
    _, answer, _ = client.archived(evidence, proof)
    job = evidence["request"]
    name = job["output"]
    require(
        plan["machine"] == "tdx"
        and plan["paths"] == [name]
        and job["plan_sha256"] == digest(encode(plan))
        and job["command"] == plan["run"]
        and job["pins"] == plan["policy"]["jobs"][job["job"]]["tee"][plan["platform"]]
        and all(
            same(job[k], plan[k])
            for k in ("platform", "repository", "base", "task", "job")
        )
    )
    if packed:
        change = decode((directory / "change.json").read_bytes())
        require(same(change["files"], 1))
        git = ["git", "--git-dir", str(directory / "base.git")]
        names = subprocess.check_output(
            git
            + [
                "diff-tree",
                "-r",
                "--no-renames",
                "--name-only",
                "-z",
                plan["base"],
                change["tree"],
            ]
        )
        require(names == name.encode() + b"\0")
        entry = subprocess.check_output(
            git + ["ls-tree", "-z", change["tree"], "--", ":(literal)" + name]
        )
        require(entry.startswith(b"100644 blob "))
        blob = subprocess.check_output(
            git + ["cat-file", "blob", change["tree"] + ":" + name]
        )
        require(blob == answer)
        return

    require((directory / "tdx.answer").read_bytes() == answer)
    root = directory / "files"
    (root / ".git").rename(directory / "base.git")
    dest = root / name
    require(dest.resolve() == dest and (not dest.exists() or dest.is_file()))
    dest.parent.mkdir(parents=True, exist_ok=True)
    dest.write_bytes(answer)
    dest.chmod(0o644)
    (directory / "answer.txt").write_text(
        "GitHub verified a fresh TDX report binding this job to its answer. The independent check runs on GitHub.\n"
    )


if __name__ == "__main__":
    if len(sys.argv) != 3 or sys.argv[2] not in ("answer", "packed"):
        sys.exit("usage: python3 -EB tee/import.py DIRECTORY answer|packed")
    try:
        apply(Path(sys.argv[1]).resolve(), sys.argv[2] == "packed")
    except Exception:  # noqa: BLE001 - keep untrusted data out of workflow commands
        sys.exit("TDX import failed. Check the plan, evidence and answer file.")
