# What the Tests Cover

A green check covers the code and fixtures in that run. Check the commit on the run before relying on it.

| Claim | Where to Check | What Still Needs a Live Test |
| --- | --- | --- |
| A contributor sends a patch from an agent | A real [model run](https://github.com/ciuzhienki/donagent/actions/runs/51581637054) produced [trial pull request 2](https://github.com/ciuzhienki/donagent-trial/pull/2). Its [test report](https://github.com/ciuzhienki/donagent-trial/actions/runs/51583722790) shows the new tests failing before the fix and passing after it. | The example used an earlier workflow. Check the [current form](../.github/workflows/donagent.yml) and the project's policy before spending quota. |
| A review starts in a fresh session and follows the model and effort policy | [Duty](../tests/duty.rs), [policy checks](../src/duty/tests.rs), and [permissions](../tests/secrets.rs) | A provider must confirm which model served a real request. A setting cannot prove how much reasoning occurred. |
| A signed review can lead to a merge | [Submit](https://github.com/ciuzhienki/donagent-trial/actions/runs/52665178957) opened [PR 12](https://github.com/ciuzhienki/donagent-trial/pull/12). A [signed review](https://github.com/ciuzhienki/donagent/actions/runs/52665461762) and [CI](https://github.com/ciuzhienki/donagent-trial/actions/runs/52665348584) passed before [Merge](https://github.com/ciuzhienki/donagent-trial/actions/runs/52665814917) squashed it. | The account owner authorized model use, approval of CI for the bot PR, and sharing the review. The [other modes](../src/verify/tests/ordinary.rs) have automated tests. |
| The board hides entries and moderation follows account numbers | [Board](../src/board/tests.rs) and [moderation](../tests/moderation.rs) cover renamed accounts, pauses, and exemptions | Check the public board after a real preference change. GitHub history stays public. |
| A registered machine picks up work and signs the result | A [dedicated Codespace](worker.md) ran [job 7](https://github.com/ciuzhienki/donagent-trial/issues/7) in Docker and returned a [signed branch](https://github.com/ciuzhienki/donagent-trial/commit/3e7ba75450967531e565ceacbc34e650bdf481ef). | This checked the queue and return path in one repository. An SSH host, separate fork, and timer were outside the test. |
| The dstack pilot binds a job to its answer | The [Phala Cloud trial](#phala-cloud-trial) reached a signed pull request. The [automated tests](../tests/contribute/plan/tdx.rs) simulate hardware on both platforms. | Recheck each release digest before use. GCP still needs [hardware testing](tdx.md). |

## Phala Cloud Trial

On 29 December 2026 (UTC), [issue 3](https://github.com/ciuzhienki/donagent-trial/issues/3) became [pull request 4](https://github.com/ciuzhienki/donagent-trial/pull/4) in the trial project. The [evidence grade](https://github.com/ciuzhienki/donagent-trial/pull/4#issuecomment-8189172992) was `attested`. We stopped before review and merge. No model ran.

1. We fixed the [command, allowed file, and measurements](https://github.com/ciuzhienki/donagent-trial/blob/44bcd814ff1eaee1fe6ba390796e347c9137f933/.github/donagent.toml) before starting a fresh `tdx.small` instance. Only the admission key went to the protected GitHub environment. The cloud account key stayed local.
2. After approval, [Contribute](https://github.com/ciuzhienki/donagent-trial/actions/runs/52542754187) sent the public Git files and a fresh challenge. A Bash loop inside the dstack worker summed the squares from 1 through 12,345. The workflow verified the Intel TDX evidence and matched the answer to the file in the patch.
3. A separate GitHub runner ran [the Python check](https://github.com/ciuzhienki/donagent-trial/blob/44bcd814ff1eaee1fe6ba390796e347c9137f933/check_squares.py). It exited 1 without the answer and 0 with exactly `627198189445` and a newline. The check uses `n(n+1)(2n+1)/6`. The hardware evidence alone cannot establish that the loop computes the right quantity.
4. GitHub signed the record. [Submit](https://github.com/ciuzhienki/donagent-trial/actions/runs/52543809763) checked it and opened the pull request. We independently verified the signature and quote, compared all input files with the base commit, and matched the signed tree to the pull request head.

The [saved evidence and commands](https://github.com/ciuzhienki/donagent-trial/tree/4721971c7eddc0072a9b233c1653faf923fe937a/evidence/52542754187) let you repeat the checks after the Actions artifacts expire. We removed the temporary workflows, admission key, environment, and virtual machines. The signed run used a test Compose file that bundled the worker source and a Bash task. The trial used a custom form. The current [standard form](../.github/workflows/donagent.yml) includes the dstack options.

### Standard Form and Packaged Worker

In [issue 5](https://github.com/ciuzhienki/donagent-trial/issues/5) we asked for the sum of the first 4,000 positive odd numbers. The [image build](https://github.com/ciuzhienki/donagent-trial/actions/runs/52550990650) used the worker and tools Dockerfiles in this repository. We used the Phala CLI locally and kept its cloud credentials out of GitHub. A first deployment checked the worker. We [pinned the measurements](https://github.com/ciuzhienki/donagent-trial/blob/f40d707fad722a94d648c2bb74f39e44b24bad44/.github/donagent.toml) before sending the real job to a second instance.

The [standard form](https://github.com/ciuzhienki/donagent-trial/blob/f40d707fad722a94d648c2bb74f39e44b24bad44/.github/workflows/donagent.yml) ran [Contribute](https://github.com/ciuzhienki/donagent-trial/actions/runs/52552949630) with `compute`, `phala` and `oddsum`. The worker added each term. A separate runner checked that the file contained exactly `16000000` followed by a newline, using the identity 1 + 3 + ... + (2n - 1) = n². We downloaded the record, verified its GitHub signature, compared the inputs with Git, and repeated the dstack verification. The [first pull request](https://github.com/ciuzhienki/donagent-trial/pull/6) passed its tests. Its [personal review](https://github.com/ciuzhienki/donagent/actions/runs/52554665240) stopped before calling the model because GitHub denied access to the project's collaborator permissions. We closed that pull request and fixed the check.

We pinned the [updated workflow](https://github.com/ciuzhienki/donagent-trial/blob/9ac69592d4091e5c0f3528ffc6c82c78158273c5/.github/donagent.toml) and repeated the [signed job](https://github.com/ciuzhienki/donagent-trial/actions/runs/52555896904) on a third instance. The answer matched. With the new request, the verifier rejected the previous proof, challenge, and base commit in separate checks. It also rejected an incorrect answer and changes to each of the four measurements. We removed all three instances and the temporary credentials. The image registry was temporary. Rebuilding an image requires checking the digest and measurements again.

[Submit](https://github.com/ciuzhienki/donagent-trial/actions/runs/52629267059) opened [PR 8](https://github.com/ciuzhienki/donagent-trial/pull/8). Its [CI](https://github.com/ciuzhienki/donagent-trial/actions/runs/52629463103) passed. [OpenRouter](https://github.com/ciuzhienki/donagent/actions/runs/52661081702) refused the review request. A read-only check of the real contribution and failed review returned no merge authorization. We closed PR 8 without merging. Both [evidence packages](https://github.com/ciuzhienki/donagent-trial/tree/5c8860c16aafb317aebd847a993b583d14b9367e/evidence) remain public.

### How We Chose the Measurements

In two earlier launches on Phala Cloud with dstack 0.6.9 and SSH disabled, the worker summed the squares from 1 through 1,000. Both answers matched `1000 × 1001 × 2001 / 6 = 333833500`.

For the original Bash trial, the first launch established test values for the OS, app configuration, KMS identity, and system measurement. We fixed those values before creating the second instance. The [client](../tee/client.py) accepted the new instance's evidence for a fresh challenge. It rejected the previous evidence, a different challenge, a changed job or answer, a mismatch in any of the four values, and the Phala evidence under the GCP policy.

We tested the [launcher](../tee/machine) separately with worker and tools images built from the repository. That test checked an answer and collected candidate measurements. Keep the [pilot](tdx.md) off until you have approved your own measurements.

## From Archived Answers to a Merge

For [issue 9](https://github.com/ciuzhienki/donagent-trial/issues/9), a [GitHub runner](https://github.com/ciuzhienki/donagent/actions/runs/52664743593) checked each saved answer against the digest in its record and compared the two answers. The project independently checked the expected number. The [job](https://github.com/ciuzhienki/donagent-trial/blob/2d7719b9625de57ffbc66ecf2405f55b6efc4ba9/compare.py) compared public results. Hardware verification took place in the earlier trials.

Two earlier reviews stopped before signing. The [first](https://github.com/ciuzhienki/donagent/actions/runs/52662945731) reached the subscription reserve. The [second](https://github.com/ciuzhienki/donagent/actions/runs/52664354622) had a 40,000 token budget. After three requests, 21,966 tokens remained and the next request needed at least 22,613. We closed those pull requests, set a new budget for the trial, and ran the comparison again on the new base.

Submit requested a fresh review on [PR 12](https://github.com/ciuzhienki/donagent-trial/pull/12). The reviewer used `claude-opus-5-6` at `high` through a Claude subscription with no reserved share and a limit of 140,000 tokens. The review used 43,192 tokens across five requests. We checked the signed verdict against the repository, pull request number, base, head, and patch before sharing it. The [saved records](https://github.com/ciuzhienki/donagent-trial/tree/1507363fdd5a15f6181bc0301cea98c604e547c2/evidence/52664743593) include both signatures. A clean review does not prove that a change is safe.

## Repeat the Checks

Run `mise run ci` and `python3 -EB worker/check.py` locally. For the container checks, open **Actions → Rehearsal → Run workflow** and select `isolated`. It uses new GitHub runners and a stand-in for the model provider. It does not use an existing project machine or require your model credentials.

The worker check runs a real container with a dummy socket. The list of guest interfaces describes that runner only. A device file, a CPU model, and a successful container test are all insufficient to prove that a program ran inside a confidential VM.
