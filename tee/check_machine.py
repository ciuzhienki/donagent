"""Exercise the two lease lifecycles without Docker, credentials, or a cloud."""

import json
import os
import shutil
import subprocess
import tempfile
from pathlib import Path
from unittest.mock import patch

import machine
from protocol import require


def refuses(function, *args):
    try:
        function(*args)
    except (OSError, RuntimeError, ValueError):
        return
    raise AssertionError("expected a refusal")


def lifecycle(state):
    calls = []
    identifier = "ed46270b-7853-4730-a889-621221cf0574"

    host = "a" * 40 + "-8080.dstack-pha1-prod5.phala.network"
    vm = {
        "vm_uuid": identifier,
        "name": "donagent-tdx",
        "status": "running",
        "resource": {"instance_type": "tdx.small"},
        "os": {"name": machine.OS, "is_dev": False, "os_image_hash": "b" * 64},
        "enabled_ssh_access": False,
        "public_logs": False,
        "app_id": "a" * 40,
        "compose_hash": "c" * 64,
        "gateway": {"base_domain": "dstack-pha1-prod5.phala.network"},
        "endpoints": [{"app": "https://" + host}],
    }

    def saved():
        return json.loads(state.read_bytes())

    def lock():
        with machine.private_state():
            pass

    def call(*args):
        calls.append(args)
        if args[:2] == ("phala", "deploy"):
            require(saved() == {"provider": "phala"})
            require(
                args[args.index("--instance-type") + 1] == "tdx.small"
                and args[args.index("--disk-size") + 1] == "20G"
                and {"--no-listed", "--no-dev-os", "--no-public-logs"} <= set(args)
            )
            return json.dumps({"vm_uuid": identifier})
        if args[:3] == ("phala", "cvms", "get"):
            require(saved()["identifier"] == identifier and args[4] == identifier)
            return json.dumps(vm)
        if args[1:3] == ("storage", "cp"):
            require(
                "--if-generation-match=0" in args
                and saved()["pending"] == "object"
                and saved()["identifier"] in args[-1]
            )
        if args[1:4] == ("compute", "instances", "create"):
            require(
                saved()["pending"] == "instance"
                and saved()["resources"] == ["object", "image"]
                and "--no-service-account" in args
                and "--no-scopes" in args
                and "--instance-termination-action=DELETE" in args
            )
            return '[{"networkInterfaces":[{"accessConfigs":[{"natIP":"1.2.3.4"}]}]}]'
        return ""

    with (
        patch.object(machine, "STATE", state),
        patch.object(machine, "disk"),
        patch.object(machine, "call", call),
        patch.dict(os.environ, GCP_PROJECT="example", GCP_ZONE="us-central1-a"),
    ):
        with machine.private_state():
            refuses(lock)
        state.parent.chmod(0o750)
        refuses(lock)
        state.parent.chmod(0o700)
        lock()
        machine.deploy("phala")
        lease = state.read_bytes()
        refuses(machine.deploy, "phala")
        refuses(machine.deploy, "gcp")
        refuses(machine.remove, "gcp")
        with patch.object(machine, "call", side_effect=TimeoutError):
            refuses(machine.remove, "phala")
        require(
            len(calls) == 2 and state.read_bytes() == lease and saved()["host"] == host
        )
        machine.remove("phala")
        require(
            calls[-1] == ("phala", "cvms", "delete", "--cvm-id", identifier, "--force")
            and not state.exists()
        )
        for invalid in (
            {"vm_uuid": "wrong"},
            {"enabled_ssh_access": True},
            {"public_logs": True},
            {"os": vm["os"] | {"is_dev": True}},
            {"endpoints": [{"app": "https://" + host + ".example"}]},
            {"gateway": {"base_domain": "outside.example"}},
        ):
            with patch.dict(vm, invalid):
                refuses(machine.deploy, "phala")
            require(
                calls[-1]
                == ("phala", "cvms", "delete", "--cvm-id", identifier, "--force")
                and not state.exists()
            )
        machine.deploy("gcp")
        name = saved()["identifier"]
        require(
            calls[-2][2:5] == ("images", "delete", name + "-shared")
            and calls[-1][1:]
            == ("storage", "rm", f"gs://example-dstack/{name}-shared.tar.gz")
            and saved()["resources"] == ["instance"]
        )
        calls.clear()
        for overrides in ({"GCP_PROJECT": "another"}, {"GCP_ZONE": "us-east1-a"}):
            with patch.dict(os.environ, **overrides):
                refuses(machine.remove, "gcp")
        live = saved()
        for invalid in (
            {"identifier": "another-machine"},
            {"resources": ["disk"]},
            {"resources": ["instance", "instance"]},
            {"pending": "instance"},
        ):
            machine.save({**live, **invalid})
            refuses(machine.remove, "gcp")
        machine.save(live)
        require(not calls and state.exists())
        machine.remove("gcp")
        require(calls[-1][2:5] == ("instances", "delete", name) and not state.exists())

        # A missing response never proves that we own the resource. Still clean up every earlier one.
        for failed, expected in (
            (("phala", "deploy"), []),
            (("gcloud", "storage", "cp"), []),
            (("gcloud", "compute", "images", "create"), [("storage", "rm")]),
            (
                ("gcloud", "compute", "instances", "create"),
                [("images", "delete"), ("storage", "rm")],
            ),
        ):
            calls.clear()
            provider = "phala" if failed[0] == "phala" else "gcp"

            def timeout(*args, match=failed):
                if args[: len(match)] == match:
                    calls.clear()
                    raise TimeoutError()
                return call(*args)

            with patch.object(machine, "call", timeout):
                refuses(machine.deploy, provider)
            refuses(machine.remove, provider)
            require(
                [args[1:3] if args[1] == "storage" else args[2:4] for args in calls]
                == expected
            )
            require(saved()["provider"] == provider)
            state.unlink()

        # Once creation succeeds we own the instance, even if its address cannot be used.
        def private(*args):
            return call(*args).replace("1.2.3.4", "10.2.3.4")

        def cancel_after_creation(*args):
            if calls and calls[-1][1:4] == ("compute", "instances", "create"):
                calls.clear()
                machine.cancelled()
            return call(*args)

        for problem in (private, cancel_after_creation):
            calls.clear()
            with patch.object(machine, "call", problem):
                refuses(machine.deploy, "gcp")
            require(
                calls[-3][2:4] == ("instances", "delete")
                and calls[-2][2:4] == ("images", "delete")
                and calls[-1][1:3] == ("storage", "rm")
                and not state.exists()
            )

        # A failed removal must not prevent the next one or erase the evidence needed to retry.
        def interrupted(*args):
            if args[1:4] == ("compute", "images", "delete"):
                raise TimeoutError()
            return call(*args)

        with patch.object(machine, "call", interrupted):
            refuses(machine.deploy, "gcp")
        require(saved()["resources"] == ["image"])
        name = saved()["identifier"]
        calls.clear()
        machine.remove("gcp")
        require(
            len(calls) == 1
            and calls[0][2:5] == ("images", "delete", name + "-shared")
            and not state.exists()
        )

        # Never interpret an untrusted file or a mismatched local directory as a lease.
        other = state.parent / "other.json"
        other.write_bytes(lease)
        state.symlink_to(other)
        calls.clear()
        refuses(machine.remove, "phala")
        state.unlink()
        refuses(machine.deploy, "phala")
        require(not calls and other.read_bytes() == lease)


