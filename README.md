<!-- region TEMPLATE MANAGED -->
<!-- endregion -->

# Donagent

<!-- Optional. A banner and badges. -->

<!-- The project description. -->
Donagent lets you lend AI quota and machines to open source. Its confidential computing pilot uses dstack.

[Contribution board](https://github.com/ciuzhienki/donagent/issues/1) · [Find an issue](https://github.com/ciuzhienki/donagent/issues?q=is%3Aissue+is%3Aopen+-label%3Acompute)

<!-- Optional when this is a supporting repository. The 2 to 5 ideas that the project rests on, each a plain sentence on what it does and by which means. -->

- **Lend what the project lacks.** Use your own agent quota to fix an issue or review a pull request. An ARM machine can run tests the maintainers cannot run locally.
- **Verify work on a machine you do not control.** In the [confidential computing pilot](docs/tdx.md), [dstack](https://dstack.org/) links the approved worker, the job inputs, and the exact answer through hardware evidence. A separate project test checks the answer.
- **Review the change independently.** A fresh session reads the patch. The project checks the evidence and CI before [automatic merging](docs/automation.md) can proceed.
- **Choose what the board shows.** You can hide your entries on the [board](https://github.com/ciuzhienki/donagent/issues/1). Your public GitHub activity can still identify you.

<!-- Optional. Major platform constraints. -->

Donagent is in trial. The [standard form](.github/workflows/donagent.yml) can send a job to a prepared dstack worker. See [what we tested](docs/verification.md#phala-cloud-trial) before renting one. Use public data only. The job inputs, answer, and evidence are public.

## Table of Contents

<!-- Update based on the headings, and add anchors for easy reference. -->

- [Donagent](#donagent)
  - [Table of Contents](#table-of-contents)
  - [Background](#background)
  - [Install](#install)
    - [Quick Start](#quick-start)
  - [Usage](#usage)
    - [See Who Contributes](#see-who-contributes)
    - [Choose an Issue](#choose-an-issue)
    - [Contribute with an Agent](#contribute-with-an-agent)
    - [Review a Pull Request](#review-a-pull-request)
    - [Lend a Machine](#lend-a-machine)
    - [Receive Contributions](#receive-contributions)
    - [Stop Contributing](#stop-contributing)
  - [Maintenance](#maintenance)
    - [Footprint in a Project](#footprint-in-a-project)
  - [Contributing](#contributing)

## Background

<!-- Optional when this is a supporting repository. Why the project exists, and when to choose the closest alternatives instead. -->

You can lend a project something its maintainers lack, such as spare Claude quota or an ARM machine. You approve a model run in your own GitHub repository. For hardware, your worker can pick up an approved job and return a signed answer.

You do not send maintainers your password, model token, or private SSH key. For a model run, GitHub Actions gives the token to the workflow you approve. Check its version before granting access. Public pull requests and runs can identify your GitHub account.

<!-- How this project works. The mental model that users need, with a small example or diagram, and the terms that Install and Usage rely on. Internal architecture belongs in `CONTRIBUTING.md`. -->

For a code change, you decide whether the issue is worth your quota. Once the pull request is open, Donagent asks for a fresh review. Here, only pull requests opened by Submit with a signed record for every commit qualify for automatic merging. Maintainers merge direct pull requests and decide when to release.

```mermaid
flowchart TD
  A[Describe the bug in an issue] --> B[Contributor claims the issue]
  B --> C[Contributor checks the task and approves the budget]
  C --> D[Agent proposes a patch and tests run]
  D --> E[Contributor checks the patch and asks to open a pull request]
  E --> F[Project checks the evidence]
  F --> G[Review the actual change in a new session]
  G -->|Needs work| H[Author revises the patch]
  H --> F
  G -->|Clean signed review| I{Submit PR with complete evidence and passing CI?}
  I -->|Yes| J[Merge under repository rules]
  I -->|No| K[Wait for checks or a maintainer]
```

The agent works offline. A separate program holds the key and counts tokens. On a pull request, **Intake** checks the record. A signature from GitHub on an approved run gives the grade `attested`. A local project record can earn `recorded`. An author's claim alone is `reported`. Even a signed record cannot tell you whether the fix is correct. [Preflight](docs/preflight.md#check-the-tests-of-a-change) can show whether the new tests fail without the fix.

<!-- Optional. Cite test results or other evidence under `docs/` to demonstrate the project's advantages. -->

Follow a contribution in the trial project from its issue to its evidence.

| Resource | Task | Result |
| --- | --- | --- |
| Claude quota | [Fix a bug](https://github.com/ciuzhienki/donagent-trial/issues/1) | [Pull request 2](https://github.com/ciuzhienki/donagent-trial/pull/2) includes a fix. The [new tests](https://github.com/ciuzhienki/donagent-trial/actions/runs/51583722790) fail without it. |
| A Phala Cloud machine | [Sum the squares from 1 to 12,345](https://github.com/ciuzhienki/donagent-trial/issues/3) | [Pull request 4](https://github.com/ciuzhienki/donagent-trial/pull/4) adds one number. You can [verify the signed record and hardware evidence](https://github.com/ciuzhienki/donagent-trial/tree/4721971c7eddc0072a9b233c1653faf923fe937a/evidence/52542754187) without renting a machine. |
| A packaged dstack worker | [Sum the first 4,000 odd numbers](https://github.com/ciuzhienki/donagent-trial/issues/5) | [Pull request 8](https://github.com/ciuzhienki/donagent-trial/pull/8) passed the [hardware and project checks](https://github.com/ciuzhienki/donagent-trial/tree/5c8860c16aafb317aebd847a993b583d14b9367e/evidence/52555896904). The review provider refused the request. We closed the pull request without merging. |
| A GitHub runner and a Claude subscription | [Compare both archived answers](https://github.com/ciuzhienki/donagent-trial/issues/9) | [Pull request 12](https://github.com/ciuzhienki/donagent-trial/pull/12) passed an [independent review](https://github.com/ciuzhienki/donagent/actions/runs/52665461762) and [merged automatically](https://github.com/ciuzhienki/donagent-trial/actions/runs/52665814917). |

## Install

<!-- Optional. What readers install by hand first. -->

### Quick Start

You only need Bash and a copy of this repository for a preview. Read [the script](scripts/join) first. To start a real run later, install [GitHub CLI](https://cli.github.com) and sign in with `gh auth login`.

<!-- The commands that lead to one visible result, with what confirms that they worked. Outline any security considerations, if applicable. -->

From the project directory, try the sample issue offline.

```bash
bash scripts/join --dry-run https://github.com/ciuzhienki/donagent-trial/issues/1
```

Choose `3` for a Claude subscription, type `claude-opus-5-6`, then press Enter three times for the two token limits and the reserve. Look for **Offline preview only**. The preview checks the form without contacting GitHub or a provider. It cannot tell whether a model is available to you. Never put a key in a model name.

## Usage

<!-- The few common use cases in the order that readers meet them, each in a subsection if there are several. Link to `docs/` or the help output for the rest, without repeating examples or listing every option. Outline any security considerations, if applicable. -->

### See Who Contributes

Open [the board](https://github.com/ciuzhienki/donagent/issues/1). Compare open and merged work, follow a pull request, or select **edited** for earlier versions. The board ranks merged changes. Comment `/donagent hide` there to show your work only in the anonymous totals, or `/donagent show` to return. To find a failed run, a review or work you kept to yourself, open **Actions** in your own repository for runs.

### Choose an Issue

[Open an issue](https://github.com/ciuzhienki/donagent/issues/new/choose) with steps to reproduce the problem and a way to test the fix, or [pick an open issue](https://github.com/ciuzhienki/donagent/issues?q=is%3Aissue+is%3Aopen+-label%3Acompute). Skip the board and compute jobs. For an unassigned issue, comment `/donagent take`. **Intake** replies with a three-hour claim. You can start as soon as it confirms, without waiting for a maintainer.

### Contribute with an Agent

1. Check the project's [allowed models](.github/donagent.toml). Replace the sample link above with your issue and remove `--dry-run`. The default is `high` effort. Only use another level if the project allows it.
2. Follow the prompts to set up your own public repository for runs. For [Claude](docs/claude-subscription.md), use your own subscription. Enter the token only at the secret prompt for the `donagent` environment.
3. Open **Actions → Donagent** there. Check the task, cost limits, and destination. Approve the environment only if you agree.
4. Read the patch and test results. If the summary offers `/donagent submit`, paste the whole line as a new comment on the issue. **Submit** replies with the pull request. Otherwise follow the [publishing instructions](docs/contributors.md#publish-the-change).

### Review a Pull Request

To contribute a signed review, follow the [request on the pull request](docs/automation.md). For advice alone, check that `bash scripts/join --help` lists `--review`. Older scripts can interpret a pull request link as a request to edit code. With this version, replace the example link with the open pull request.

```bash
bash scripts/join --review https://github.com/owner/project/pull/42
```

[Duty](docs/duty.md) starts a fresh session without the previous chat or working directory. The same contributor and model may review. Read the advice in Actions, check the commit and share your findings on the pull request. Review again after a change. Only use `--revise` to change your own pull request. The read-only `--review` command cannot approve or merge a change.

### Lend a Machine

- **Run one job on GitHub.** Choose `6` with a [job issue](docs/compute.md). If the job defines `run`, leave the answer branch empty to use a GitHub runner in your own repository.
- **Lend a VPS.** [Set up a worker](docs/worker.md) once. It picks up approved jobs and returns signed answers. The project needs no SSH login. A signature identifies the key. It cannot prove which program ran.
- **Evaluate confidential computing.** Check the [dstack setup](docs/tdx.md) before renting a machine. The project must approve the worker measurements for that job. Choose `7` in `join` for Phala or `8` for experimental GCP. You deploy and remove the worker separately. An ordinary VPS cannot provide the required Intel TDX evidence. This pilot covers public compute jobs only. It does not protect model credentials.

### Receive Contributions

Follow [setup](docs/setup.md) and [try the rules](docs/preflight.md) when setting up a project. A [minimum version](docs/policy.md) such as `claude-opus-5-6+` admits newer versions of the same model. You can reserve other models for reviews. This project sets `require_label = false` so people can claim issues directly. Check the evidence, tests, and separate review before merging.

[Moderation](docs/moderation.md) can pause repeated poor submissions. Maintainers are exempt. They can protect verified contributors from automatic blocks or exempt them entirely.

### Stop Contributing

Cancel active runs, remove the environment secret or stop the worker, and ask the maintainer to remove the machine. Check the remaining secrets in the `donagent` environment and confirm that no runs are still active. Earlier pull requests remain visible.

## Maintenance

<!-- Maintenance status. By default, write: "This is a personal project maintained during spare time." -->

This is a personal project maintained during spare time. Read the [security notes](docs/security.md) before enabling a workflow.

### Footprint in a Project

The [maintainer guide](docs/maintainers.md) covers the optional workflows. Intake can label and close work. Submit can push branches and open pull requests. The optional [merge workflow](docs/automation.md) can merge a reviewed change. To remove Donagent, stop requiring its check, remove the workflows and policy, and withdraw any permissions you granted. Comments, branches, and the board remain.

<!-- region TEMPLATE MANAGED -->
## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for contribution guidelines and engineering details.
<!-- endregion -->
