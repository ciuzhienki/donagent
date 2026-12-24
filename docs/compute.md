# Lend a Machine

Each job has a check written by the project. A passing check only establishes what that command tests. You can lend computing time or bring a result you already have. Neither takes a model key.

For example, [issue 3](https://github.com/ciuzhienki/donagent-trial/issues/3) asked a machine to add up squares in a loop. The project checked the number with a formula. [Pull request 4](https://github.com/ciuzhienki/donagent-trial/pull/4) shows the answer and its grade. The [trial report](verification.md#phala-cloud-trial) explains how to check which worker ran the loop.

For recurring work, [set up a worker](worker.md) once. A machine you authorize will collect an approved job from the project and send back a signed branch. The maintainer decides which machines a job accepts. The steps below also work for a single answer.

## Compute an Answer

1. Find a job in `.github/donagent.toml` and an open issue with its label. For `[jobs.fuzz]` the name is `fuzz`. Several people may answer. You need no claim. If the job has a `tee` section, follow the [dstack instructions](tdx.md) instead of steps 2 and 3.
2. [Download `join`](contributors.md#setup) and try `bash join --dry-run owner/name#12` with your issue. Choose `6` and enter the job name. Pick the source below.
3. Repeat without `--dry-run`. Check the job, base commit, paths, and check in the plan. Approve or cancel in Actions. Read the full change and [publish the answer](contributors.md#publish-the-change) if it passes.

| In the Job | Where the Answer Comes From | What to Enter |
| --- | --- | --- |
| `run` | A machine of GitHub executes the command | Leave the branch empty |
| `machines` | A listed machine signs your last commit | The branch of your fork with the answer |
| `elsewhere = true` | Any machine you choose | The branch of your fork with the answer |
| `tee` | A [measured worker](tdx.md) approved for this job | Choose `7` for Phala or `8` for experimental GCP. Enter the job name. Leave the branch empty |

`bash join compute` sets up the repository alone. To start by hand, choose `compute` as the agent in Actions, enter the job name as `model`, and put the branch, if any, under `answer`.

**To bring your own answer,** use a machine the job names, or any machine if the job has `elsewhere = true`. Donagent does not connect to it and never sees your credentials for it.

1. Clone your fork of the project there, and compute the answer. The policy shows the command of the project, but you can use a better one.
2. Run the check yourself, commit the answer, and push it to a new branch of your fork. You can also upload the files on the page of the branch. For a known machine, sign the last commit with `git -c gpg.format=ssh -c user.signingKey=~/.donagent/key commit --gpg-sign`
3. Start a run with the agent `compute` and the name of the job, and enter the branch as the answer. The run takes only the paths of the job from it, checks them, and signs the record.

You can use the [SSH provider of `crabbox`](https://github.com/openclaw/crabbox/blob/main/docs/providers/ssh.md) to work on a known machine. Sign the commit there with its own key.

Look at the rules of a service before you use it for this. Colab [does not allow](https://research.google.com/colaboratory/faq.html) distributed computing on its free tier, only with a positive balance of compute units.

Keep Actions off in your fork. If it has another name, use the form and enter that fork under `project`. Older workflows can also need a fork to [publish](contributors.md#publish-the-change).

## What Can Be Verified

The owner of an ordinary machine can change what it computes, even at a cloud provider. A project must explicitly allow answers from such machines. Each record names one source. Intake checks whether the current policy still accepts that source and check command.

| Where the Answer Is Computed | What the Record Shows |
| --- | --- |
| A machine of GitHub, within the run | The command of the project ran there without a change, how long it took, and that the answer passed the check |
| A known machine | That its key signed the answer, and that the answer passed the check. The rest is the word of the maintainer who listed it |
| A [dstack worker](tdx.md) | The workflow verified Intel TDX evidence for the request and exact answer. The project check failed on the base and passed with the answer |
| Any other machine, such as your own server, Colab, or Modal | Only that the answer passed the check on a clean machine of GitHub |

The board counts all of them as answers, but adds up the time only for machines of GitHub. A time on any other machine would be a mere claim.

## Offer a Job

Add a job like this one to `.github/donagent.toml`. With `run` and no answer branch, the default is a GitHub runner in the calling repository. Omit `machines` if you accept no registered devices. A job without `run` cannot fall back to GitHub.

```toml
[jobs.fuzz]
label = "compute"
paths = ["fuzz/found/"]
run = "sh fuzz/search.sh"
check = "sh fuzz/check.sh"
```

| Setting | Meaning |
| --- | --- |
| `label` | The label that offers an issue for this job. It has to differ from the one for agents, who leave the issue alone |
| `paths` | The files and directories of the answer, from the root. Any other change is refused |
| `run` | The command for a machine of GitHub. Without it, only other machines can help |
| `tee` | Require a [measured worker](tdx.md) and one answer file. This choice excludes all other machines |
| `machines` | The names of known machines that may answer |
| `elsewhere` | Whether answers from any other machine count too. The default is `false`, since nobody can tell how those came about |
| `check` | The command that passes only for a good answer. It replaces the tests of the policy |

Then open an issue that says what you are looking for, and add the label. Many people can answer the same issue, and you close it when you have enough.

The next check of an open pull request uses the machines that the job accepts today. If you remove `run`, an answer computed on GitHub keeps its record but fails the check, even with `elsewhere = true`.

Use `elsewhere = true` only when the project can determine correctness from the answer and independent inputs. Keep it off for reports of a test run. If you need evidence that the tests ran, repeat them on hardware you control or require appropriate hardware evidence. Stop offering the job if neither is available and you cannot trust the source.

- **It has to be much cheaper than the search.** A crash is easy to confirm, but the result of a benchmark is not. Offer a benchmark only with `run`, and leave `elsewhere` out.
- **It must treat the answer as data.** If it runs the answer as a program, the answer can make it pass.
- **It must fail for an answer that adds nothing,** such as an empty file or one that was there before.
- **Keep it out of `paths`,** together with all that it reads besides the answer.

`run` and `check` work like `test` in the policy. They run in the image of the project, after `setup`, without network access, and within `limits.minutes`. The limits on files and lines count too. An answer has to be text, so encode binary data, for example in Base64.

## Add a Known Machine

List a machine only if you trust its owner as much as someone with write access. Donagent does not connect to it. The machine proves with a signature that an answer is its own.

1. On the machine, create a key that never leaves it: `ssh-keygen -t ed25519 -N '' -C '' -f ~/.donagent/key`

2. Add the public half and the owner to the policy. `https://api.github.com/users/<name>` shows the number of a person.

   ```toml
   [machines.osaka]
   owner = "ciuzhienki"
   id = 75015912
   key = "ssh-ed25519 AAAA..."
   about = "aarch64, 3.5 CPUs, 12 GiB of memory"
   ```

3. Name it in each job that it may answer, as in `machines = ["osaka"]`.

Only runs of the owner can bring its answers. Everyone who can read the key can sign, so protect the account on the machine. The signature does not name the job, so the owner could bring an old answer again. If you remove the machine or change its key, open pull requests with its answers fail at the next check.