def environments():
    variables = {
        "PHALA_CLOUD_API_KEY": "test",
        "CLOUDSDK_AUTH_CREDENTIAL_FILE_OVERRIDE": "/auth.json",
        "DONAGENT_TEE_KEY": "private",
    }
    with (
        patch.dict(os.environ, variables, clear=True),
        patch.object(subprocess, "check_output", return_value="") as command,
    ):
        for tool, allowed in (
            ("phala", {"PHALA_CLOUD_API_KEY"}),
            ("gcloud", {"CLOUDSDK_AUTH_CREDENTIAL_FILE_OVERRIDE"}),
            ("tar", set()),
        ):
            machine.call(tool)
            env = command.call_args.kwargs["env"]
            require(set(env) & variables.keys() == allowed)


def launcher(home, image):
    # Restrict the search path to the fake Docker client and the utilities the script needs.
    for program in ("bash", "dirname", "id", "mkdir", "sed"):
        (home / program).symlink_to(shutil.which(program))
    docker = home / "docker"
    docker.write_text(
        """#!/bin/sh
printf '%s\\n' "$@"
echo "keys=${PHALA_CLOUD_API_KEY:+P}${DONAGENT_TEE_KEY:+T}${GOOGLE_APPLICATION_CREDENTIALS:+G}${CLOUDSDK_CONFIG:+C}"
"""
    )
    docker.chmod(0o700)
    auth = home / "auth.json"
    auth.touch()
    state = home / "state"
    env = {
        "PATH": str(home),
        "DONAGENT_TOOLS": image,
        "DONAGENT_IMAGE": image,
        "DONAGENT_TEE_KEY": "b" * 64,
        "DONAGENT_STATE": str(state),
        "PHALA_CLOUD_API_KEY": "private-credential",
        "GOOGLE_APPLICATION_CREDENTIALS": str(auth),
        "GCP_PROJECT": "example",
        "GCP_ZONE": "us-central1-a",
    }

    def run(action, provider, success=True, **changes):
        result = subprocess.run(
            [machine.HERE / "machine", action, "--provider", provider],
            env={**env, **changes},
            text=True,
            capture_output=True,
            check=False,
        )
        require(
            (result.returncode == 0) == success
            and env["DONAGENT_TEE_KEY"] not in result.stdout + result.stderr
            and "private-credential" not in result.stdout + result.stderr
        )
        return result.stdout.splitlines()

    run("deploy", "other", False)
    run("deploy", "gcp", False, DONAGENT_TOOLS="latest")
    run("deploy", "gcp", False, DONAGENT_IMAGE="latest")
    run("deploy", "phala", False, DONAGENT_TEE_KEY="short")
    run("deploy", "phala", False, DONAGENT_STATE=str(machine.HERE))
    run("remove", "gcp", False)
    args = run("deploy", "phala")
    require("keys=PT" in args and "GCP_PROJECT" not in args)
    args = run("deploy", "gcp")
    require("keys=T" in args and f"{auth}:/auth.json:ro" in args)
    config = home / "config"
    config.mkdir()
    args = run(
        "deploy", "gcp", GOOGLE_APPLICATION_CREDENTIALS="", CLOUDSDK_CONFIG=str(config)
    )
    require("keys=T" in args and f"{config}:/config" in args)
    run(
        "deploy",
        "gcp",
        False,
        GOOGLE_APPLICATION_CREDENTIALS="",
        CLOUDSDK_CONFIG=str(state),
    )
    (state / "lease.json").touch()
    run("deploy", "phala", False)
    args = run("remove", "phala")
    require("keys=P" in args and "DONAGENT_TEE_KEY" not in args)
    args = run("remove", "gcp")
    require(
        "keys=" in args
        and "PHALA_CLOUD_API_KEY" not in args
        and "KMS_SIGNER" not in args
    )


