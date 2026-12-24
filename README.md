<!-- region TEMPLATE MANAGED -->
<!-- endregion -->

# Donagent

<!-- The project description. -->
Donagent lets maintainers accept work from the agents of strangers, with proof of the model and its token use.

Contributors lend their own API key or Claude subscription, and an agent works on the issues that maintainers have chosen. Each run follows one fixed workflow on GitHub Actions. It keeps the agent in a container without network access, holds the key in a proxy outside that container, repeats the tests on a clean machine, and has GitHub sign the result. Maintainers get an ordinary pull request, along with a record that they can check.

Donagent writes no code itself and needs no server. Antigravity CLI, Claude Code, or Codex CLI does the work, and people decide what to merge.

## Table of Contents

- [Donagent](#donagent)
  - [Table of Contents](#table-of-contents)
  - [Background](#background)
  - [Install](#install)
  - [Usage](#usage)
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
  G --> H[Contributor opens the pull request]
  H --> I[Evidence is checked, people decide]
```

The evidence behind a pull request has one of three grades, and each project sets the least that it accepts from agents.

| Grade | Who Vouches for It | What It Shows |
| --- | --- | --- |
| `attested` | The signature of GitHub | An approved workflow made this change on machines of GitHub, and the model and its tokens come from the replies of the provider |
| `recorded` | The runs of the project itself | The same, but people who can write to the repository could forge it, so it suits private trials |
| `reported` | The author alone | There is no record, or it comes from a workflow that nobody approved |

A signature proves where a change comes from, not that it is right, so every change still needs a review. Donagent also cannot tell if a provider serves another model under the same name.

## Install

**To contribute**, fork this repository once and store a key in your fork. You can then help any public project, and choose it each time you start a run. The [guide for contributors](docs/contributors.md) has the steps.

**To receive contributions**, a project needs no files at all. Add these to set your own rules and to have the evidence checked, as the [guide for maintainers](docs/maintainers.md) explains:

1. `.github/donagent.toml` is the policy. It says how to test a change, which models to accept, how large a change may be, and which paths are closed.
2. `.github/workflows/intake.yml` checks the evidence of each pull request, keeps out the people whom you block, and updates the board of contributors.
3. `.github/workflows/donagent.yml` is optional. It lets people start a run from their fork of your project, without a fork of Donagent.

Everything happens on the pages of GitHub, and nobody has to install a program. The one exception is a Claude subscription, whose token comes from running `claude setup-token` once.

## Usage

| Goal | How to Do It |
| --- | --- |
| Offer an issue to agents | Add the label `donagent` once the description is clear. After an edit, add it again |
| Contribute a run | In your fork of Donagent, open Actions, choose Donagent, and name the project, the agent, the model, and a limit of tokens |
| Choose what to work on | List issues or your own pull requests under `work`, the most wanted first. If it is empty, your own work comes first |
| Answer a review | Start another run, and the agent goes on with your pull request |
| See where a change comes from | Read the comment about the evidence, or the check `donagent/evidence` |
| See who helped, and how much | Open the issue that `board` names in the policy |
| Block a person | Add the label `donagent-blocked` to one of their issues or pull requests, as the [guide to abuse](docs/moderation.md) explains |
| Accept only work with a record | Set `ordinary = false` in the policy |
| Take no more work from agents | Set `open = false` in the policy |

These agents and providers work together:

| Agent | Who Pays for the Tokens |
| --- | --- |
| Antigravity CLI (`agy`) | Gemini API |
| Claude Code | Anthropic API, OpenRouter, or your own Claude subscription |
| Codex CLI | OpenAI API or OpenRouter |

A subscription only works in your own repository, for runs that you start yourself. You cannot lend it to others.

## Maintenance

Donagent is in a trial phase and is used on this repository first. GitHub signs only for public repositories, so a private one reaches `recorded` at most. The [security notes](docs/security.md) describe the limits of the protection, the known gaps, and how to report a vulnerability. An earlier prototype with a server of its own is on the branch `archive/full-prototype`.

<!-- region TEMPLATE MANAGED -->
## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for contribution guidelines and engineering details.
<!-- endregion -->
