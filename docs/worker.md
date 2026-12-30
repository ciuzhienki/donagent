# Let a Machine Pick Up Jobs

A maintainer offers one job at a time on the default branch. You decide once which project, job, image, time limit and output file the machine may use. The machine polls GitHub and returns a signed answer to your public fork. Nobody needs SSH access to it except you.

This worker is a trial for a trusted machine with a single text output. It cannot run TDX jobs or prove that a report is true. The queue in this repository starts empty. The local tests use a stand-in for Docker and GitHub and real signatures on local Git branches. Test the image on a dedicated host before offering it.

On a dedicated GitHub Codespace we ran the [queue for issue 7](https://github.com/ciuzhienki/donagent-trial/issues/7) with a real Docker daemon and GitHub login. The job read `shorten.py` from a Git archive and returned [a signed answer](https://github.com/ciuzhienki/donagent-trial/commit/3e7ba75450967531e565ceacbc34e650bdf481ef) of 294 bytes. We verified the signature and checked the byte count against the file size. A second poll left the branch unchanged. We removed the queue entry, registration, and Codespace. This test ended at the signed branch. It used the owner's repository as the destination. A separate fork, a persistent SSH host, and unattended scheduling still need their own tests.

## Prepare the Machine

Use a separate Linux account with Python 3.11 or later, Git, OpenSSH, Bash, `jq`, GitHub CLI, and Docker. Access to the Docker daemon can give control of the host. Keep other work and credentials off this machine. Use an audited local checkout of Donagent that the job cannot update.

1. [Register the machine](compute.md#add-a-known-machine) and its public key. Only the maintainer changes the project policy. They must also name this machine under the chosen job.
2. Create your public fork with Actions off. Sign in to GitHub CLI as the registered owner. Grant only the access you need to read the project and push an answer branch to that fork. Check `gh auth status` under the account that will run the timer.
3. Prepare a dedicated signing key. For a key with a passphrase, load it in an SSH agent available to the timer and give the worker the absolute path of the public key. For a private key path, keep its public half alongside it. Never put a key or a token in the queue.
4. Review the [image recipe](../worker/Dockerfile) and [test command](../worker/arm). Build once from the project root on the ARM machine. This step downloads dependencies. Rebuild and approve a new image when dependencies change.

```bash
docker build --file worker/Dockerfile --tag donagent-arm .
docker image inspect donagent-arm --format '{{.Id}}'
```

Set `output` to one relative file path. Each component can contain ASCII letters, digits, underscores, and hyphens. The file may have one extension of letters and digits. The path cannot start with a hyphen.

The worker uses the full local image ID. It never pulls an image. A job receives a tar archive of the approved revision on standard input and its commit as the only argument to `/usr/local/bin/donagent-job`. The container has no network, host mounts, or credentials. It runs as user 65534 with two CPUs, 2 GiB of memory, and 1 GiB for temporary files. Only nonempty UTF-8 output up to 1 MiB on standard output can become an answer.

## Authorize Once

Keep the following file in a directory only you can write, such as `~/.donagent/arm.json`. Replace the example values. The optional `runs` field names a separate repository in your account that contains the [Donagent form](../.github/workflows/donagent.yml). Omit it to stop after returning the branch.

```json
{
  "project": "ciuzhienki/donagent",
  "fork": "YOUR-LOGIN/donagent",
  "machine": "my-vps",
  "job": "aarch64",
  "output": "docs/platforms/aarch64.txt",
  "image": "sha256:REPLACE_WITH_64_HEX_DIGITS",
  "minutes": 30,
  "key": "/home/worker/.donagent/key.pub",
  "runs": "donagent-runs"
}
```

Run `python3 -B /opt/donagent/worker/poll.py "$HOME/.donagent/arm.json"` with the actual checkout path. This can start a job. An empty queue gives no output. After checking the setup, add the following line with `crontab -e` in the same account. Make sure its environment can reach the programs, GitHub login, Docker daemon, and signing agent. Keep its logs private.

```text
*/10 * * * * /usr/bin/python3 -B /opt/donagent/worker/poll.py "$HOME/.donagent/arm.json"
```

## Offer One Job

The maintainer reviews the revision, leaves the job label on an open issue and adds an entry to [the queue](../.github/donagent-queue.json) on the default branch. Use a fresh ID each time, a full commit already in the history of that branch, and a short deadline in Unix seconds. The example is expired. Use `date -u -d '+1 hour' +%s` on Linux for an hour from now.

```json
{
  "my-vps": {
    "id": "arm-19-1",
    "issue": 19,
    "job": "aarch64",
    "base": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
    "expires": 1700000000
  }
}
```

The worker checks permission again before publishing. It creates `answer/my-vps/arm-19-1` in the owner's fork with just the signed answer. It never replaces an existing branch. With `runs` set, it requests a run to check the answer. Publication still needs the usual [approval and fork permissions](by-hand.md#let-a-run-push-to-your-fork). If the request fails after the push, use the existing branch in the form. Check that the report names the revision you wanted. The ARM check compares the source digest before accepting the report. It covers the paths, file modes, and content IDs in the Git index except for the queue and the report itself. Two commits with the same inputs can match. The signature identifies the key. Only the owner can vouch for the execution. Rebuild the worker image and run the job again if the report lacks the source digest.

## Pause or Stop

A lock and return records live next to the configuration in `arm.json.state`. Three interrupted computations in a rolling week pause this configuration for ordinary users until the oldest failure expires. A successful computation clears the count. The machine keeps these records locally. They cannot establish a person's reliability across devices.

To stop now, remove the timer and stop any active worker and container. Cancel pending Actions runs. The maintainer removes the queue entry. To withdraw trust, remove the machine from the job and registry. Remove fork access and retire the signing key when no longer needed. An answer already pushed remains public.
