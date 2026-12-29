# Set Up Donagent in Your Project

To see the result first, look at [`donagent-trial`](https://github.com/ciuzhienki/donagent-trial), the smallest project with a policy, Intake, Submit, and Preflight.

This guide takes a project from nothing to its first contribution. You work on the pages of GitHub, and install nothing. Each step works without the later ones, so stop where you like.

## Before You Start

- **Your project should be public.** GitHub signs records only for public repositories, and contributors cannot read a private one from their own account. In a private project, only people who can write to it can use Donagent, from the form of [step 5](#5-choose-what-else-you-want).
- **Choose a version.** Open the newest [release of Donagent](https://github.com/ciuzhienki/donagent/releases). It lists a line for each workflow, with a full commit of 40 characters. Write that commit wherever this guide says `<commit>`. A tag or a branch in its place could change without you.
- **Decide how much you want.** Without any file of yours, contributors can still help, as they [bring the rules](contributors.md#help-a-project-without-a-policy). Steps 1 and 2 give you rules of your own, and step 3 has the evidence checked. The [guide for maintainers](maintainers.md#decide-how-much-to-add) compares all choices.

## 1. Write the Policy

The policy `.github/donagent.toml` says how to test your project and what to accept. [Preflight](preflight.md) writes the first version from your files, and tries it. That needs no key and no model, and changes nothing in your project:

1. Fork [Donagent](https://github.com/ciuzhienki/donagent), and enable the workflows under Actions in the fork.
2. Open Actions → Preflight → Run workflow, and enter your project as `owner/name`.
3. Open the summary of the run. It shows the policy, and says if your tests pass with it. A link leads to a form of GitHub that holds the new file. Change what does not fit, and commit it.

Preflight knows [many languages](preflight.md#get-a-first-policy). For any other, write the file yourself, and let Preflight try it afterwards:

```toml
allow = ["src/", "test/", "docs/", "README.md"]

[environment]
image = "node:lts@sha256:<digest>"
setup = "npm ci"
test = "npm test"
```

Agents may change only what `allow` lists. The page of an image on Docker Hub shows its digest. The [guide to the policy](policy.md) lists all other settings and their defaults.

### If the Tests Fail

- **No network.** Only `setup` has it. Download there what the tests need, and leave out tests that connect to the internet, as in `pytest --deselect tests/test_online.py`.
- **A build comes first.** Put it into `test`, as in `npm run build && npm test`, since `setup` runs before the change is there.
- **Few places to write.** Commands can only write to the project, to the home directory, and to `/tmp`, and only the first two last until the test.
- **Files left behind.** What `setup` leaves in the project has to be in `.gitignore`, or it becomes part of each change.
- **Missing files.** A run gets submodules only with `submodules = true`, and nothing that is not in the repository.

## 2. Offer Your First Issue

1. Create the label `donagent` under Issues → Labels. Intake uses it on pull requests.
2. Write a small issue that says what is wrong and how to see that it is fixed.
3. To accept work on ordinary issues without approving each one, put `require_label = false` above `[environment]`. With the default policy you must read the issue before adding the label.

Contributors can start now. Point them to the [guide for contributors](contributors.md), for example from your `CONTRIBUTING.md`.

## 3. Check the Evidence

Add one of two files, and then [let pull requests start it](#let-pull-requests-start-it). Both judge each pull request by your policy, and neither runs its code.

| File | What You Get | What It May Do |
| --- | --- | --- |
| `evidence.yml` | A check that passes or fails | Only read |
| `intake.yml` | Also a comment with the evidence, claims, new grades when the policy changes, a way to block people, and the board | Write comments, labels, and statuses, and close what blocked people open |

### Only Read

Create `.github/workflows/evidence.yml`:

```yaml
name: Evidence
on:
  pull_request_target:
    types: [opened, reopened, edited, synchronize]
  merge_group:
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

The check has the name `evidence / check`, and its summary shows the evidence. To enforce it, require it in the rules of the default branch. A merge queue then asks for it once more, which is all that `merge_group` is for. Nothing starts it again after you change the policy, so do that yourself on the page of its run before you merge. After a change of the version, close the pull request and open it again.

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
  merge_group:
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

Write the name of your default branch under `push`. This trigger grades the open pull requests again when you change the policy or the version, so do not leave it out. Keep the name `intake.yml`, by which Donagent finds the version that counts.

Leave out `issue_comment` if you use no claims and Codex should not block anyone. Leave out `issues` if you do not check the text of issues and do not want to block people there.

Then start Intake once by hand under Actions. If it succeeds, the policy is valid, and the summary shows an empty board. To keep the board in an issue, create one and write its number in the policy, as in `board = 12`. To let people [claim issues](maintainers.md#let-people-claim-issues), add `claim = 3`.

To enforce the evidence, require the check `donagent/evidence` in the rules of the default branch. Do this last, once you have seen it on the pull request of an agent. Then start Intake by hand once more, since other pull requests only get this status while a rule asks for it. If you had `evidence.yml` before, stop requiring its check, and delete the file.

### Let Pull Requests Start It

In public projects, GitHub [blocks the trigger](https://docs.github.com/en/actions/reference/security/securely-using-pull_request_target#default-policy-for-pull_request_target) `pull_request_target`, since many workflows use it to run code of strangers beside their secrets. Donagent only reads that code, and needs the trigger to judge a pull request by the rules of your default branch instead of its own. So an administrator has to allow it for this one file, with a policy of GitHub Actions:

1. Open Settings → Actions → Policies, and create an active policy.
2. Target only the workflow `.github/workflows/intake.yml` or `evidence.yml`.
3. Restrict the events to those that the file has under `on`.

With [GitHub CLI](https://cli.github.com), one command does this for both files:

```sh
gh api --method POST repos/<owner>/<name>/actions/policies --input - <<'END'
{
  "name": "Donagent",
  "enforcement": "active",
  "conditions": {"workflow_path": {"include": [".github/workflows/evidence.yml", ".github/workflows/intake.yml"], "exclude": []}},
  "rules": [{"type": "restrict_action_events", "parameters": {
    "allowed_events": ["issue_comment", "issues", "merge_group", "pull_request_target", "push", "workflow_dispatch"]
  }}]
}
END
```

If you would rather not allow the trigger, replace it in `intake.yml` with a `schedule`, which grades all open pull requests at the times that you choose.

## 4. Open Pull Requests for Contributors

This step lets a workflow push to your project, so read [what that means](submit.md#set-up-a-project) first. The same page has the file `submit.yml` and the setting of GitHub that it needs.

## 5. Choose What Else You Want

- **A form in your own project.** Copy [`donagent.yml`](../.github/workflows/donagent.yml), and people can start runs from a fork of your project, without another repository for their runs.
- **A duty agent.** [`duty.yml`](duty.md#set-it-up) lists open work for you, and can only read.
- **Work for machines.** [Jobs](compute.md) need computing time and no model.

## If Something Fails

| What You See | What to Do |
| --- | --- |
| The workflow does not start, and GitHub says that it cannot find `ciuzhienki/donagent` | Check the commit. If your organization limits Actions, allow `ciuzhienki/donagent` |
| GitHub says that a nested job asks for a permission | Copy the `permissions` of the example completely |
| `unknown field` | Your commit of Donagent is older than that setting, so use a newer one |
| A run says that the project accepts only another commit | The contributor has a newer version than you, so update yours, or let them write your commit in a copy of their `donagent.yml` |
| A pull request starts nothing, or only a run with a startup failure | [Allow the trigger](#let-pull-requests-start-it), and then start Intake by hand |
| Preflight fails, or the tests fail before an agent changed anything | See [above](#if-the-tests-fail) |

## Update or Remove Donagent

**To update,** write the new commit in all your workflows at once. Preflight says when there is one. Intake then grades the open pull requests again. A version also accepts the records of the releases before it, unless they were withdrawn, so work that began earlier still counts. To let Dependabot propose the updates, create `.github/dependabot.yml`:

```yaml
version: 2
updates:
  - package-ecosystem: github-actions
    directory: /
    schedule:
      interval: weekly
    groups:
      donagent:
        patterns: ["ciuzhienki/donagent/*"]
```

**To remove it,** follow the [README](../README.md#footprint-in-a-project).
