"""One timer tick on a machine whose owner chose the project, job, and image."""

import argparse
import fcntl
import json
import os
import re
import secrets
import select
import signal
import subprocess
import sys
import tempfile
import time
import tomllib
from pathlib import Path

HERE = Path(__file__).resolve().parent
LIMIT = 1 << 20
WEEK = 7 * 86400


def require(condition, message="invalid worker configuration"):
    if not condition:
        raise ValueError(message)


def run(*args, data=None, timeout=90, env=None):
    return subprocess.run(
        args,
        input=data if data is not None else b"",
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        timeout=timeout,
        check=True,
    ).stdout


def api(path):
    return json.loads(run("gh", "api", path))


def contents(project, ref, name):
    return run(
        "gh",
        "api",
        "--header",
        "Accept: application/vnd.github.raw+json",
        f"repos/{project}/contents/.github/{name}?ref={ref}",
    ).decode()


def validate(config):
    for name in ("project", "fork"):
        require(re.fullmatch(r"[A-Za-z0-9-]+/[A-Za-z0-9][A-Za-z0-9_.-]*", config[name]))
    for name in ("machine", "job"):
        require(re.fullmatch("[a-z0-9][a-z0-9-]{0,39}", config[name]))
    require(re.fullmatch("sha256:[0-9a-f]{64}", config["image"]))
    require(Path(config["key"]).is_absolute())
    require(1 <= config["minutes"] <= 120 and type(config["minutes"]) is int)
    require(
        re.fullmatch(
            r"[A-Za-z0-9_-]+(?:/[A-Za-z0-9_-]+)*(?:[.][A-Za-z0-9]+)?", config["output"]
        )
    )
    require(not config["output"].startswith("-"))
    if "runs" in config:
        require(re.fullmatch("[a-zA-Z0-9][a-zA-Z0-9_.-]*", config["runs"]))


def ticket(config):
    """Only the default branch may offer work. Read the entire decision at one revision."""
    project, machine, job = (config[k] for k in ("project", "machine", "job"))
    source = api(f"repos/{project}")
    require(
        source["full_name"] == project
        and source["visibility"] == "public"
        and not source["archived"],
        "project unavailable",
    )
    ref = api(f"repos/{project}/commits/HEAD")["sha"]
    require(re.fullmatch("[0-9a-f]{40}", ref))
    request = json.loads(contents(project, ref, "donagent-queue.json")).get(machine)
    if not request:
        return None
    require(
        set(request) == {"id", "issue", "job", "base", "expires"}
        and type(request["expires"]) is int
    )
    if request["job"] != job or request["expires"] <= time.time():
        return None
    base, issue = request["base"], request["issue"]
    require(type(issue) is int and issue > 0 and re.fullmatch("[0-9a-f]{40}", base))
    require(re.fullmatch("[a-z0-9][a-z0-9-]{0,39}", request["id"]))
    require(
        api(f"repos/{project}/compare/{base}...{ref}")["merge_base_commit"]["sha"]
        == base,
        "unapproved base",
    )
    policy = tomllib.loads(contents(project, ref, "donagent.toml"))
    if not policy.get("open", True):
        return None
    owner = api("user")
    device = policy["machines"][machine]
    task = policy["jobs"][job]
    public = config["key"] if config["key"].endswith(".pub") else config["key"] + ".pub"
    key = " ".join(Path(public).read_text().split()[:2])
    require(
        device["id"] == owner["id"]
        and device["key"] == key
        and key.startswith("ssh-ed25519 "),
        "machine not registered",
    )
    require(
        machine in task["machines"]
        and "tee" not in task
        and task["paths"] == [config["output"]],
        "job not approved",
    )
    repo = api("repos/" + config["fork"])
    require(
        repo["owner"]["id"] == owner["id"]
        and repo["full_name"] == config["fork"]
        and repo["visibility"] == "public",
        "unknown destination",
    )
    require(
        config["fork"] == project or repo["parent"]["id"] == source["id"],
        "unrelated fork",
    )
    account = owner["login"]
    require(re.fullmatch("[A-Za-z0-9_-]+", account))
    status = run(
        HERE.parent / "scripts/blocked",
        account,
        str(owner["id"]),
        "--status",
        env=dict(os.environ, GITHUB_REPOSITORY=project),
    ).strip()
    if status not in (b"exempt", b"verified", b"ordinary"):
        return None
    item = api(f"repos/{project}/issues/{issue}")
    if (
        item["state"] != "open"
        or "pull_request" in item
        or task["label"] not in [label["name"] for label in item["labels"]]
    ):
        return None
    return request, account, status


def git(root, *args, data=None):
    return run("git", "-C", root, "-c", "core.hooksPath=/dev/null", *args, data=data)


def url(name):
    return f"https://github.com/{name}.git"


