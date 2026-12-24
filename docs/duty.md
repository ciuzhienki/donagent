# Guide to the Duty Agent

The duty agent helps maintainers to keep an eye on open work. It decides nothing. Every ability beyond a list of facts is off until you turn it on.

## What It Can Do

| Ability | How to Turn It On | What It Uses |
| --- | --- | --- |
| List pull requests that change the same files, and work that nobody has touched for a week | Start the workflow with the task `look` | Read access. No model, no key |
| Write a first review of a pull request | `review = true` | Read access, and tokens of your key |
| Propose how to split an issue | `split = true` | Read access, and tokens of your key |
| Post that advice as a comment | `comment = true`, and a job that you add | Write access to comments |

Duty cannot push, merge, approve, close, or label. A separate [merge workflow](automation.md) can act on a signed review that its owner shares. Without the ability to comment, the results only appear in the summary of the run.

## Offer a Review

If the public project has `[duty]` with `review = true`, an eligible contributor can review an open pull request against the default branch. With the current script, use `bash scripts/join --review --effort high https://github.com/owner/project/pull/42` with the actual link. Use `--dry-run` first to preview the form. The personal workflow needs a version of Donagent that includes this feature on its default branch.

You approve the use of your own quota in your own public repository. Personal reviews allow up to 200,000 tokens and 30 minutes. A project asking for more stops the run. Check the revision in the summary before sharing findings. The workflow cannot post advice on your behalf.

A review gets a new home directory and a new session with the base files and patch. It skips project setup. It receives no chat or working directory from the implementation run. Files and the pull request description are still visible. This isolation does not control what a model provider retains.

The [signed review](automation.md) has a separate signing job. The project can restrict all review models with `review_models`. By default the same person may use the same model. To require different models, set the top level `models` to an explicit list for implementation and add, for example, `review_only = ["claude-opus-5-6+"]` under `[duty]`. The review model must fall outside both implementation lists, including `[simple]`. This compares the current rules, without looking up which model wrote each old commit.

## Set It Up

Copy [`duty.yml`](../.github/workflows/duty.yml) to `.github/workflows/`, and replace the path after `uses` with `ciuzhienki/donagent/.github/workflows/advise.yml@<commit>`. For facts alone, you can remove `secrets`. The project needs a [policy](maintainers.md#write-the-policy).

Only people who can write to the project can start the workflow in that project, and it only starts by hand. For a regular list of facts, add a `schedule` of your own that calls `advise.yml` with the task `look`.

## Open More

1. Turn on what you want in `.github/donagent.toml`. These are the defaults:

   ```toml
   [duty]
   review = false
   split = false
   comment = false
   tokens = 200000
   ```

   `tokens` is the most that one piece of advice can use. The policy also limits the `models` and the `providers`.

2. Store a key in the environment `donagent` of the project, under the [names for contributors](contributors.md#choose-a-model). Make yourself a required reviewer there, so that nothing uses the key before you agree. In a public project, the workflow stops without one. With a Claude subscription, the default `keep` is 50. After each response the proxy stops further requests if any limit has 50% or less left. Set a different percentage for one run only if you can spare that quota.

3. To post the advice, also add this job to `duty.yml`. Without it, the setting `comment` does nothing, since the other jobs can only read.

   ```yaml
     comment:
       needs: advise
       if: needs.advise.outputs.comment
       runs-on: ubuntu-24.04
       permissions:
         issues: write
         pull-requests: write
       steps:
         - run: printf '%s' "$ADVICE" | gh issue comment "$NUMBER" --repo "$GITHUB_REPOSITORY" --body-file -
           env:
             GH_TOKEN: ${{ github.token }}
             ADVICE: ${{ needs.advise.outputs.comment }}
             NUMBER: ${{ inputs.number }}
   ```

## What to Keep in Mind

- **Advice can be wrong or misled.** The agent reads text and code of strangers, which can try to steer it. A review that finds nothing does not mean that a change is safe.
- **The agent is locked in** like that of a contributor. It has no network and never sees the key. It starts from the files of your project, and gets the change as a patch.
- **Its words are cleaned.** Mentions, links, and hidden text are taken out, and the run compares them with your key before it shows them.
