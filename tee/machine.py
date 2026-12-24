"""Separate deployment container. Never run this with project files or mount its credentials on a worker."""

import argparse
import fcntl
import ipaddress
import os
import re
import secrets
import signal
import subprocess
import sys
import tempfile
import time
import uuid
from contextlib import contextmanager
from pathlib import Path

from protocol import admission_key, decode, digest, encode, phala_host, require

HERE = Path(__file__).resolve().parent
STATE = Path("/state/lease.json")
OS = "dstack-0.6.9"
PROJECT = r"[a-z][a-z0-9-]{4,28}[a-z0-9]"
ZONE = r"[a-z]+-[a-z]+[0-9]+-[a-z]"


class LeaseError(RuntimeError):
    """Instructions that are safe to show on a public runner."""


def cancelled(*_):
    raise LeaseError("Lease operation interrupted. Check the provider inventory.")


def setting(name, pattern):
    value = os.environ.get(name, "")
    if not re.fullmatch(pattern, value):
        raise LeaseError(f"Check {name} in your deployment settings.")
    return value


def call(*args):
    # Pass each client only its own credentials. Keep provider diagnostics out of public logs.
    allowed = ["HOME", "PATH", "LANG"]
    if args[0] == "phala":
        allowed.append("PHALA_CLOUD_API_KEY")
    if args[0] == "gcloud":
        allowed.extend(["CLOUDSDK_AUTH_CREDENTIAL_FILE_OVERRIDE", "CLOUDSDK_CONFIG"])
    return subprocess.check_output(
        args,
        env={name: os.environ[name] for name in allowed if name in os.environ},
        text=True,
        stdin=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
    ).strip()


def save(lease):
    # If interrupted, leave the last complete record in place.
    with tempfile.NamedTemporaryFile(dir=STATE.parent, delete=False) as temp:
        temp.write(encode(lease))
        temp.flush()
        os.fsync(temp.fileno())
    os.replace(temp.name, STATE)


@contextmanager
def private_state():
    # Hold the directory across atomic file replacements. A new process can retry after a crash.
    directory = os.open(STATE.parent, os.O_RDONLY | os.O_DIRECTORY)
    try:
        if os.fstat(directory).st_mode & 0o077:
            raise LeaseError("Use mode 700 on the private lease directory.")
        fcntl.flock(directory, fcntl.LOCK_EX | fcntl.LOCK_NB)
        yield
    finally:
        os.close(directory)


def render(image):
    require(re.fullmatch(r"[a-z0-9][a-z0-9._/-]+@sha256:[0-9a-f]{64}", image))
    return (
        (HERE / "compose.yaml")
        .read_text()
        .replace("${DONAGENT_IMAGE:?pin the worker by digest}", image)
    )


def phala(lease):
    # Keep the measured app name constant across deployments. Remove by UUID only.
    result = decode(
        call(
            "phala",
            "deploy",
            "--name",
            "donagent-tdx",
            "--compose",
            "docker-compose.yaml",
            "--env",
            ".env",
            "--image",
            OS,
            "--platform",
            "dstack-tdx",
            "--instance-type",
            "tdx.small",
            "--disk-size",
            "20G",
            "--no-listed",
            "--no-pre-launch-script",
            "--no-public-logs",
            "--no-dev-os",
            "--ephemeral-data-disk",
            "--json",
        )
    )
    identifier = str(uuid.UUID(result["vm_uuid"]))
    lease["identifier"] = identifier
    save(lease)
    print("Waiting for Phala CVM", identifier, flush=True)
    deadline = time.monotonic() + 360
    while time.monotonic() < deadline:
        vm = decode(
            call(
                "phala",
                "cvms",
                "get",
                "--cvm-id",
                identifier,
                "--json",
                "--timeout",
                "30",
            )
        )
        require(vm["vm_uuid"] == identifier and vm["name"] == "donagent-tdx")
        if vm["status"] == "running":
            host = gateway(vm)
            lease.update(
                host=host, os=vm["os"]["os_image_hash"], compose=vm["compose_hash"]
            )
            save(lease)
            print("Set DONAGENT_TEE_HOST to", host, flush=True)
            return
        require(vm["status"] in ("processing", "starting", "pending", "creating"))
        time.sleep(10)
    raise LeaseError("Timed out waiting for the Phala worker.")


