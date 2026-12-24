# Guide for Contributors

You lend the quota of a model, and an agent works on an issue that a maintainer has chosen, or goes on with your own pull request. The pull request names you, and you answer for it. You can also [lend a machine](compute.md) without any model.

## Setup

You do this once. After that, you can help any public project, and you choose it each time you start a run. One small public repository of yours holds your keys, your limit for the day, and all your runs.

1. **Create a key** at your provider, only for this purpose, with a low limit and a short life. Never use your everyday key.

2. **Set up the repository.** With [GitHub CLI](https://cli.github.com), a short script does it, which you can read first. Its argument is the name of the provider in the table:

   ```bash
   curl --remote-name https://raw.githubusercontent.com/ciuzhienki/donagent/main/scripts/join
   bash join gemini
   ```

   It creates `donagent-runs` with one workflow and an environment that protects the key, and then asks for the key. Without GitHub CLI, [set it up by hand](#set-up-by-hand).

3. **Allow the push, if you need a fork.** Skip this step for a project with `submit = true` in its [policy](maintainers.md#write-the-policy), since that one opens the pull request itself. For any other, fork the project, and leave the Actions of the fork disabled. Create a [fine-grained token](https://github.com/settings/personal-access-tokens/new?name=Donagent&expires_in=30&contents=write) for such forks only. The link fills in the permission Contents: Read and write and a short life, so you only choose the forks. A run refuses any other kind of token, since that could write to all your repositories. Add it to the environment `donagent` as `DONAGENT_FORK_TOKEN`. It pushes the change to a new branch of your fork.

| Provider | Name | Secret | Where to Set a Limit |
| --- | --- | --- | --- |
| Gemini | `gemini` | `DONAGENT_GEMINI_KEY` | The spending limit of the project in AI Studio, which takes about ten minutes to apply |
| Anthropic | `anthropic` | `DONAGENT_ANTHROPIC_KEY` | A monthly limit for a separate workspace in the Console, or a small prepaid credit |
| OpenAI | `openai` | `DONAGENT_OPENAI_KEY` | A monthly limit for a separate project or key |
| OpenRouter | `openrouter` | `DONAGENT_OPENROUTER_KEY` | A limit, a reset period, and an expiry date for each key |

Google may use what goes through the free tier of Gemini to improve its products. With a Pro plan of Claude or a higher one, you can [use your subscription](claude-subscription.md) instead of an API key.

### Set Up by Hand

1. Fork [Donagent](https://github.com/ciuzhienki/donagent), which has the workflow, and enable the workflows on the Actions page of the fork. If the project has its own `donagent.yml`, a fork of the project does as well. You can then leave `project` empty, and need no token.
2. Open Settings → Environments and create the environment `donagent`. Make yourself a required reviewer, and allow only the default branch.
3. Add the key as a secret of this environment, under the name in the table.

Each run then waits for your approval before it can use the key. It stops at once if the environment has no reviewer, or if a key is outside of it.

## Start a Run

1. If the project needs a fork, sync yours. Work on an issue starts from the newest commit that your fork and the project share. Without a fork, it starts from the newest commit of the project.
2. In your repository for runs, open Actions, choose Donagent, and select Run workflow. The script `join` also prints a command for this. Under `project`, enter the project as `owner/name`. To go through your fork although the project needs none, or if the fork has another name, enter the name of the fork. Then choose the agent, the model, and the limits.
3. The first job shows the plan in its summary. Read it, then approve the environment `donagent`. The agent starts only after that.
4. If the tests pass and the change goes to another repository, the run waits for a second approval. You can download the change from the page of the run and read it first.
5. Read the change in the summary, since you answer for it. With a fork, the summary also links to the form that opens the pull request.

### Submit a Run without a Fork

If the project opens pull requests itself, the summary shows a comment that starts with `/donagent submit`. Write it on the issue or the pull request that the run worked on, and the project does the rest. The [guide to runs without a fork](submit.md) has the rules.

Only one run works at a time, and only the newest one waits behind it.

`tokens` limits this run, and `daily-tokens` limits all runs of the day for all projects. Input, output, and cached tokens all count. The proxy reserves the worst case before each request, so a run never exceeds its limit and may stop a little early. Every request repeats what came before, so even a small change can take several hundred thousand tokens. Tokens differ in price, so set a limit in money at your provider.

If a run fails, start a new one or choose Re-run all jobs. The agent job alone cannot run again, since only the plan knows what is left of the day.

## Choose a Model

A project can limit the models. Its policy `.github/donagent.toml` lists them, and so does the end of its board. Models under `models` may do any work, while those under `simple` may only do work with a label of its own. A run with any other model stops before it uses your key.

`agy` only takes models that it knows itself, such as `gemini-3.8-flash`, but not `gemini-3.5-flash-lite`. It exits before the first request if it does not know the model.

## Choose the Work

Under `work`, list the numbers of issues or of your own pull requests, the most wanted first, as in `12 34`. A run does one thing: the first on the list that is ready. If none is, it stops and says why.

If you leave `work` empty, the run picks in this order:

1. Your own pull requests with an open review thread, or with a comment of a maintainer after the last commit.
2. Issues that you opened or that are assigned to you.
3. Other issues, in an order that differs for each person, so that two people seldom do the same work.

Every issue needs the label of a maintainer. A run skips issues that are assigned to someone else or that already have a pull request. It also skips work whose branch from an earlier run is still unused, so open the pull request for that branch or delete it.

A project can limit how many pull requests from agents you may have open. At the limit, a run only goes on with those.

An agent may decide that nothing has to change. The summary then shows its reasons. A run does not pick the same work again until it changes, unless you enter its number.

### Claim an Issue

Where a project sets `claim` in its policy, an issue belongs to one person at a time, so that nobody does the same work twice:

1. Comment `/donagent take` on the issue. Intake answers within a few minutes, and says until when you have it.
2. Start a run with the number of the issue, and open the pull request before that time. A run stops before it costs tokens if the claim could end before the agent and the tests do.
3. If you change your mind, comment `/donagent drop`.

You cannot renew a claim. You can claim one issue at a time, and the same one again only a day after your last claim on it ended. Jobs, your own pull requests, and issues that a maintainer assigned to you need no claim.

### Go On with a Pull Request

The agent starts from the last commit and reads the title, the description, and the open feedback. It only gets feedback from you, from maintainers, and from apps that the project installed. The words of a stranger count once you or a maintainer have replied after them in the same thread, and an edit after that needs another reply. GitHub shows maintainers who hide their membership as strangers, so reply to them in the thread. You can also write a comment with your own wishes and then enter the number of the pull request.

If the project opened the pull request for you, [submit the run](submit.md). Otherwise, the change goes to a new branch of your fork. The link in the summary opens a pull request against your original branch. Merge it, and the change joins the original pull request together with its record. Then delete the new branch, and resolve the threads that the change answers.

## Help a Project without a Policy

A project does not have to add any file. You bring the rules yourself:

1. Start a run for the project. It stops, since there are no rules, but its summary suggests some, with a link to a form that creates `.github/donagent/<owner>/<name>.toml` in your repository for runs.
2. In that form, set `label` to the label with which the project asks for help, such as `help wanted`.
3. Start the run again. It tries the tests once before the agent starts, so rules that do not work cost no tokens.

The file never shows up in a pull request.

Such a project has not said that it welcomes agents, so a run is more careful. With an empty `work`, it only picks your own pull requests, issues that you opened, and issues that have the label and are assigned to you. Any other issue needs both the label and its number under `work`. First check in the rules of the project whether it accepts code that AI wrote.

Once the project adds a policy, that one applies, and runs under your rules no longer count as evidence.

## Where Your Secrets Go

Only the proxy in your run gets the key. It connects to the official address of the provider alone, and only lets requests through that generate or count tokens. It refuses what could leak content or raise the price, such as web searches, remote files, and priority service. Images may go along, but not documents and recordings, because even a small file can count for many tokens. The container of the agent has no network and only sees a placeholder.

At the end, the run compares your key with everything that it is about to publish. If it finds the key, it publishes nothing and asks you to revoke it. The [security notes](security.md#automatic-checks-for-leaks) list all these checks.

`DONAGENT_FORK_TOKEN` goes only to the steps that check the access and push the change. Neither runs code from the agent.

Keep these rules:

- **Leave Actions disabled in your forks of projects, and store no secrets there.** A push starts the workflows of a fork, and those would run code that the agent wrote.
- **Add no collaborators** to the repository that runs Donagent. They could change the workflow and read your secrets.
- **Add no self-hosted runners** to it, and keep the runs until the pull request is merged. Otherwise the record does not count.
- **Read before you approve.** Only approve a run that Donagent started and whose plan matches what you entered. A sync of a fork can bring new workflows.
- **Watch the version.** The workflow names Donagent by a full commit. Dependabot can [propose a new one](setup.md#update-or-remove-donagent), so read the difference first. If a project accepts only another commit, the run stops before it costs tokens and tells you which one to put in your `donagent.yml`.
- **Delete the key and the token** when you no longer need them.