def compute(root, config, base):
    # Only the image chosen locally supplies the entry point. No host mounts, credentials, or network.
    name = "donagent-" + secrets.token_hex(12)
    with tempfile.TemporaryFile() as source:
        subprocess.run(
            ["git", "-C", root, "archive", "--format=tar", base],
            stdout=source,
            check=True,
            timeout=60,
        )
        require(source.tell() <= 256 << 20, "source too large")
        source.seek(0)
        args = [
            "docker",
            "run",
            "--rm",
            "--name",
            name,
            "--pull=never",
            "--interactive",
            "--network=none",
            "--read-only",
            "--user=65534:65534",
            "--cap-drop=ALL",
            "--security-opt=no-new-privileges",
            "--pids-limit=256",
            "--memory=2g",
            "--memory-swap=2g",
            "--cpus=2",
            "--log-driver=none",
            "--tmpfs=/tmp:rw,exec,nosuid,nodev,size=1g,mode=1777",
            "--workdir=/tmp",
            "--entrypoint=/usr/local/bin/donagent-job",
            config["image"],
            base,
        ]
        try:
            with subprocess.Popen(
                args, stdin=source, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL
            ) as child:
                deadline = time.monotonic() + config["minutes"] * 60
                try:
                    answer = bytearray()
                    while True:
                        left = deadline - time.monotonic()
                        require(
                            left > 0 and select.select([child.stdout], [], [], left)[0],
                            "job timed out",
                        )
                        chunk = os.read(child.stdout.fileno(), LIMIT + 1 - len(answer))
                        if not chunk:
                            break
                        answer.extend(chunk)
                        require(len(answer) <= LIMIT, "answer too large")
                    require(
                        child.wait(timeout=deadline - time.monotonic()) == 0,
                        "job failed",
                    )
                finally:
                    if child.poll() is None:
                        child.kill()
        finally:
            subprocess.run(
                ["docker", "rm", "--force", name],
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                timeout=30,
                check=False,
            )
        data = bytes(answer)
        require(
            0 < len(data) <= LIMIT and b"\x00" not in data and data.decode().strip(),
            "invalid answer",
        )
        return data


def publish(root, config, request, account, data, branch):
    blob = git(root, "hash-object", "-w", "--stdin", data=data).decode().strip()
    git(root, "update-index", "--add", "--cacheinfo", "100644", blob, config["output"])
    tree = git(root, "write-tree").decode().strip()
    # An orphan commit carries only the answer. The run reads it by path.
    message = f"Answer {config['project']}#{request['issue']} on {request['base']} for {config['job']} ({request['id']})"
    commit = (
        git(
            root,
            "-c",
            "gpg.format=ssh",
            "-c",
            "user.signingkey=" + config["key"],
            "-c",
            "user.name=" + account,
            "-c",
            f"user.email={account}@users.noreply.github.com",
            "commit-tree",
            "-S",
            tree,
            "-m",
            message,
        )
        .decode()
        .strip()
    )
    ref = "refs/heads/" + branch
    git(
        root,
        "-c",
        "credential.helper=",
        "-c",
        "credential.helper=!gh auth git-credential",
        "push",
        "--no-follow-tags",
        "--force-with-lease=" + ref + ":",
        url(config["fork"]),
        f"{commit}:{ref}",
    )


def poll(config, state, path=None):
    validate(config)
    selection = ticket(config)
    if not selection:
        return
    request, account, status = selection
    branch = f"answer/{config['machine']}/{request['id']}"
    marker = state / ("returned-" + request["id"])
    if marker.exists():
        return
    errors = state / "failures.json"
    recent = json.loads(errors.read_text()) if errors.exists() else []
    recent = [when for when in recent if when > time.time() - WEEK]
    if len(recent) >= 3 and status == b"ordinary":
        print("Paused after three interrupted attempts this week.")
        return
    if run("git", "ls-remote", "--heads", url(config["fork"]), "refs/heads/" + branch):
        print("An answer branch already exists. No action taken.")
        return
    with tempfile.TemporaryDirectory() as root:
        git(root, "init", "--quiet", "--bare")
        git(
            root,
            "fetch",
            "--no-tags",
            "--depth=1",
            url(config["project"]),
            request["base"],
        )
        # Count a lost process too. Network failures before or after computation do not count.
        errors.write_text(json.dumps([*recent, time.time()]))
        data = compute(root, config, request["base"])
        errors.write_text("[]")
        if ticket(config) != selection or (
            path and json.loads(path.read_text()) != config
        ):
            print("Approval changed. Discarded the answer.")
            return
        publish(root, config, request, account, data, branch)
    marker.write_text(branch)
    print("Returned signed answer on", branch)
    if "runs" in config:
        run(
            "gh",
            "workflow",
            "run",
            "donagent.yml",
            "--repo",
            account + "/" + config["runs"],
            "-f",
            "project=" + config["fork"],
            "-f",
            f"work={request['issue']}",
            "-f",
            "agent=compute",
            "-f",
            "provider=usual",
            "-f",
            "model=" + config["job"],
            "-f",
            "answer=" + branch,
        )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("config", type=Path)
    options = parser.parse_args()
    os.umask(0o077)
    os.environ.update(
        GH_HOST="github.com",
        GH_PROMPT_DISABLED="1",
        GIT_CONFIG_GLOBAL=os.devnull,
        GIT_CONFIG_NOSYSTEM="1",
        GIT_DEFAULT_HASH="sha1",
        GIT_TERMINAL_PROMPT="0",
        GIT_ALLOW_PROTOCOL="https",
    )
    state = options.config.with_name(options.config.name + ".state")
    state.mkdir(exist_ok=True, mode=0o700)

    def interrupt(*_):
        raise KeyboardInterrupt

    signal.signal(signal.SIGTERM, interrupt)
    with (state / ".lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        poll(json.loads(options.config.read_text()), state, options.config)


if __name__ == "__main__":
    try:
        main()
    except (
        OSError,
        ValueError,
        KeyError,
        TypeError,
        subprocess.SubprocessError,
    ) as error:
        sys.exit("Worker stopped: " + str(error))
