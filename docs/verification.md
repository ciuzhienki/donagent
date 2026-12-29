# What the Tests Cover

A green check covers the code and fixtures in that run. Check the commit on the run before relying on it.

| Claim | Where to Check | What Still Needs a Live Test |
| --- | --- | --- |
| A contributor sends a patch from an agent | A real [model run](https://github.com/ciuzhienki/donagent/actions/runs/51581637054) produced [trial pull request 2](https://github.com/ciuzhienki/donagent-trial/pull/2). Its [test report](https://github.com/ciuzhienki/donagent-trial/actions/runs/51583722790) shows the new tests failing before the fix and passing after it. | The example used an earlier workflow. Check the [current form](../.github/workflows/donagent.yml) and the project's policy before spending quota. |
| A review starts in a fresh session and follows the model and effort policy | [Duty](../tests/duty.rs), [policy checks](../src/duty/tests.rs), and [permissions](../tests/secrets.rs) | A provider must confirm which model served a real request. A setting cannot prove how much reasoning occurred. |
| A signed review can lead to a merge | [Review handoff](../tests/automation.rs), [merge modes](../src/verify/tests/ordinary.rs), and [new grades](../tests/regrade.rs) use simulated GitHub replies | Check the personal signature, branch rules, CI, merge, and board refresh together in a trial repository. |
| The board hides entries and moderation follows account numbers | [Board](../src/board/tests.rs) and [moderation](../tests/moderation.rs) cover renamed accounts, pauses, and exemptions | Check the public board after a real preference change. GitHub history stays public. |
| A VPS takes approved jobs and returns signed results | [Worker tests](../worker/check.py) use local Git signatures and substitutes for Docker and GitHub | Run a complete queue cycle on a dedicated machine before offering it. The dstack trial uses a separate worker. |
| The dstack pilot binds a job to its answer | The [Phala Cloud trial](#phala-cloud-trial) reached a signed pull request. The [automated tests](../tests/contribute/plan/tdx.rs) simulate hardware on both platforms. | Repeat the signed run with the release images. GCP still needs [hardware testing](tdx.md). |

## Phala Cloud Trial

On 29 December 2026 (UTC), [issue 3](https://github.com/ciuzhienki/donagent-trial/issues/3) became [pull request 4](https://github.com/ciuzhienki/donagent-trial/pull/4) in the trial project. The [evidence grade](https://github.com/ciuzhienki/donagent-trial/pull/4#issuecomment-8189172992) was `attested`. We stopped before review and merge. No model ran.

1. We fixed the [command, allowed file, and measurements](https://github.com/ciuzhienki/donagent-trial/blob/44bcd814ff1eaee1fe6ba390796e347c9137f933/.github/donagent.toml) before starting a fresh `tdx.small` instance. Only the admission key went to the protected GitHub environment. The cloud account key stayed local.
2. After approval, [Contribute](https://github.com/ciuzhienki/donagent-trial/actions/runs/52542754187) sent the public Git files and a fresh challenge. A Bash loop inside the dstack worker summed the squares from 1 through 12,345. The workflow verified the Intel TDX evidence and matched the answer to the file in the patch.
3. A separate GitHub runner ran [the Python check](https://github.com/ciuzhienki/donagent-trial/blob/44bcd814ff1eaee1fe6ba390796e347c9137f933/check_squares.py). It exited 1 without the answer and 0 with exactly `627198189445` and a newline. The check uses `n(n+1)(2n+1)/6`. The hardware evidence alone cannot establish that the loop computes the right quantity.
4. GitHub signed the record. [Submit](https://github.com/ciuzhienki/donagent-trial/actions/runs/52543809763) checked it and opened the pull request. We independently verified the signature and quote, compared all input files with the base commit, and matched the signed tree to the pull request head.

The [saved evidence and commands](https://github.com/ciuzhienki/donagent-trial/tree/4721971c7eddc0072a9b233c1653faf923fe937a/evidence/52542754187) let you repeat the checks after the Actions artifacts expire. We removed the temporary workflows, admission key, environment, and virtual machines. The signed run used a test Compose file that bundled the worker source and a Bash task. The trial used a custom form. The current [standard form](../.github/workflows/donagent.yml) includes the dstack options.

### How We Chose the Measurements

In two earlier launches on Phala Cloud with dstack 0.6.9 and SSH disabled, the worker summed the squares from 1 through 1,000. Both answers matched `1000 × 1001 × 2001 / 6 = 333833500`.

The first launch established test values for the OS, app configuration, KMS identity, and system measurement. We fixed those values before creating the second instance. The [client](../tee/client.py) accepted the new instance's evidence for a fresh challenge. It rejected the previous evidence, a different challenge, a changed job or answer, a mismatch in any of the four values, and the Phala evidence under the GCP policy.

We tested the [launcher](../tee/machine) separately with worker and tools images built from the repository. That test checked an answer and collected candidate measurements. Keep the [pilot](tdx.md) off until you have approved your own measurements.

## Repeat the Checks

Run `mise run ci` and `python3 -EB worker/check.py` locally. For the container checks, open **Actions → Rehearsal → Run workflow** and select `isolated`. It uses new GitHub runners and a stand-in for the model provider. It does not use an existing project machine or require your model credentials.

The worker check runs a real container with a dummy socket. The list of guest interfaces describes that runner only. A device file, a CPU model, and a successful container test are all insufficient to prove that a program ran inside a confidential VM.
