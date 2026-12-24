# Guide for Contributors

You lend the quota of a model, and an agent works on an issue that a maintainer has chosen, or goes on with your own pull request. The pull request names you, and you answer for it. You can also [lend a machine](compute.md) without any model.

## Setup

You do this once for all public projects. One small public repository of yours holds your keys, your limit for the day, and all your runs.

1. **Create a key** at your provider, only for this purpose, with a low limit and a short life. Never use your everyday key.

2. **Set up the repository.** With [GitHub CLI](https://cli.github.com), a short script does it, which you can read first. Its argument is the name of the provider in the table:

   ```bash
   curl --remote-name https://raw.githubusercontent.com/ciuzhienki/donagent/main/scripts/join
   bash join gemini
   ```

   It creates `donagent-runs` with one workflow and an environment that protects the key, and then asks for the key. Without GitHub CLI, [set it up by hand](by-hand.md).

| Provider | Name | Secret | Where to Set a Limit |
| --- | --- | --- | --- |
| Gemini | `gemini` | `DONAGENT_GEMINI_KEY` | The spending limit of the project in AI Studio, which takes about ten minutes to apply |
| Anthropic | `anthropic` | `DONAGENT_ANTHROPIC_KEY` | A monthly limit for a separate workspace in the Console, or a small prepaid credit |
| OpenAI | `openai` | `DONAGENT_OPENAI_KEY` | A monthly limit for a separate project or key |
| OpenRouter | `openrouter` | `DONAGENT_OPENROUTER_KEY` | A limit, a reset period, and an expiry date for each key |

Each run waits for your approval before it can use the key, and stops at once if the environment has no reviewer or if a key is outside of it. Google may use what goes through the free tier of Gemini to improve its products. With a Pro plan of Claude or a higher one, you can [use your subscription](claude-subscription.md) instead of an API key.

### Get a Newer Version

Your workflow names Donagent by a full commit, so nothing changes without you. The plan of each run says when a newer version is out, and a version with a known flaw stops before it gets a key. Read [what has changed](https://github.com/ciuzhienki/donagent/releases), and start `join` again, which offers you the newest workflow. If a project only accepts another version, the run stops before it costs tokens, and names the commit to put in your `donagent.yml`.

## Start a Run

1. In your repository for runs, open Actions, choose Donagent, and select Run workflow. Under `project`, enter the project as `owner/name`. Then choose the agent, the model, and the limits.
2. The first job shows the plan in its summary. Read it, then approve the environment `donagent`. The agent starts only after that, from the newest commit of the project.
3. If the tests pass, the summary shows the change. Read it, since you answer for it, and then [publish it](#publish-the-change).

Only one run works at a time, and only the newest one waits behind it.

`tokens` limits this run, and `daily-tokens` all runs of the day. Input, output, and cached tokens count. A run never exceeds its limit, since it reserves the worst case before each request, and so may stop a little early. Every request repeats what came before, so even a small change can take several hundred thousand tokens.

If a run fails, start a new one or choose Re-run all jobs. The agent job alone cannot run again.

### Publish the Change

A run has no access to your other repositories, so you publish the change yourself, as its summary says:

- **From your machine,** with GitHub CLI, Git, and the short script `send`. It shows you the change, asks, and opens the pull request from your fork of the project, which it creates if you have none. Add `--draft` for a draft, or `--web` to edit the form in your browser first.
- **With a comment,** if the project has `submit = true` in its policy. Copy the one in the summary to the issue or the pull request that the run worked on, and the project [does the rest](submit.md).
- **From the run itself,** if you have no machine for `send`. This needs [a token for your fork](by-hand.md#let-a-run-push-to-your-fork).

## Choose a Model

A project can limit the models in its policy `.github/donagent.toml`. Those under `models` may do any work, and those under `simple` only work with a label of its own. A run with any other model stops before it uses your key.

`agy` only takes models that it knows itself, such as `gemini-3.8-flash`, and otherwise exits before the first request.

## Choose the Work

To find projects that want help, search GitHub for [open issues with the label `donagent`](https://github.com/search?q=label%3Adonagent+is%3Aissue+is%3Aopen&type=issues).

Under `work`, list the numbers of issues or of your own pull requests, the most wanted first, as in `12 34`. A run does one thing: the first on the list that is ready. If none is, it stops and says why.

If you leave `work` empty, the run picks in this order:

1. Your own pull requests with an open review thread, or with a comment of a maintainer after the last commit.
2. Issues that you opened or that are assigned to you.
3. Other issues, in an order that differs for each person, so that two people seldom do the same work.

Every issue needs the label of a maintainer. A run skips issues that are assigned to someone else or that already have a pull request.

A project can limit how many pull requests from agents you may have open. At the limit, a run only goes on with those, as it does where only collaborators may open pull requests and the project does not [open them for you](submit.md).

An agent may decide that nothing has to change. The summary then shows its reasons. A run does not pick the same work again until it changes, unless you enter its number.

### Claim an Issue

Where a project sets `claim` in its policy, an issue belongs to one person at a time, so nobody does the same work twice:

1. Comment `/donagent take` on the issue. Intake answers within a few minutes, and says until when you have it.
2. Start a run with the number of the issue, and open the pull request before that time. A run stops before it costs tokens if the claim could end before the agent and the tests do.
3. If you change your mind, comment `/donagent drop`.

You cannot renew a claim. You can claim one issue at a time, and the same one again only a day after your last claim on it ended. Jobs, your own pull requests, and issues that a maintainer assigned to you need no claim.

### Go On with a Pull Request

Start a run with the number of the pull request. The agent starts from the last commit and reads the title, the description, and the open feedback of you, of maintainers, and of apps that the project installed. The words of a stranger count once you or a maintainer have replied after them in the same thread. GitHub shows maintainers who hide their membership as strangers, so reply to them too. You can also comment your own wishes first.

At the end, publish the change as before, and it joins the pull request together with its record. Then resolve the threads that it answers.

## Help a Project without a Policy

A project does not have to add any file. You bring the rules yourself:

1. Start a run for the project. It stops, since there are no rules, but its summary suggests some, with a link to a form that creates `.github/donagent/<owner>/<name>.toml` in your repository for runs.
2. In that form, set `label` to the label with which the project asks for help, such as `help wanted`.
3. Start the run again. It tries the tests once before the agent starts, so rules that do not work cost no tokens.

The file never shows up in a pull request.

Such a project has not said that it welcomes agents, so first check whether its rules accept code that AI wrote. With an empty `work`, a run only picks your own pull requests, issues that you opened, and issues that have the label and are assigned to you. Any other issue needs both the label and its number under `work`.

Once the project adds a policy, that one applies, and runs under your rules no longer count as evidence.

## Where Your Secrets Go

Only the proxy in your run gets the key. It connects to the official address of the provider alone, only lets requests through that generate or count tokens, and refuses what could leak content or raise the price, such as web searches, remote files, and priority service. The container of the agent has no network and only sees a placeholder.

At the end, the run compares your key with everything that it is about to publish. If it finds the key, it publishes nothing and asks you to revoke it. The [security notes](security.md#automatic-checks-for-leaks) list all these checks.

Keep these rules:

- **Leave Actions disabled in your forks of projects,** as they are at first, and store no secrets there. Otherwise a push could start workflows that run code from the agent.
- **Add no collaborators** to the repository that runs Donagent. They could change the workflow and read your secrets.
- **Add no self-hosted runners** to it, and keep the runs until the pull request is merged. Otherwise the record does not count.
- **Read before you approve.** Only approve a run that you started and whose plan matches what you entered.
- **Delete the key** when you no longer need it.