def rehearsal(home):
    # Only the fake client is on the search path. Signal just the script that started it.
    for program in (
        "bash",
        "basename",
        "dirname",
        "mktemp",
        "rm",
        "rmdir",
        "touch",
        "tr",
    ):
        (home / program).symlink_to(shutil.which(program))
    scratch = home / "tmp"
    scratch.mkdir()
    docker = home / "docker"
    docker.write_text(
        r"""#!/usr/bin/env bash
set -eu
case "$1" in
  compose)
    [[ $2 == -p && $3 == donagent-worker-* && $DONAGENT_IMAGE == "donagent-worker:$3" ]]
    operation=$6 ;;
  build) [[ $5 == "$DONAGENT_IMAGE" ]]; operation=build ;;
  image) [[ $2 == rm && $3 == "$DONAGENT_IMAGE" ]]; operation=delete ;;
  *) exit 2 ;;
esac
echo "$operation" >>"$TMPDIR/../calls"
case "$MODE:$operation" in
  fail:run | cleanup:down) exit 24 ;;
  stop:run | cancel:build) [[ $RUNNER_PID == "$PPID" ]] && kill -TERM "$RUNNER_PID" ;;
esac
"""
    )
    docker.chmod(0o700)
    calls = home / "calls"
    for mode, code in (
        ("normal", 0),
        ("fail", 24),
        ("cleanup", 1),
        ("stop", 143),
        ("cancel", 143),
    ):
        calls.write_text("")
        result = subprocess.run(
            [
                "bash",
                "-c",
                'export RUNNER_PID=$$; exec "$1"',
                "test",
                machine.HERE / "rehearse",
            ],
            env={"PATH": str(home), "TMPDIR": str(scratch), "MODE": mode},
            timeout=10,
            check=False,
        )
        expected = ["config", "build"]
        if mode != "cancel":
            expected += ["run", "down"]
        require(calls.read_text().splitlines() == [*expected, "delete"])
        require(result.returncode == code and not any(scratch.iterdir()))


def check(directory):
    image = "ghcr.io/example/worker@sha256:" + "a" * 64
    require("image: " + image in machine.render(image))
    with tempfile.TemporaryDirectory(dir=directory) as home:
        lifecycle(Path(home) / "lease.json")
        launcher(Path(home), image)
    with tempfile.TemporaryDirectory(dir=directory) as home:
        rehearsal(Path(home))
    environments()