def gateway(vm):
    require(
        vm["resource"]["instance_type"] == "tdx.small"
        and vm["os"]["name"] == OS
        and vm["os"]["is_dev"] is False
        and vm["enabled_ssh_access"] is False
        and vm["public_logs"] is False
        and re.fullmatch("[0-9a-f]{40}", vm["app_id"])
        and re.fullmatch("[0-9a-f]{64}", vm["os"]["os_image_hash"])
        and re.fullmatch("[0-9a-f]{64}", vm["compose_hash"])
    )
    host = phala_host(vm["app_id"] + "-8080." + vm["gateway"]["base_domain"])
    require(
        any(endpoint.get("app") == "https://" + host for endpoint in vm["endpoints"])
    )
    return host


def disk(project, zone, name):
    # The pinned dstack-cloud library builds the encrypted shared disk locally.
    import dstack_cloud as cloud

    signer = setting("KMS_SIGNER", r"0x0[23][0-9a-f]{64}")
    url = setting("KMS_URL", r"https://[a-zA-Z0-9.-]+(:[0-9]+)?")
    image = Path(OS)
    image.mkdir()
    for filename in ["digest.txt", "sha256sum.txt", "measurement.gcp.cbor"]:
        call(
            "gcloud",
            "storage",
            "cp",
            f"gs://{project}-dstack/{OS}/{filename}",
            str(image),
        )
    manifest = (image / "sha256sum.txt").read_bytes()
    require(
        digest(manifest)
        == (image / "digest.txt").read_text().strip()
        == setting("GCP_OS_SHA256", r"[a-f0-9]{64}")
    )
    measurement = digest((image / "measurement.gcp.cbor").read_bytes())
    require(
        re.search(
            rf"^{measurement} +[*]?measurement[.]gcp[.]cbor$",
            manifest.decode(),
            re.MULTILINE,
        )
    )

    class Config(cloud.CloudDeploymentManager):
        def _load_global_config(self):
            return {"image_search_paths": ["."], "services": {"kms_urls": [url]}}

        def _load_whitelist(self):
            return [signer]

        def _confirm_untrusted_signer(self, signer):
            return False

    app = cloud.App.get_template()
    app.update(
        name="donagent-tdx",
        os_image=OS,
        public_logs=False,
        gateway_enabled=False,
        key_provider="kms",
        storage_fs="zfs",
        no_instance_id=False,
    )
    app["gcp_config"].update(project=project, zone=zone, instance_name=name)
    Path("app.json").write_bytes(encode(app))
    manager = Config()
    manager._build_shared_raw_disk(manager.load_app_config(required=True), Path.cwd())
    call("tar", "-czf", "shared.tar.gz", "disk.raw")


def gcp(lease):
    project, zone, name = lease["project"], lease["zone"], lease["identifier"]
    disk(project, zone, name)
    shared = name + "-shared"
    obj = f"gs://{project}-dstack/{shared}.tar.gz"
    scope = "--project=" + project
    print("GCP lease", name, "in", project, zone, flush=True)

    def create(resource, *args):
        # A timeout can leave a resource behind, but a name collision does not give us ownership.
        lease["pending"] = resource
        save(lease)
        result = call("gcloud", *args)
        lease["resources"].append(lease.pop("pending"))
        save(lease)
        return result

    create("object", "storage", "cp", "--if-generation-match=0", "shared.tar.gz", obj)
    create(
        "image",
        "compute",
        "images",
        "create",
        shared,
        scope,
        "--source-uri=" + obj,
        "--guest-os-features=GVNIC",
    )
    result = create(
        "instance",
        "compute",
        "instances",
        "create",
        name,
        scope,
        "--zone=" + zone,
        "--machine-type=c3-standard-4",
        "--confidential-compute-type=TDX",
        "--image=" + OS.replace(".", "-"),
        "--boot-disk-size=10GB",
        "--create-disk=auto-delete=yes,size=20GB,type=pd-balanced,image=dstack-data-disk",
        f"--create-disk=auto-delete=yes,size=1GB,type=pd-balanced,image={shared}",
        "--no-service-account",
        "--no-scopes",
        "--maintenance-policy=TERMINATE",
        "--no-restart-on-failure",
        "--max-run-duration=30m",
        "--instance-termination-action=DELETE",
        "--tags=donagent-tdx",
        "--format=json",
    )
    address = decode(result)[0]["networkInterfaces"][0]["accessConfigs"][0]["natIP"]
    host = ipaddress.IPv4Address(address)
    require(host.is_global and not host.is_multicast and not host.is_reserved)
    release(lease, keep_instance=True)
    print("Set DONAGENT_TEE_HOST to", host, flush=True)


