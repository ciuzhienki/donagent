# Guide for Maintainers

Donagent works from outside your project and needs no GitHub App. Add only the files that you need. If you start from nothing, follow the [setup guide](setup.md) first, since this one explains the choices. The README says [what each file changes](../README.md#footprint-in-a-project), and how to remove Donagent.

## Decide How Much to Add

Go down this list only as far as you need, since each step asks for more.

| In Your Project | What You Get | What It May Do |
| --- | --- | --- |
| Nothing | A pull request says which agent, model, and tests it used, and links to the run and its signed record | Nothing |
| `donagent.toml` | You decide which models, paths, and sizes to accept, and how to test | Nothing |
| Also `evidence.yml` | Each pull request gets a check of its evidence | Only read |
| `intake.yml` in its place | Also claims, comments, the board, and a way to block people | Write to issues and pull requests, but not push code |
| Also `submit.yml` | Contributors only comment, and the project opens the pull requests | Push code to branches of its own |

The other files add forms that only people with write access can start: `duty.yml` for a [list of facts](duty.md) about open work, `preflight.yml` to [repeat tests](preflight.md), and `donagent.yml` for runs from a fork of your project.

## Write the Policy

The policy `.github/donagent.toml` only needs an image and a test command. The [guide to the policy](policy.md) lists all other settings and their defaults, by what they decide.

Two things are easy to miss. Files that others build with, such as manifests and lock files, stay [closed to agents](policy.md#what-it-may-change) until `allow` has their own name. And GitHub asks the owners in `.github/CODEOWNERS` for a review of their files, but only waits for them if you turn on Require review from Code Owners in the rules of the branch.

## Add the Workflows

The [setup guide](setup.md#3-check-the-evidence) has the files `evidence.yml` and `intake.yml` with their triggers, one of which GitHub blocks until you [allow it](setup.md#let-pull-requests-start-it). To let your project open the pull requests, [add `submit.yml`](submit.md#set-up-a-project).

## Match Models to the Work

Donagent checks the model twice: before a run uses any tokens, and again from the signed record of the pull request.

A weaker model always needs the label for simple work, even with `require_label = false`. To go on with a pull request, the pull request itself needs the label for simple work.

Choose models by independent tests, not by the numbers of their makers. This repository uses the Coding Agent Index of [Artificial Analysis](https://artificialanalysis.ai/), which the [API of OpenRouter](https://openrouter.ai/api/v1/models) lists too: models with 50 or more may do any work, and those with 40 to 49 only simple work. People update the lists, so that no other website decides what your project accepts.

Write each name as its maker does. `anthropic/claude-opus-5.6` at OpenRouter counts as `claude-opus-5-6`. Names of other makers, and endings such as `:free`, have to be complete.

## Offer an Issue

To let contributors choose work without waiting for you, set `require_label = false` at the top of the policy. They check the task before spending quota. You check the evidence, tests, and independent review on the resulting pull request. Keep the label for recording pull requests and continue to approve compute jobs separately.

By default, a maintainer must read the whole issue and add the label. The agent takes its title and description as the task. It gets the text that the page shows, including folded parts, but no hidden comments and no addresses of links. It never gets the comments on the issue.

Projects that require the default label can share [one search](https://github.com/search?q=label%3Adonagent+is%3Aissue+is%3Aopen&type=issues) for the label `donagent`, so keep that name if you can.

When a label is required, only a person can offer an issue. A label from a bot does not count. If the title or the description changes afterwards, runs refuse the issue until you remove the label and add it again.

Only the agent of an assigned person can work on an assigned issue, and that has no time limit. Otherwise the first pull request wins, and other runs skip the issue.

### Let People Claim Issues

With `claim` in the policy, a run on an issue needs a claim, so two people do not work on the same one, and nobody can hold one back. Contributors comment `/donagent take`, and [a few rules](contributors.md#claim-an-issue) keep them from holding an issue again and again. Three hours are a good start.

The claim is the answer of Intake below that comment. It needs no label and ends on its own. To end one early, comment `/donagent drop` as a maintainer. An open pull request does not end with the claim, so close it if its author no longer answers.

See [Review and merge](automation.md) for requests, signed reviews, and the three merge settings.

## Review a Pull Request

Work with a record gets a comment that lists the model, the tokens, and the tests of each commit. The status `donagent/evidence` says the same in one line, and you can require it in the rules of a branch. It fails in these cases:

- The evidence is below the grade that you ask for.
- The record belongs to someone else's run, to a rehearsal, or to a commit of the workflow that is not approved.
- A job of the run used a machine outside GitHub, or GitHub no longer knows the run.
- The tests failed, or the model is not accepted.
- The change is larger than `limits` allows, or has a path that is closed to agents.
- The tests ran in another environment than that of the policy.
- Preflight repeated the tests, and they failed.

The comment answers two questions apart. **Origin** says whether the record is genuine, which stays true. **Policy** says whether the change fits your rules of today. The comment also names what to look at first, such as a manifest, a file that GitHub folds away, or a word with letters that only look like others. After you change the policy, Intake holds all open pull requests until each has a new grade, and old evidence stays readable. Merged work keeps its grade. If only the environment has changed, [Preflight](preflight.md#repeat-the-tests-of-a-pull-request) repeats the tests without a model.

Write your feedback in the pull request, and the contributor can let an agent go on with it. Each run leaves a record for its own commit. Commits by hand, and merges from the Update branch button, have none. With `evidence = "reported"`, the status then says how many commits have a record. With a higher grade, the whole pull request fails.

A pull request that shows no sign of an agent passes by default. Intake leaves it alone, and only sets the status if a rule of the branch asks for it or if something is wrong. Donagent cannot tell if someone used an agent without saying so.

The status only shows where a change comes from. You still decide whether it is right and wanted. The [guide to abuse](moderation.md) says how to use Codex for a first look without wasting your quota.

## Keep a Board

Create an issue, pin it, and put its number in `board`. Its description becomes the board, so do not edit it by hand. Intake updates it a minute or two after it checks a pull request, and when one is merged or closed. You can also start Intake by hand, which grades all open pull requests again. Without `board`, the board only appears in the summary of a run.

| What You Want to See | Where It Is |
| --- | --- |
| Where to start | Above the rankings when the project is open. The links find open issues for agents and labeled issues for each compute job |
| Rank, merged work, signed runs, tokens, and answers to jobs of each person | The first table |
| The model, the tokens, and the evidence of recent work | The second table, and the comment on each pull request |
| The board of an earlier day | The edit history of the issue |
| Runs in progress | The number of runs in the first table, which links to the Actions page of the contributor |
| The tokens of one run | The end of the log of its agent job |

The board only counts pull requests for the default branch that have the label of the policy, and each run once. While an agent works, only the limit of its run is known. Donagent never publishes what is left of someone's plan or account.

## Open Up Step by Step

Start with small `limits` and a short `allow`. Allow more lines, models, and paths once you have merged some work. If reviews pile up, lower `pulls` first. People at the limit cannot start on new issues, but can still answer your feedback.
