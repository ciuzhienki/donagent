# Set Up Donagent in Your Project

To see the result first, look at [`donagent-trial`](https://github.com/ciuzhienki/donagent-trial), the smallest project with a policy, Intake, Submit, and Preflight.

This guide takes a project from nothing to its first contribution. You work on the pages of GitHub, and install nothing. Each step works without the later ones, so stop where you like.

## Before You Start

- **Your project should be public.** GitHub signs records only for public repositories, and contributors cannot read a private one from their own account. In a private project, only people who can write to it can use Donagent, from the form of [step 5](#5-choose-what-else-you-want).
- **Choose a version.** Open the [tags of Donagent](https://github.com/ciuzhienki/donagent/tags), take the newest `runs-` tag, and copy its full commit, which has 40 characters. Write it wherever this guide says `<commit>`. A tag or a branch in its place could change without you.

| You Want | Steps |
| --- | --- |
| Help from agents, without any file | None. Contributors [bring the rules](contributors.md#help-a-project-without-a-policy) |
| Your own rules | 1 and 2 |
| Checked evidence, and nothing that can write | 1, 2, and the [first half of 3](#only-read) |
| Also claims, comments, and a board | 1 to 3 |
| Pull requests without forks | 1 to 4 |

## 1. Write the Policy

Create `.github/donagent.toml` on the default branch. It says how to test your project:

```toml
label = "donagent"
evidence = "attested"
claim = 3
allow = ["src/", "test/", "docs/", "README.md"]

[limits]
files = 10
lines = 400
minutes = 30
pulls = 2

[environment]
image = "node:24-bookworm@sha256:<digest>"
setup = "npm ci"
test = "npm test"
```

Agents may change only what `allow` lists. It needs the version `runs-9` or a newer one. Leave out `claim` without Intake, which hands out the claims. The `image` needs its digest, which the page of the image on Docker Hub shows. These commands are a start for other languages:

| Language | `setup`, with Network | `test`, without Network |
| --- | --- | --- |
| JavaScript | `npm ci` | `npm test` |
| Python | `python -m venv "$HOME/venv" && "$HOME/venv/bin/pip" install -r requirements.txt pytest` | `"$HOME/venv/bin/python" -m pytest` |
| Rust | `cargo fetch --locked` | `cargo test --locked --offline` |

For Rust, also set where Cargo may write:

```toml
[environment.variables]
CARGO_HOME = "/home/agent/.cargo"
```

Commands can only write to the project, to the home directory, and to `/tmp`, and only the first two last until the test. What `setup` leaves in the project has to be in `.gitignore`, or it becomes part of the change. The [guide for maintainers](maintainers.md#write-the-policy) lists all settings.

### Try It without an Agent

Before you offer any work, let [Preflight](preflight.md) try the policy. It needs no key and no model:

1. Fork [Donagent](https://github.com/ciuzhienki/donagent), and enable the workflows under Actions in the fork.
2. Open Actions → Preflight → Run workflow, and enter your project as `owner/name`.
3. If the run succeeds, the policy, the image, the setup, and the tests work. If not, its log says which one to fix.

## 2. Offer Your First Issue

1. Create the label `donagent` under Issues → Labels.
2. Write a small issue that says what is wrong and how to see that it is fixed.
3. Read it once more, then add the label. The agent gets exactly this text.

Contributors can start now. Point them to the [guide for contributors](contributors.md), for example from your `CONTRIBUTING.md`.

## 3. Check the Evidence

Add one of two files. Both judge each pull request by your policy, and neither runs its code.

| File | What You Get | What It May Do |
| --- | --- | --- |
| `evidence.yml` | A check that passes or fails | Only read |
| `intake.yml` | Also a comment with the evidence, claims, new grades when the policy changes, a way to block people, and the board | Write comments, labels, and statuses, and close what blocked people open |

### Only Read

This needs the version `runs-9` or a newer one. Create `.github/workflows/evidence.yml`:

```yaml
name: Evidence
on:
  pull_request_target:
    types: [opened, reopened, edited, synchronize]
permissions: {}
jobs:
  evidence:
    permissions:
      contents: read
      pull-requests: read
      actions: read
      attestations: read
    uses: ciuzhienki/donagent/.github/workflows/evidence.yml@<commit>
```

The check has the name `evidence / check`, and its summary shows the evidence. To enforce it, require it in the rules of the default branch. Nothing starts it again after you change the policy, so do that yourself on the page of its run before you merge. After a change of the version, close the pull request and open it again.

### Add Intake

Create `.github/workflows/intake.yml`:

```yaml
name: Intake
on:
  issues:
    types: [opened, reopened, edited, labeled]
  pull_request_target:
    types: [opened, reopened, edited, synchronize, closed, labeled]
  issue_comment:
    types: [created, edited]
  push:
    branches: [main]
  workflow_dispatch:
permissions: {}
jobs:
  intake:
    permissions:
      contents: read
      issues: write
      pull-requests: write
      actions: read
      attestations: read
      statuses: write
    uses: ciuzhienki/donagent/.github/workflows/intake.yml@<commit>
```

Write the name of your default branch under `push`. When you change the policy or the version, this trigger grades all open pull requests again. After any other push, it only grades those whose tests [Preflight](preflight.md) repeated, as they ran with the older files of the branch. So do not leave it out, and keep the name `intake.yml`, by which Donagent finds the version that counts.

Leave out `issue_comment` if you use no claims and Codex should not block anyone. Leave out `issues` if you do not check the text of issues and do not want to block people there.

Then start Intake once by hand under Actions. If it succeeds, the policy is valid, and the summary shows an empty board. To keep the board in an issue, create one and write its number in the policy, as in `board = 12`.

To enforce the evidence, require the check `donagent/evidence` in the rules of the default branch. Do this last, once you have seen it on the pull request of an agent. Then start Intake by hand once more, since other pull requests only get this status while a rule asks for it. If you had `evidence.yml` before, stop requiring its check, and delete the file.

## 4. Take Pull Requests without Forks

This step lets a workflow push to your project, so read [what that means](submit.md#set-up-a-project) first. The same page has the file `submit.yml` and the setting of GitHub that it needs.

## 5. Choose What Else You Want

- **A form in your own project.** Copy [`donagent.yml`](../.github/workflows/donagent.yml), and people can start runs from a fork of your project, without a fork of Donagent.
- **A duty agent.** [`duty.yml`](duty.md#set-it-up) lists open work for you, and can only read.
- **Work for machines.** [Jobs](compute.md) need computing time and no model.

## If Something Fails

| What You See | What to Do |
| --- | --- |
| The workflow does not start, and GitHub says that it cannot find `ciuzhienki/donagent` | Check the commit. If your organization limits Actions, allow `ciuzhienki/donagent` |
| GitHub says that a nested job asks for a permission | Copy the `permissions` of the example completely |
| `unknown field` | Your commit of Donagent is older than that setting, so use a newer one |
| A run says that the project accepts only another commit | The contributor writes your commit in their `donagent.yml`, or you add theirs to `workflows` |
| Preflight fails, or the tests fail before an agent changed anything | They need the network, or files outside the project and the home directory. Download those in `setup` |

## Update or Remove Donagent

**To update,** write the new commit in all your workflows at once. In the same commit, add the old one to `workflows` in the policy until the pull requests with its records are merged. Intake then grades the open ones again.

**To remove it,** follow the [README](../README.md#footprint-in-a-project).