def release(lease, keep_instance=False):
    name = lease["identifier"]
    project = setting("GCP_PROJECT", PROJECT)
    zone = setting("GCP_ZONE", ZONE)
    require(re.fullmatch(r"donagent-[0-9a-f]{24}", name))
    if lease["project"] != project or lease["zone"] != zone:
        raise LeaseError("Use the project and zone that created this lease.")
    scope = "--project=" + project
    shared = name + "-shared"
    deletes = {
        "instance": (
            "compute",
            "instances",
            "delete",
            name,
            scope,
            "--zone=" + zone,
            "--quiet",
        ),
        "image": ("compute", "images", "delete", shared, scope, "--quiet"),
        "object": ("storage", "rm", f"gs://{project}-dstack/{shared}.tar.gz"),
    }
    if "resources" not in lease:
        raise LeaseError(
            "Check the GCP inventory. The lease has no list of confirmed resources."
        )
    resources = lease["resources"]
    require(isinstance(resources, list))
    order = list(reversed(deletes))
    if "pending" in lease:
        require(lease["pending"] in order)
        order = order[: order.index(lease["pending"])]
    require(resources == [item for item in order if item in resources])
    failed = []
    for resource, command in deletes.items():
        if resource not in resources or (keep_instance and resource == "instance"):
            continue
        try:
            call("gcloud", *command)
        except (OSError, subprocess.SubprocessError):
            failed.append(resource)
            continue
        resources.remove(resource)
        save(lease)
    if failed:
        if keep_instance:
            raise LeaseError(
                "Deployment stopped during the removal of temporary resources."
            )
        raise LeaseError(
            f"Retry removal of {name} in {project} for {', '.join(failed)}."
        )
    if "pending" in lease:
        raise LeaseError(
            f"Check the {lease['pending']} for {name} in {project} {zone}. Creation was never confirmed."
        )


def remove(provider):
    if STATE.is_symlink() or not STATE.is_file() or not STATE.stat().st_size:
        raise LeaseError(
            "Check the private state directory and cloud inventory before removal."
        )
    lease = decode(STATE.read_bytes())
    if lease["provider"] != provider:
        raise LeaseError("Use the provider that created this lease.")
    if provider == "phala":
        if "identifier" not in lease:
            raise LeaseError(
                "Check the Phala workspace for a new CVM. No UUID was returned."
            )
        identifier = lease["identifier"]
        require(str(uuid.UUID(identifier)) == identifier)
        try:
            call("phala", "cvms", "delete", "--cvm-id", identifier, "--force")
        except (OSError, subprocess.SubprocessError) as error:
            raise LeaseError(f"Retry removal of Phala CVM {identifier}.") from error
    else:
        release(lease)
    STATE.unlink()


def deploy(provider):
    if any(STATE.parent.iterdir()):
        raise LeaseError(
            "Use a new empty directory for each lease. Keep the old one for removal."
        )
    lease = {"provider": provider}
    if provider == "gcp":
        lease.update(
            project=setting("GCP_PROJECT", PROJECT),
            zone=setting("GCP_ZONE", ZONE),
            identifier="donagent-" + secrets.token_hex(12),
            resources=[],
        )
    STATE.touch(mode=0o600, exist_ok=False)
    save(lease)
    try:
        (phala if provider == "phala" else gcp)(lease)
    except BaseException:
        remove(provider)
        raise


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("action", choices=["deploy", "remove"])
    parser.add_argument("--provider", required=True, choices=["phala", "gcp"])
    args = parser.parse_args()
    os.umask(0o077)
    with private_state(), tempfile.TemporaryDirectory() as work:
        os.chdir(work)
        if args.action == "remove":
            return remove(args.provider)
        compose = render(os.environ["DONAGENT_IMAGE"])
        key = os.environ.pop("DONAGENT_TEE_KEY")
        admission_key(key)
        Path("docker-compose.yaml").write_text(compose)
        Path(".env").write_text("DONAGENT_TEE_KEY=" + key + "\n")
        deploy(args.provider)


if __name__ == "__main__":
    # The deployment program is PID 1 in the container. Give a cancelled lease a chance to clean up.
    signal.signal(signal.SIGTERM, cancelled)
    signal.signal(signal.SIGINT, cancelled)
    try:
        main()
    except LeaseError as error:
        sys.exit(str(error))
    except BlockingIOError:
        sys.exit("The lease is already in use. Wait for that operation to end.")
    except Exception:  # noqa: BLE001 - keep provider messages and settings out of public logs
        sys.exit(
            "The operation failed. Keep the lease directory and check the provider inventory."
        )
