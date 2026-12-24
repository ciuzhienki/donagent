# Guide for Contributors

Start with an issue that asks for help, or a pull request of yours that needs another change. You decide whether to spend your quota and whether to publish. You answer for what you send.

## Setup

Try the form first. In an empty directory, download [`join`](../scripts/join), read it, and replace the example link with yours. On Windows, use Git Bash.

```bash
curl --fail --remote-name https://raw.githubusercontent.com/ciuzhienki/donagent/main/scripts/join
```

```bash
bash join --dry-run https://github.com/owner/name/issues/12
```

This preview stays offline. It needs no account or key. It cannot tell whether the project will take the work.

| What You Lend | What to Enter | What You Need |
| --- | --- | --- |
| A model | A provider and a [model](#choose-a-model) the project allows | A separate key with a low spending limit and a short life, or a [Claude subscription](claude-subscription.md) |
| [Computing time](compute.md) on GitHub | `6`, the job name, and an empty branch | An issue with the label of a job that has `run` |
| [An answer](compute.md#compute-an-answer) you have already computed | `6`, the job name, and the branch | A fork with your answer and a job that allows its source |

For a real run, install [GitHub CLI](https://cli.github.com) and sign in with `gh auth login`. Without it, [set up by hand](by-hand.md). Check how you will [publish](#publish-the-change) before spending tokens.

## Start a Run

1. **Choose the work.** Check any required label, your [claim](#claim-an-issue), and the rules in `.github/donagent.toml`. Read the [project guides](#help-a-project-without-a-policy) if there are no rules.
2. **Request a plan.** Repeat the command without `--dry-run`. A short name works too, as in `bash join owner/name#12`. Check the public choices before you confirm. Decline to leave everything as it was.
3. **On first use**, `join` creates `donagent-runs` in your account with a workflow and a protected environment. Only enter a key at the secret prompt of GitHub CLI. Never put it in a form, issue, or command. The next run uses the saved key.
4. **Check the plan in Actions.** Follow the link that `join` prints. Check the project, task, commands, limits, and how to publish. Approve the `donagent` environment only for your own run if the plan fits. Otherwise cancel it.
5. **Read the change.** If the tests pass, the summary tells you how to publish. If it shows only part of the patch, read the full file in the artifact it names.

To set up alone, run `bash join gemini` with your provider, or `bash join compute` without a model key. A second argument names another public repository of yours. Keep forks separate. You can also use Actions → Donagent → Run workflow. Enter `owner/name` under `project` and `12` under `work` for the same issue.

### Publish the Change

Follow the instructions of **your run**. The [form](../.github/workflows/donagent.yml) pins a version of the workflow. If you have an older copy, run `join` again and accept the updated form after reading it. An older workflow may reject `require_label`.

| The Summary Shows | What to Do | What Happens |
| --- | --- | --- |
| `/donagent submit` | Copy the whole comment to the issue or pull request | A project with `submit = true` [checks the run and publishes](submit.md) for you |
| A command with `send` | Read the script, download it as shown, and run `bash send RUN_LINK --dry-run` | GitHub CLI and Git fetch and check the change. You see the author, files, text, and destination. Nothing is pushed |
| A branch of your fork | Follow the link to open a pull request | You need a [token for the fork](by-hand.md#let-a-run-push-to-your-fork) and a second approval before the push |

To publish with `send`, repeat the command without `--dry-run` and confirm. It can create a fork and open a pull request or add a commit to your open pull request. Use `--draft` for a draft or `--web` to edit the form. If the branch changed, start a new run. If only the last job failed, you can retry that job within a week without spending tokens again.

### Get a Newer Version

Read [what changed](https://github.com/ciuzhienki/donagent/releases). Run `join` again and accept the replacement of the workflow. If a project requires another version, the plan stops before it costs tokens and names the commit to put in `donagent.yml`. Check that version before you use it.

## Choose a Model

Look for `models` in the policy. Those under `simple` need their own label. The agent must also know the model. With OpenRouter, `join` chooses Codex CLI. Use the form to choose Claude Code instead.

| Provider for `join` | Agent | Secret in the Environment |
| --- | --- | --- |
| `gemini` | `agy` | `DONAGENT_GEMINI_KEY` |
| `anthropic` | `claude` | `DONAGENT_ANTHROPIC_KEY` |
| `claude-subscription` | `claude` | `DONAGENT_CLAUDE_TOKEN` |
| `openai` | `codex` | `DONAGENT_OPENAI_KEY` |
| `openrouter` | `codex` or `claude` | `DONAGENT_OPENROUTER_KEY` |

`tokens` limits one run and `daily-tokens` all runs in the repository that day in UTC. Input, output, and cached tokens count. Requests repeat earlier text, so even a small change can take several hundred thousand tokens. A run stops before a request that could pass the limit and loses unfinished work. Set a spending limit at the provider too. Google may use data from the free tier of Gemini to improve its products.

## Choose the Work

You can [claim an open issue](#claim-an-issue) directly in this project. Skip the board and compute jobs. Other projects may require a label such as `donagent` first. In the form you can list numbers in order, as in `12 34`. The run takes the first that is ready or says why none is. Use links directly in the form only where it offers them.

Leave `work` empty to try your pull requests with feedback first, then issues of yours, then other issues. By default a run skips issues without the right label, those assigned to someone else, and those with an open solution. Naming an issue can let you offer an alternative if you meet the other rules. If your own pull request is open, continue it. A limit on open pull requests can leave only your own for further work. If an agent finds nothing to change, enter the number to try again before the work changes.

### Claim an Issue

Where the project sets `claim`, comment `/donagent take` and wait for Intake to tell you when your claim ends. If the reply shows a `bash join --dry-run` command, it already has your issue link. [Get the script](#setup), preview the work, and request a plan without `--dry-run`. Open the pull request before the claim ends.

Give the issue back with `/donagent drop`. You can hold one claim at a time and claim the same issue again after a day. Jobs, your pull requests, and issues a maintainer assigned to you need no claim.

### Review a Pull Request

With the current `join`, a full pull request link defaults to a [read-only review](duty.md). Check that `bash join --help` lists `--review` before using it. The default is `high`. Give `--effort medium` or `--effort low` before the link only if the project lists that level in [its policy](policy.md).

### Go On with a Pull Request

Give `join` the link of your pull request, as in `bash join --revise https://github.com/owner/name/pull/15`. If Submit opened it for you, look for that command in its reply. The agent reads the last commit, title, description, and open feedback from you, maintainers, and installed apps. Reply in the same thread to include feedback from a stranger or a maintainer whose membership is hidden. Publish as before and resolve the threads you answered.

## Help a Project without a Policy

Check that the project welcomes help from agents. Choose an issue you opened or one with a label such as `help wanted` or `good first issue`. Read the instructions for the agent yourself. A maintainer may never have seen them.

Keep your own policy in `.github/donagent/owner/name.toml` in your repository for runs. Older versions require this file or rules in your fork. Where the plan suggests rules, follow its link to adjust them. Check which tests it can try before the agent starts. Your own `label` replaces the usual ones. Once the project adds a policy, only that one counts.

## Where Your Secrets Go

Use a public repository for runs that only you control. Keep Actions off in forks of projects and leave secrets out of them. Add no collaborators or runners of your own. Keep the runs until the pull request is merged.

Only the proxy calls the provider with the key. The container sees a placeholder. The run [checks for leaks](security.md#automatic-checks-for-leaks) before it publishes. Revoke the key if the check fails, and delete it when you no longer need it.
