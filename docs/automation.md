# Review and Merge

A project can ask for a review without access to anyone's model account. Intake and Submit post the request on the pull request. You choose whether to spend your quota. A public comment by itself can never approve a merge.

## Give a Signed Review

1. Inspect the patch. Check that the pull request starts from the current tip of the default branch. For a Submit pull request that has fallen behind, ask a maintainer to merge manually or start a new contribution on the latest base. The merge commit from **Update branch** lacks a signed run. New commits need another review.

2. Get the latest [join](contributors.md#setup). Check that `bash join --help` lists `--certify`. Replace the example link below with the requested pull request.

   ```bash
   bash join --certify --effort high https://github.com/owner/project/pull/42
   ```

3. Choose a model on both the project's review list and its list of allowed models. This project accepts `claude-opus-5-6+` and `gpt-6.3-astra+`. Enter an actual model name without the plus sign. Check the workflow before approving the use of your quota. The model gets the base files and the patch in a fresh session. It has no conversation from the implementation run.

   By default a Claude subscription review stops after a response reports half or less of any limit remaining. To choose a different reserve for this run, add `--keep 25` before the link or set `keep` in Actions. The number is the percentage to leave unused, from 0 to 99. Use `--keep 0` to reserve no share. This still stops on exhausted limits, missing quota information, or a report of paid overage. The first request can consume quota even if the run stops. A stopped review cannot authorize a merge.

   The project sets a separate token budget with `duty.tokens` (default 200,000). This limits repeated calls and includes earlier context sent with each request. A long review can stop before reaching that total if the next request might exceed it. Token counts cannot predict your remaining subscription time.

4. Read the review in Actions. If there are concerns, report them on the pull request. Only an exact verdict of `NO_FINDINGS` with confirmed model use and high effort can qualify. Signing stops if a request fails, the proxy refuses one, or the provider omits the token count. A separate job signs the result in your public repository. It cannot merge.

5. If you agree with a clean result, copy the entire `/donagent reviewed https://github.com/…/actions/runs/…` line from the summary into a new comment on that pull request. **This requests a merge** under the project's rules. Only the owner of the review run can offer it. For advice without signing, use `--review`.

The signature identifies the run and binds the review to the project, pull request, base, head, and patch. A model can miss problems or follow misleading instructions. The signature cannot prove the judgment was right. The same contributor may lend quota for implementation and review. Use [`review_only`](duty.md#offer-a-review) to reserve distinct models.

## Choose the Policy

The following settings in `.github/donagent.toml` apply to this project.

```toml
[duty]
review = true
request_review = true
review_models = ["claude-opus-5-6+", "gpt-6.3-astra+"]
merge = "donagent"
```

| `merge` | Eligible Pull Requests |
| --- | --- |
| `never` (default) | None. You can still request advice. |
| `donagent` | Only those opened through Submit, with signed evidence for every commit |
| `always` | Direct pull requests also qualify. Required evidence and review still apply. |

The route follows the GitHub Actions author, the branch in the project, and the contributor ID in the Submit branch. A label, copied branch name in a fork, or link to a run is insufficient. A direct pull request with signed work remains direct.

Here the [merge workflow](../.github/workflows/merge.yml) requires the reviewer workflow at the current default branch commit. Other projects can call the reusable Merge workflow on new pull request comments. Pin it to a reviewed commit of `ciuzhienki/donagent` and list that commit in `workflows` in the project policy. Use a `ci.yml` workflow on `pull_request` to test each revision. For those projects, `join --certify` resolves `chore/pinned-workflow` to a commit. Before spending quota, check that this commit matches the project's Merge pin. The [signed review form](../.github/workflows/signed-review.yml) in this repository also targets external projects.

See the trial project's [Merge caller](https://github.com/ciuzhienki/donagent-trial/blob/9ac69592d4091e5c0f3528ffc6c82c78158273c5/.github/workflows/merge.yml) and [CI](https://github.com/ciuzhienki/donagent-trial/blob/9ac69592d4091e5c0f3528ffc6c82c78158273c5/.github/workflows/ci.yml). Check **Actions** after Submit opens a pull request. GitHub can require a maintainer to approve CI for a bot-created pull request. Inspect the exact change before allowing it to run. This approval is separate from releasing a model key.

The personal run can read public moderation rules and identify the project owner. It cannot see every collaborator's role. The project checks current roles, blocks, and pauses again when a reviewer shares a signed result.

Merge verifies the signature against the exact personal run and checks the work again with Intake. The final job checks the default branch, current head, whether GitHub allows a merge, and the CI workflow for this pull request. It requests a squash merge with the reviewed head SHA. A draft, failed check, missing evidence, or pending GitHub approval prevents the merge. If the checks take over ten minutes, share the command again when ready. If either revision moved, start a new review.

After a merge, a separate job grades the remaining open pull requests again and refreshes the board. A failure in this job does not undo the merge. Run Intake to retry the refresh. Merging does not create a release or tag. Maintainers choose the release commit separately.

## Choose What the Board Shows

Set the Actions repository variable `DONAGENT_BOARD_VISIBILITY` and refresh Intake. Projects with a board issue default to `optional`.

| Value | Display |
| --- | --- |
| `named` | Public names and links. Individual choices are disabled. |
| `optional` | Comment `/donagent hide` on the board to join the anonymous totals. Comment `/donagent show` there to return. The latest matching comment wins. |
| `anonymous` | Totals only, without individual rows, rankings, or links to work. |

Keep the preference comment in place. A refresh reads the comments again. Older board revisions remain visible. Hide before your first contribution if you want to avoid a named entry. The board uses GitHub account numbers to match renamed accounts and work opened by Submit. Blocking and temporary pauses use the same identity independently of display preferences.

This hides entries on the board only. GitHub still publishes accounts, comments, branches, pull requests, and run evidence. Maintainers and other readers may be able to connect them. Do not use this for anonymous reporting.
