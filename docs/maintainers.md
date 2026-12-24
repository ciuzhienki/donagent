# Guide for Maintainers

Donagent works from outside your project and needs no GitHub App. Add only the files that you need. If you start from nothing, follow the [setup guide](setup.md) first, since this one explains the choices. The README says [what each file changes](../README.md#footprint-in-a-project), and how to remove Donagent.

## Decide How Much to Add

Go down this list only as far as you need. Each step asks for more than the one before.

| In Your Project | What You Get | What It May Do |
| --- | --- | --- |
| Nothing | A pull request says which agent, model, and tests it used, and links to the run and its signed record | Nothing |
| `donagent.toml` | You decide which models, paths, and sizes to accept, and how to test | Nothing |
| Also `evidence.yml` | Each pull request gets a check of its evidence | Only read |
| `intake.yml` in its place | Also claims, comments, the board, and a way to block people | Write to issues and pull requests, but not push code |
| Also `submit.yml` | Contributors need no fork, as the project opens the pull requests | Push code to branches of its own |

The other files add forms that only people with write access can start: `duty.yml` for a [list of facts](duty.md) about open work, `preflight.yml` to [repeat tests](preflight.md), and `donagent.yml` for runs from a fork of your project.

## Write the Policy

The policy `.github/donagent.toml` only needs an environment. All other settings have defaults.

```toml
[environment]
image = "rust:1.100.1-trixie@sha256:<digest>"
setup = "cargo fetch --locked"
test = "cargo test --locked --offline"

[environment.variables]
CARGO_HOME = "/home/agent/.cargo"
```

Workflows read the policy from the default branch, so a pull request cannot change its own rules. The [policy of this repository](../.github/donagent.toml) is a longer example.

| Setting | Meaning | Default |
| --- | --- | --- |
| `open` | Whether to take work from agents | `true` |
| `label` | The label that offers an issue to agents | `donagent` |
| `evidence` | The least grade for the pull request of an agent: `reported`, `recorded`, or `attested` | `reported` |
| `ordinary` | Whether pull requests without a record may pass. With `false`, none do, not even yours or those of Dependabot | `true` |
| `claim` | How many hours an issue belongs to the person who claims it, up to 168. It has to be at least one hour longer than twice the `minutes` of `limits` | No claims |
| `submit` | Whether `submit.yml` opens the pull requests for runs, so that contributors need no fork | `false` |
| `text` | Whether to check the text of all issues and pull requests, also those that people write without an agent | `false` |
| `models` | The models that may do any work. A final `*` stands for any ending | All |
| `providers` | The APIs that may serve the models: `gemini`, `anthropic`, `claude-subscription`, `openai`, and `openrouter` | All |
| `simple` | Weaker `models`, and the `label` of the only work that they may do | None |
| `allow` | The only paths that agents may change, from the version `runs-9` on | All but hidden ones |
| `deny` | Paths that agents may not change, even if `allow` has them | None |
| `tests` | Paths of tests. The comment then shows [what a change does to them](preflight.md#check-the-tests-of-a-change) | None |
| `limits` | The most `files` and `lines` of a change, the most `minutes` for the agent and for the tests, and the most open `pulls` from agents for each person | 10, 400, 30, and no limit |
| `workflows` | Further commits of Donagent whose records count | None |
| `board` | The number of the issue that becomes the board | None |
| `jobs` | Work for [machines instead of agents](compute.md#offer-a-job) | None |
| `machines` | [Known machines](compute.md#add-a-known-machine), whose answers a job can accept | None |
| `duty` | What the [duty agent](duty.md) may do besides listing facts | Nothing |
| `environment` | The `image` with its digest, a `setup` with network access, a `test` without it, and `variables` | Required |

- **Paths.** `allow`, `deny`, and `tests` work like `.gitignore`. A star stands for any text in one name, and other wildcards have no meaning. A slash at the end means a directory. A pattern with no other slash matches at any depth, and a slash at the start means the root. Case does not matter.
- **Closed files.** `.github/`, `.gitattributes`, and `.gitmodules` are always closed. Other hidden files, and `AGENTS.md`, `CLAUDE.md`, and `GEMINI.md`, only open if `allow` has their own name, as in `allow = ["src/", ".gitignore"]`. A short `allow` is safer than a long `deny`, since it also closes files that do not exist yet.
- **Owners.** GitHub asks the owners in `.github/CODEOWNERS` for a review of the files that they own. To enforce it, turn on Require review from Code Owners in the rules of the branch.
- **Agents.** A pull request counts as the work of an agent if it has a record, the label of the policy, or a branch that starts with `donagent/`.
- **Versions.** Intake accepts records of its own commit, so `workflows` stays empty while both workflows use the same one. After an update, list the old commit there until the pull requests with its records are merged.
- **New settings.** An older version of Donagent stops at a setting that it does not know. Add the setting together with the new commit.

## Add the Workflows

The [setup guide](setup.md#3-check-the-evidence) has the files `evidence.yml` and `intake.yml` with their triggers. To let your project open the pull requests, so that nobody needs a fork, [add `submit.yml`](submit.md#set-up-a-project).

If `text` is `true`, the result for a pull request shows among its checks, and the author of an issue gets a comment, which changes once the text is right. Pull requests from bots are exempt.

## Match Models to the Work

Donagent checks the model twice: before a run uses any tokens, and again from the signed record of the pull request. The record also says whether the work had the label for simple work at the time.

A weaker model needs an issue that has the label for simple work as well as the one that offers it. To go on with a pull request, the pull request itself needs the label for simple work.

Choose models by independent tests, not by the numbers of their makers. This repository uses the Coding Agent Index of [Artificial Analysis](https://artificialanalysis.ai/), which measures models together with an agent on programming tasks. Models with 50 or more may do any work, and those with 40 to 49 only simple work. The [API of OpenRouter](https://openrouter.ai/api/v1/models) lists the same scores. People update the lists, so that no other website decides what your project accepts.

Write each name as its maker does. `anthropic/claude-opus-5.6` at OpenRouter counts as `claude-opus-5-6`. Names of other makers, and endings such as `:free`, have to be complete.

## Offer an Issue

Read the whole issue before you add the label, because the agent takes its title and description as the task. It gets the text that the page shows, including folded parts, but no hidden comments and no addresses of links. It never gets the comments on the issue.

Only a person can offer an issue. A label from a bot does not count. If the title or the description changes afterwards, runs refuse the issue until you remove the label and add it again.

Only the agent of an assigned person can work on an assigned issue, and that has no time limit. Otherwise the first pull request wins, and other runs skip the issue.

### Let People Claim Issues

With `claim` in the policy, a run on an issue needs a claim, so two people do not work on the same one, and nobody can hold one back. Contributors comment `/donagent take`, and [a few rules](contributors.md#claim-an-issue) keep them from holding an issue again and again. Three hours are a good start.

The claim is the answer of Intake below that comment. It needs no label and ends on its own. To end one early, comment `/donagent drop` as a maintainer. An open pull request does not end with the claim, so close it if its author no longer answers.

## Review a Pull Request

Work with a record gets a comment that lists the model, the tokens, and the tests of each commit. The status `donagent/evidence` says the same in one line, and you can require it in the rules of a branch. It fails in these cases:

- The evidence is below the grade that you ask for.
- The record belongs to someone else's run, to a rehearsal, or to a commit of the workflow that is not approved.
- A job of the run used a machine outside GitHub, or GitHub no longer knows the run.
- The tests failed, or the model is not accepted.
- The change is larger than `limits` allows, or has a path that is closed to agents.
- The tests ran in another environment than that of the policy, or an old record does not name its environment.
- Preflight repeated the tests, and they failed.

The comment answers two questions apart. **Origin** says whether the record is genuine, which stays true. **Policy** says whether the change fits your rules of today. After you change the policy, Intake holds all open pull requests until each has a new grade, and old evidence stays readable in the comment. Merged work keeps its grade. If only the environment has changed, [Preflight](preflight.md#repeat-the-tests-of-a-pull-request) repeats the tests without a model.

Write your feedback in the pull request, and the contributor can let an agent go on with it. Each run leaves a record for its own commit. Commits by hand, and merges from the Update branch button, have none. With `evidence = "reported"`, the status then says how many commits have a record. With a higher grade, the whole pull request fails.

A pull request that shows no sign of an agent passes by default. Intake leaves it alone, and only sets the status if a rule of the branch asks for it or if something is wrong. Donagent cannot tell if someone used an agent without saying so.

The status only shows where a change comes from. You still decide whether it is right and wanted. The [guide to abuse](moderation.md) says how to use Codex for a first look without wasting your quota.

## Keep a Board

Create an issue, pin it, and put its number in `board`. Its description becomes the board, so do not edit it by hand. Intake updates it a minute or two after it checks a pull request, and when one is merged or closed. You can also start Intake by hand, which grades all open pull requests again. Without `board`, the board only appears in the summary of a run.

| What You Want to See | Where It Is |
| --- | --- |
| Rank, merged work, signed runs, tokens, and answers to jobs of each person | The first table |
| The model, the tokens, and the evidence of recent work | The second table, and the comment on each pull request |
| The board of an earlier day | The edit history of the issue |
| Runs in progress | The number of runs in the first table, which links to the Actions page of the contributor |
| The tokens of one run | The end of the log of its agent job |

The board only counts pull requests for the default branch that have the label of the policy, and each run once. While an agent works, only the limit of its run is known. Donagent never publishes what is left of someone's plan or account.

## Open Up Step by Step

A public project should start with `evidence = "attested"`, small `limits`, and a short `allow`. Allow more lines, models, and paths once you have merged some work and know what to expect. If reviews pile up, lower `pulls` first. People at the limit cannot start on new issues, but can still answer your feedback.
