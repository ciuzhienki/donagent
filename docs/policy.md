# Guide to the Policy

The file `.github/donagent.toml` says what your project accepts from agents. It only needs an environment:

```toml
[environment]
image = "rust:1.100.1-trixie@sha256:<digest>"
setup = "cargo fetch --locked"
test = "cargo test --locked --offline"

[environment.variables]
CARGO_HOME = "/home/agent/.cargo"
```

All other settings have defaults, so you only write down what you want to change. Workflows read the file from the default branch, so a pull request cannot change its own rules. [Preflight](preflight.md#try-a-policy) tries the policy, and says in plain words what it means for your files. The [policy of this repository](../.github/donagent.toml) is a longer example.

## Which Work Is Open

| Setting | Meaning | Default |
| --- | --- | --- |
| `open` | Whether to take work from agents | `true` |
| `require_label` | Require a maintainer to label ordinary issues before contributors can start | `true` |
| `label` | Marks pull requests with agent records. Also opens issues to agents when `require_label` is true | `donagent` |
| `claim` | How many hours an issue belongs to the person who claims it, up to 168. It has to be at least one hour longer than twice the `minutes` of `limits` | No claims |
| `simple` | Weaker `models`, and the `label` of the only work that they may do | None |
| `jobs` | Work for [machines instead of agents](compute.md#offer-a-job) | None |

Set `require_label = false` above the first table to let contributors start on open issues without a maintainer's approval. Update the workflows first, including the form in each repository for runs. Older versions reject unknown settings. Claims and assignments still apply. Skip the contribution board and issues labeled for compute jobs. Those jobs still require a maintainer's label.

## Who May Do It

| Setting | Meaning | Default |
| --- | --- | --- |
| `models` | The models that may do any work. A final `*` stands for any ending and a final `+` sets a minimum version | All |
| `efforts` | The exact effort levels for model work and advice. Choose from `high`, `medium`, and `low`. An empty list is invalid | `["high"]` |
| `providers` | The APIs that may serve the models: `gemini`, `anthropic`, `claude-subscription`, `openai`, and `openrouter` | All |
| `machines` | [Known machines](compute.md#add-a-known-machine), whose answers a job can accept | None |

For example, `models = ["claude-opus-5-6+"]` accepts Opus 5.6, 5.10 and 6. It excludes 5.5, Sonnet, other variants and names such as `latest`. A rule like `gpt-6.3-astra+` keeps the same ending. Use one or two numeric parts of up to three digits each. The contributor still chooses an actual model. A higher version carries no guarantee of better results. An empty list allows all models. Remove `[simple]` if you want no exceptions for easy work.

Update both the workflow that plans work and the one that checks evidence before relying on minimum versions. An older workflow may need an exact name alongside a minimum. See [Duty](duty.md) for review models and [automation](automation.md) for merge settings.

Set `efforts = ["medium", "high"]` above the first table to allow those two levels. Selecting one level never enables any other level. The form defaults to `high`. The same rule covers simple work, revisions, and reviews. Jobs without models have no effort level.

Upgrade the planning and grading workflows before adding the field. Older versions reject unknown settings. Omit the field for the new default of high alone. Submit and Intake check the level again under the current rules. A run with an older workflow may already have spent quota by then.

The proxy fills a missing effort field on a paid request and rejects a conflicting setting. It cannot translate a numeric thinking budget into a named level. An incompatible agent or provider may refuse the call. In the evidence, `planned only` marks older records with just the launch option. The word `requested` indicates that the proxy also recorded the setting. Neither measures the provider's internal computation.

## What It May Change

| Setting | Meaning | Default |
| --- | --- | --- |
| `allow` | The only paths that agents may change | All but the closed files below |
| `deny` | Paths that agents may not change, even if `allow` has them | None |
| `limits` | The most `files` and `lines` of a change, the most `minutes` for the agent and for the tests, and the most open `pulls` from agents for each person | 10, 400, 30, and 3 |

These patterns work like `.gitignore`. A star stands for any text in one name, and other wildcards have no meaning. A slash at the end means a directory. A pattern with no other slash matches at any depth, and a slash at the start means the root. Case does not matter.

Some files have power over people and programs that never look at them, so `allow = ["src/"]` does not open them:

| Closed Files | How to Open Them |
| --- | --- |
| `.github/`, `.gitattributes`, `.gitmodules`, and `CODEOWNERS` | Not at all |
| Other hidden files, those that instruct agents, such as `AGENTS.md`, and `buildSrc/` of Gradle | With their own name, as in `allow = ["src/", ".npmrc"]` |
| [Files that others build with](../src/build-files), such as manifests, lock files, `Makefile`, and `Dockerfile` | With their own name, as in `allow = ["src/", "package.json"]` |

A short `allow` is safer than a long `deny`, since it also closes files that do not exist yet. If an agent changes a closed file anyway, the run leaves that out, tests the rest, and names the file in the pull request.

## What Has to Be Proven

| Setting | Meaning | Default |
| --- | --- | --- |
| `evidence` | The least [grade](../README.md#background) for the pull request of an agent: `reported`, `recorded`, or `attested`. A private project needs `recorded`, since GitHub signs nothing there | `attested` |
| `ordinary` | Whether pull requests without a record may pass. With `false`, none do, not even yours or those of Dependabot | `true` |
| `workflows` | Commits of Donagent whose records count, besides the one of your workflows and the releases before it. One that was withdrawn never counts | None |

A pull request counts as the work of an agent if it has a record, the label of the policy, or a branch that starts with `donagent/`.

Contributors may use the version of your workflows or an older release, but not a newer one. So [keep yours up to date](setup.md#update-or-remove-donagent). An older version also stops at a setting that it does not know, so contributors have to update after you add one.

## What the Workflows Do

These settings do nothing without the workflow beside them.

| Setting | Meaning | Default |
| --- | --- | --- |
| `submit` | Whether `submit.yml` opens the pull requests for runs, once contributors ask in a comment | `false` |
| `text` | Whether `intake.yml` checks the text of all issues and pull requests, also those that people write without an agent | `false` |
| `tests` | Paths of tests. The comment of `intake.yml` then shows [what a change does to them](preflight.md#check-the-tests-of-a-change) | None |
| `board` | The number of the issue that `intake.yml` keeps as the board | None |
| `duty` | What the [duty agent](duty.md) may do besides listing facts | Nothing |

If `text` is `true`, the result for a pull request shows among its checks, and the author of an issue gets a comment, which changes once the text is right. Pull requests from bots are exempt.

## How to Test

| Setting in `environment` | Meaning | Default |
| --- | --- | --- |
| `image` | The container image with its digest, which the page of the image on Docker Hub shows | Required |
| `submodules` | Whether a run also gets the files of the submodules, from public addresses and without LFS. Agents can read but not change them | `false` |
| `setup` | A command with network access. It runs before the change is there. Like `test`, it finds a Git repository of one commit, without tags or a remote | None |
| `test` | A command without network access, for the agent and for the final test | Required |
| `variables` | Variables for both commands | None |

The setup guide says what to do [if the tests fail](setup.md#if-the-tests-fail).
