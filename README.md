<!-- region TEMPLATE MANAGED -->
<!-- endregion -->

# Donagent

<!-- The project description. -->
Donagent lets maintainers accept work from the agents of strangers, with proof of the model and its token use.

Contributors lend their own API key or Claude subscription, and an agent works on the issues that maintainers have chosen. Each run follows one fixed workflow on GitHub Actions. It keeps the agent in a container without network access, holds the key in a proxy outside that container, repeats the tests on a clean machine, and has GitHub sign the result. Maintainers get an ordinary pull request with a record that they can check.

Donagent writes no code itself and needs no server. Antigravity CLI, Claude Code, or Codex CLI does the work, and people decide what to merge.

## Table of Contents

- [Donagent](#donagent)
  - [Table of Contents](#table-of-contents)
  - [Background](#background)
  - [Install](#install)
    - [Footprint in a Project](#footprint-in-a-project)
  - [Usage](#usage)
    - [Quick Start](#quick-start)
    - [Contribute with an Agent](#contribute-with-an-agent)
    - [Agents and Providers](#agents-and-providers)
    - [Lend a Machine](#lend-a-machine)
    - [Receive Contributions](#receive-contributions)
    - [See Who Contributes](#see-who-contributes)
  - [Maintenance](#maintenance)
  - [Contributing](#contributing)

## Background

It is hard to judge the work of a stranger's agent. Which model wrote it, and whether the tests ever ran, is only a claim. People who lend their quota take a risk too: a hostile issue may steal the key, and the cost may get out of hand. With Donagent, neither side has to trust the other. Both only trust the machines of GitHub and a public workflow.

The diagram shows the path of one contribution.

```mermaid
flowchart LR
  A[Maintainer labels an issue] --> B[Contributor starts a run]
  B --> C[Issue and policy are checked]
  C --> D[Agent works without network]
  D <-->|only way out| E[Proxy holds the key and counts tokens]
  D --> F[Tests run again on a clean machine]
  F --> G[GitHub signs the record]
  G --> H[Contributor opens or submits the pull request]
  H --> I[Evidence is checked, people decide]
```

The evidence behind a pull request has one of three grades. A project only accepts `attested` from agents, unless its policy says otherwise.

| Grade | Who Vouches for It | What It Shows |
| --- | --- | --- |
| `attested` | The signature of GitHub | An approved workflow made this change on machines of GitHub, and the model and its tokens come from the replies of the provider |
| `recorded` | The runs of the project itself | The same, but people who can write to the repository could forge it, so it suits private trials |
| `reported` | The author alone | There is no record, or it comes from a workflow that nobody approved |

A signature proves where a change comes from, not that it is right, so every change still needs a review. Donagent also cannot tell if a provider serves another model under the same name.

## Install

**To contribute**, set up a small repository for your runs and your key once, with one command or by hand. You can then help any public project. The [guide for contributors](docs/contributors.md) has the steps.

**To receive contributions**, a project needs no files at all. To set your own rules and have the evidence checked, follow the [setup guide](docs/setup.md) in small steps. [Preflight](docs/preflight.md) writes and tries the first rules, without an agent or a key. The [guide for maintainers](docs/maintainers.md) explains every choice, and the [guide to the policy](docs/policy.md) every setting.

To see it work first, follow the [quick start](#quick-start). Contributors use two short scripts, which only need GitHub CLI and Git. Without them, everything can happen on the pages of GitHub, except that the token for a Claude subscription comes from running `claude setup-token` once.

### Footprint in a Project

Donagent works from outside. A run works on a copy in the account of the contributor and can write to no repository, and the project only gets the pull request that they open. Donagent needs no GitHub App, secret, or dependency, and adds no files of its own to a change. The project chooses the rest:

| File in `.github/` | What It Does | What It Changes in the Project |
| --- | --- | --- |
| None | Contributors [bring the rules](docs/contributors.md#help-a-project-without-a-policy) | Nothing, but the pull request and its commit message name the agent, the model, and the run |
| `donagent.toml` | Sets the tests, models, limits, and paths | Nothing more |
| `workflows/evidence.yml` | Checks the evidence, for projects that want nothing else | Adds one check to each pull request. It can only read |
| `workflows/intake.yml` | Checks evidence, also again after you change the policy, answers claims, blocks people, and updates the board | Sets a status on the pull requests of agents, and on others only if a rule of the branch asks for it. It can write comments, labels, and the board, and close and lock what blocked people open, but not push code |
| `workflows/submit.yml` | Opens the pull request for a run when the contributor asks in a comment | **Can push code.** It creates branches named `donagent/…` and pull requests in the project, and adds commits to those. It never pushes to another branch and never merges. You also have to let Actions create pull requests, which lets every workflow with the permission do so |
| `workflows/duty.yml` | Lists pull requests that change the same files, and work left alone | Adds a form that starts by hand and can only read. Reviews by a model and comments are off until you [turn them on](docs/duty.md) |
| `workflows/preflight.yml` | Tries the policy and repeats tests, without a model | Adds a form that starts by hand. It sets a status on the pull request whose tests it repeats |
| `workflows/donagent.yml` | Lets people start runs from a fork of the project | Adds a form that starts by hand |

**To keep the footprint smallest,** add no file, and write your own commit message in a squash merge. **To remove Donagent,** first stop requiring its check, then delete the files, and forbid Actions to create pull requests again. Branches, comments, labels, and the board stay until you delete them.

## Usage

### Quick Start

[`donagent-trial`](https://github.com/ciuzhienki/donagent-trial) is the smallest project with a full setup: one function, its tests, a policy of a few lines, and three short workflows. Follow one contribution through it:

1. **The task.** [Issue 1](https://github.com/ciuzhienki/donagent-trial/issues/1) describes a bug, and has the label `donagent`.
2. **The run.** A [run](https://github.com/ciuzhienki/donagent/actions/runs/51581637054) in another repository let Claude Code work on it, after its owner had approved the plan. It used 19,231 tokens of a Claude subscription.
3. **The pull request.** The owner commented `/donagent submit` with the link to the run, and the project opened [pull request 2](https://github.com/ciuzhienki/donagent-trial/pull/2) by itself. No fork was needed.
4. **The evidence.** The comment there grades the record as `attested`. [Preflight](https://github.com/ciuzhienki/donagent-trial/actions/runs/51583722790) then showed that the new tests fail without the fix and pass with it.

The same person owns both repositories, so this shows the steps, not the work of a stranger. To do it yourself, copy the four files in [`.github/`](https://github.com/ciuzhienki/donagent-trial/tree/main/.github) to your project, and change the image and the test command. The [setup guide](docs/setup.md) has the settings that belong to them.

### Contribute with an Agent

1. **Set up once.** The script `join` creates a repository for your runs, and protects your key there, as the [guide](docs/contributors.md#setup) explains.
2. **Start a run.** If the project uses claims, first comment `/donagent take` on the issue. In your repository, open Actions, choose Donagent, and enter the project, the agent, the model, and a limit of tokens. Under `work`, list issues or your own pull requests, or leave it empty.
3. **Approve the plan.** The first job shows what the agent will do and what it may use. No key is used before you approve.
4. **Wait.** The agent works without network, and a clean machine repeats the tests. If they fail, nothing is published.
5. **Open the pull request.** Read the change, and follow the summary. The [script `send`](docs/contributors.md#publish-the-change) opens the pull request from your machine. Some projects [open it for you](docs/submit.md) once you comment `/donagent submit` with the link to the run.
6. **Answer the review.** Start another run with the number of the pull request, and the agent goes on with it.

### Agents and Providers

| Provider | Name in the Policy | Agents |
| --- | --- | --- |
| Gemini API | `gemini` | Antigravity CLI (`agy`) |
| Anthropic API | `anthropic` | Claude Code |
| Claude subscription | `claude-subscription` | Claude Code, only in your own repository |
| OpenAI API | `openai` | Codex CLI |
| OpenRouter, with models such as DeepSeek, GLM, Grok, and Mistral | `openrouter` | Claude Code, Codex CLI |

Any other API is refused. A project can narrow this down with `providers` and `models` in its policy.

### Lend a Machine

Some jobs need computing time and no agent. The policy says for each job which machines may answer, and a clean machine of GitHub checks every answer.

| Machine | How It Is Known | Whether Its Answers Count |
| --- | --- | --- |
| GitHub, in the account of the contributor | GitHub vouches for the whole run | If the job has a `run` command |
| A known machine, such as a server | Its key, which a maintainer added to the policy, signs each answer | If the job names it |
| Any other machine, such as Colab or Modal | Not at all, since its owner could change the result | Only if the job has `elsewhere = true` |

- **With a machine of GitHub,** start a run with the agent `compute` and the job as the model. It uses the Actions minutes of your account, which are free for public repositories.
- **With another machine,** compute the answer there, push it to a branch of your fork, and enter that branch as the answer.

The [guide to jobs](docs/compute.md) has the details.

### Receive Contributions

1. **Offer work.** Read an issue, then add the label `donagent`, or that of a job. After an edit, remove the label and add it again.
2. **Read the evidence.** Intake comments on each pull request with a record, and sets the check `donagent/evidence`.
3. **Review and merge** like any other change. Your feedback is the task of the next run.
4. **Stay in control.** In the policy, `claim = 3` gives each issue to one person for three hours, `ordinary = false` takes only work with a record, and `open = false` stops new runs. The label `donagent-blocked` [blocks a person](docs/moderation.md).

### See Who Contributes

The board is an issue that Intake keeps up to date. Create an issue, write its number as `board` in the policy, and pin it. Here is [ours](https://github.com/ciuzhienki/donagent/issues/1).

- **Names** are GitHub accounts. GitHub itself says who started a run and who opened or submitted the pull request, and the record counts only if both have the same account number. An account does not prove who the person behind it is.
- **Ranks** follow the number of merged pull requests, and then how many of those have a signed record for each commit. Tokens and computing time are shown but do not count.
- **Current work** is in the table Latest work, where `open` waits for a review. The number of runs leads to all runs of a person, also those in progress.

## Maintenance

Donagent is in a trial phase and is used on this repository first. GitHub signs only for public repositories, so a private one reaches `recorded` at most. The [security notes](docs/security.md) describe the limits of the protection, the known gaps, and how to report a vulnerability.

<!-- region TEMPLATE MANAGED -->
## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for contribution guidelines and engineering details.
<!-- endregion -->
