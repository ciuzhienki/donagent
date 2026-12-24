# Lend a Machine

Some work needs a machine and no agent: fuzz a parser, look for a counterexample, or tune parameters. A maintainer describes such work as a job, and contributors lend the computing time.

## What Can Be Verified

The owner of a machine can change what it computes. That is true for a server at home, but also for Colab and Modal: both let the owner of the account run commands in a live session, for example with `modal container exec`. Their platforms can show at most that a session belongs to an account, not that its result is untouched. Donagent therefore never trusts such a machine. It refuses its answers by default, and if a project allows them, only the check counts. The exception is a [known machine](#add-a-known-machine), for which a maintainer vouches.

| Where the Answer Is Computed | What the Record Shows |
| --- | --- |
| A machine of GitHub, within the run | The command of the project ran there without a change, how long it took, and that the answer passed the check |
| A known machine | That its key signed the answer, and that the answer passed the check. The rest is the word of the maintainer who listed it |
| Any other machine, such as your own server, Colab, or Modal | Only that the answer passed the check on a clean machine of GitHub |

The board counts all of them as answers, but adds up the time only for machines of GitHub. A time on any other machine would be a mere claim.

## Offer a Job

Add the job to `.github/donagent.toml`:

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
| `machines` | The names of known machines that may answer |
| `elsewhere` | Whether answers from any other machine count too. The default is `false`, since nobody can tell how those came about |
| `check` | The command that passes only for a good answer. It replaces the tests of the policy |

Then open an issue that says what you are looking for, and add the label. Many people can answer the same issue, and you close it when you have enough.

The check decides everything, so write it with care:

- **It has to be much cheaper than the search.** A crash is easy to confirm, but the result of a benchmark is not. Offer a benchmark only with `run`, and leave `elsewhere` out.
- **It must treat the answer as data.** If it runs the answer as a program, the answer can make it pass.
- **It must fail for an answer that adds nothing,** such as an empty file or one that was there before.
- **Keep it out of `paths`,** together with all that it reads besides the answer.

`run` and `check` work like `test` in the policy: in the image of the project, after `setup`, without network access, and within `limits.minutes`. The limits on files and lines count too. An answer has to be text, so encode binary data, for example in Base64.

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

## Compute an Answer

First follow the [setup for contributors](contributors.md#setup). You need no key for a model.

**On a machine of GitHub,** start a run with the agent `compute`, and enter the name of the job as the model. The rest works as with an agent.

**On any other machine,** if the job names it or has `elsewhere = true`, use whatever you like. Donagent does not connect to it and never sees your credentials for it.

1. Clone your fork of the project there, and compute the answer. The policy shows the command of the project, but you can use a better one.
2. Run the check yourself, commit the answer, and push it to a new branch of your fork. You can also upload the files on the page of the branch. A known machine has to sign the last commit: `git -c gpg.format=ssh -c user.signingKey=~/.donagent/key commit --gpg-sign`
3. Start a run with the agent `compute` and the name of the job, and enter the branch as the answer. The run takes only the paths of the job from it, checks them, and signs the record.

Look at the rules of a service before you use it for this. Colab [does not allow](https://research.google.com/colaboratory/faq.html) distributed computing on its free tier, only with a positive balance of compute units.

An answer from another machine always needs a fork, which you enter under `project` if its name differs. In both cases the summary of the run says how to [publish the answer](contributors.md#publish-the-change).
