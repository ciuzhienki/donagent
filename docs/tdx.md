# Verify a Compute Job with dstack

This pilot is off by default. The [current form](../.github/workflows/donagent.yml) can send one job to a prepared worker. It never rents or removes a machine. Before you rent a machine, check that your release offers `phala` or `gcp` under `provider` and that the project has approved a job for that platform. A maintainer must approve the worker and a contributor must choose the platform for each run. There is no fallback to GitHub or a branch.

Both platforms use [dstack](https://dstack.org/). The [worker](../tee/worker.py) asks the dstack guest agent for evidence through its socket. The [client](../tee/client.py) checks it with the dstack verifier. Donagent has no separate driver for Intel TDX. TDX identifies the hardware protection both approved configurations require.

Use public data only. Both repositories must be public. The client sends the job before it verifies the worker, and the Google Cloud path uses HTTP. Evidence can establish which approved worker produced an answer. It cannot keep that exchange private or tell you whether the answer is correct.

The [Phala trial](verification.md#phala-cloud-trial) reached a signed pull request with a test worker. Before release, repeat the signed job with the release images on both platforms. Check that each accepts only its own evidence, rejects an old challenge, and leaves no resources after success, failure, or cancellation. This repository supplies no production measurements.

## What the Project Approves

Use a separate job for a single text file. Set `workflows` in the project policy to the reviewed commits of Contribute. Replace each placeholder below with 64 lowercase hex digits. Keep only the platform sections that you approve.

```toml
[jobs.search]
label = "compute"
paths = ["best.txt"]
check = "python3 check.py"

[jobs.search.tee]
command = "python3 solve.py"

[jobs.search.tee.phala]
os = "<production OS digest>"
compose = "<app Compose digest>"
measurement = "<system measurement>"
kms = "<hash of the KMS identity>"

[jobs.search.tee.gcp]
os = "<production OS digest>"
compose = "<app Compose digest>"
measurement = "<system measurement>"
kms = "<hash of the KMS identity>"
```

Omit `run`, `elsewhere` and `machines`. The solver prints the answer on standard output and exits 0. Write a cheap independent check that exits 1 on the base and 0 with the answer. GitHub runs both checks in the project environment. Treat the answer as data.

The worker has Bash and Python 3 on Linux x86-64. It reads the exact Git blobs at the base, without checkout filters, links, submodules, history, network, project setup, or credentials. The request, including Base64, must fit in 16 MiB and 20,000 files. The working tree is read-only. Use `/tmp` for scratch space. The task has 60 seconds, 1 MiB per file, a restricted set of system calls and no background jobs. The container has 1 GiB and 96 processes. Return nonempty UTF-8 text without NUL. Project limits still apply.

## Prepare the Images

Build [the worker](../tee/Dockerfile) and [the separate deployment tools](../tee/tools/Dockerfile) from a reviewed commit. Publish them by digest after review. Use the full registry names with `@sha256:…` for `DONAGENT_IMAGE` and `DONAGENT_TOOLS`. Only the tools need access to the cloud account.

```sh
docker build --platform linux/amd64 -t worker -f tee/Dockerfile tee
docker build --platform linux/amd64 -t tools -f tee/tools/Dockerfile tee
```

Both images default to an unprivileged user. Start the worker with the [Compose template](../tee/compose.yaml). It starts the supervisor as root with four capabilities to set up the jail, change users, and stop tasks. The supervisor checks the request authentication code and contacts dstack. The HTTP listener runs as user 65532 without the key. The task runs as user 65534 inside the jail.

Review the production OS, the Compose template with the literal worker digest, the full dstack app configuration, the KMS and the absence of debug access or extra services. Establish reference values from independent builds and controlled launches. Repeat this after changes to the image or template. Never copy them from a contributor's result.

Use the [dstack verifier](https://github.com/Dstack-TEE/dstack/blob/v0.6.9/dstack/verifier/README.md) fields `details.app_info.os_image_hash`, `compose_hash` and `mr_system`. The Compose digest covers dstack's entire app document. For `kms`, hash the bytes decoded from the hex string `details.key_provider.id` with SHA-256. Phala also reports `kms_info.k256_pubkey` in the CVM details. That field differs from the KMS identity in the verified evidence. The system measurement covers the boot registers and key provider. The aggregate also includes runtime events such as the instance ID, so it travels with each record. An unknown dev flag on self-contained evidence requires the same approved production OS digest.

## Lend a Machine

Use a fresh random secret of 64 lowercase hex digits for `DONAGENT_TEE_KEY`. Keep it in the protected `donagent` environment of your runs repository and supply the same value to the deployment. It admits a request. It cannot certify the machine. Set a budget and plan to check for leftover resources.

Before you start a paid worker, [restrict the environment](by-hand.md#set-up-the-repository) to the default branch and add a required reviewer. The [plan](../scripts/contribute/settings) checks this even for public jobs that use no model. Set the secret before starting the run. The current form already includes this mapping. Check it if you use a custom workflow. Keep the key out of repository secrets.

```yaml
secrets:
  DONAGENT_TEE_KEY: ${{ secrets.DONAGENT_TEE_KEY }}
```

- **Phala Cloud** needs `PHALA_CLOUD_API_KEY` with permission to create and delete CVMs. Use a dedicated workspace. The [Phala CLI](https://docs.phala.com/phala-cloud/phala-cloud-cli/deploy) requests the production dstack 0.6.9 image and a small TDX instance. Copy the [gateway](https://docs.phala.com/phala-cloud/networking/specifications) host for port 8080, for example `<app-id>-8080.dstack-pha1-prod5.phala.network`. Keep any digits after `pha`. Omit the scheme and path. Check that the gateway allows that port.
- **GCP** needs `GCP_PROJECT`, `GCP_ZONE`, TDX quota for `c3-standard-4`, and a default network with ingress to TCP 8080 for the `donagent-tdx` tag. Use the external IPv4 address. Only public inputs may travel over this HTTP connection. An observer can interrupt or replay delivery. An old result cannot satisfy a fresh challenge.
- **GCP administrators** must prepare the [dstack GCP](https://github.com/Dstack-TEE/dstack/blob/v0.6.9/docs/attestation-gcp.md) boot image `dstack-0-6-9`, the blank GPT template `dstack-data-disk`, and `gs://<project>-dstack/dstack-0.6.9/` with `digest.txt`, `sha256sum.txt` and `measurement.gcp.cbor` from the same build. Set `GCP_OS_SHA256` to the vetted OS digest, `KMS_URL` to the approved HTTPS service and `KMS_SIGNER` to its compressed signing key in hex with the `0x` prefix. The deployment identity needs access to those objects, temporary uploads, images, and instances. The worker gets no Google service account.

First run `bash join --dry-run owner/project#12` with the actual issue. Choose `7` for Phala or `8` for experimental GCP and give the job name. Repeat without `--dry-run` to request a plan. You can also open **Actions → Donagent**, choose `compute`, select the provider, put the job name in `model` and leave `answer` empty. Wait for the plan to pass and check its base and command. Leave the approval pending while the machine starts.

Choose one way to deploy.

1. **GitHub Actions** requires no local install. Copy [the optional workflow](../tee/lease.yml) to `.github/workflows/lease.yml` and [the launcher](../tee/machine) to `tee/machine` with execute permission in your runs repository. Restrict the separate `machines` environment to the default branch and require approval. Store the two image references and platform settings as variables there. Store the admission key as a secret. Only Phala needs the Phala API key. Only the GCP job can request an identity token. For GCP configure [OIDC](https://docs.github.com/en/actions/how-tos/secure-your-work/security-harden-deployments/oidc-in-google-cloud-platform) for this repository, workflow and environment with `GCP_IDENTITY_PROVIDER` and `GCP_DEPLOY_ACCOUNT`. Start **Lease one TDX worker** by hand. It defaults to `off`. Pick the provider explicitly. After deployment you have 15 minutes before the workflow requests removal.
2. **Local Docker** uses the same launcher. Export the settings above, including `DONAGENT_STATE` pointing to a new empty directory you own outside the checkout, with mode `700`. Use one directory per lease. For GCP set `GOOGLE_APPLICATION_CREDENTIALS` to a short-lived credential file, or `CLOUDSDK_CONFIG` to a separate directory outside the checkout and the lease directory with an authenticated configuration. Run `tee/machine deploy --provider phala` or use `gcp`. Keep the state directory for removal.

Set `DONAGENT_TEE_HOST` in the `donagent` environment to the host alone. Start Contribute with `compute`, the job name, and the matching provider. Leave the answer branch empty.

Open the run in the repository that started it. Check the plan, then choose **Review deployments** and approve `donagent`. This releases the admission key to that job. The [worker](../tee/worker.py) waits up to 15 minutes for one authenticated request. Allow time for the runner to start. A failed command also consumes the request. A retry needs a new worker and a fresh admission key.

**Clean up even after failure.** A stopped worker can still cost money. For a local deployment keep `DONAGENT_STATE` and run `tee/machine remove --provider phala` or use `gcp` with the original project and zone. If removal fails, keep the state and retry. The launcher tracks confirmed resources in `lease.json`. An interrupted creation can leave a resource whose ownership the launcher cannot confirm. Check it at the provider before removing anything.

After either flow, check the provider inventory. On GCP look for the instance, disks, shared image and temporary object under the printed lease name. GCP requests deletion of the instance after 30 minutes. On Phala check the CVM by UUID or by creation time in the dedicated workspace if no ID came back. Phala has no independent expiry in this launcher.

## Review the Evidence

GitHub generates a random 32-byte challenge. The worker requests an [attestation](https://github.com/Dstack-TEE/dstack/blob/v0.6.9/sdk/curl/api.md) binding the complete request, exit 0, and exact output. The task cannot call the attestation socket. GitHub runs the verifier pinned in [the client](../tee/client.py), requires an up-to-date TCB without advisories, and checks the platform, event log, OS, KMS, measurements, challenge, and output within 240 seconds. The Phala profile requires dstack TDX with ACPI verification. The GCP profile requires the combined TDX and TPM evidence. GitHub compares the packed Git blob before signing the record.

The record contains a device identifier derived from the platform report, an instance ID, measurements, and digests. These identify the attested environment. They establish neither cloud account ownership nor exclusive use, geography, physical serial number, or time spent. The Phala profile identifies the dstack TDX variant. It cannot prove who billed the instance. Trust includes the hardware, dstack, worker isolation, approved workflow, and GitHub runners.

Keep `tdx.json` from the run artifact before it expires. Given the predicate of an independently verified GitHub attestation in `record.json`, run `python3 -EB tee/audit.py tdx.json record.json` with Docker. This repeats hardware verification with current certificate and status data. Intake checks the signed summary against current policy when grading again. It does not archive certificate chains or repeat hardware verification.
