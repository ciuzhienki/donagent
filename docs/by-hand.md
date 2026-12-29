# Contribute without Scripts

The [guide for contributors](contributors.md) uses two short scripts, `join` and `send`, which need GitHub CLI. Without them, everything happens on the pages of GitHub, except that the token for a [Claude subscription](claude-subscription.md) comes from a command.

## Set Up the Repository

1. Create a public repository of your own, such as `donagent-runs`. Include a README to give it a default branch. Keep the project you want to help separate and leave Actions off in forks.
2. In Settings → Environments create `donagent`. Make yourself a required reviewer. Choose Selected branches and tags for deployments. Add a single branch rule with the exact name of the default branch.
3. Read [`donagent.yml`](../.github/workflows/donagent.yml). Copy just this file to `.github/workflows/donagent.yml` on that branch. Check that it calls `ciuzhienki/donagent` at the commit you expect.
4. For an agent, put its key in the `donagent` **environment secrets** under the name in the [table](contributors.md#choose-a-model). Skip this step for a computing job on GitHub.
5. Go to Actions → Donagent → Run workflow. For `https://github.com/owner/name/issues/12` enter `owner/name` as `project` and `12` as `work`. Choose the agent, model, and limits. For `compute` enter the job name as `model`.
6. Read the plan. Cancel unless you recognize the task and accept the cost. After approval and tests, read the change. A project with [Submit](submit.md) can open the pull request when you copy the comment from the summary. Otherwise [prepare a fork](#let-a-run-push-to-your-fork) before the run.

To [get a newer version](contributors.md#get-a-newer-version), review the changes and replace that one workflow.

## Let a Run Push to Your Fork

A run normally has no access to your other repositories. If the project needs a fork, create one and leave Actions off there. To let a run push a branch, give it access only to that fork.

1. Create a [fine-grained token](https://github.com/settings/personal-access-tokens/new?name=Donagent&expires_in=30&contents=write) for this fork only. The link fills in the permission Contents: Read and write and a short life. A run refuses any other kind of token, since that could write to all your repositories.
2. Add it to the environment `donagent` as `DONAGENT_FORK_TOKEN`.
3. Sync the fork, and enter its name under `project`. The run waits for a second approval before it pushes, and its summary links to the form for the pull request.

The token goes only to the steps that check the access and push the change, and neither runs code from the agent. Until you open the pull request for a branch, or delete the branch, later runs skip its work.

When a run goes on with a pull request, it makes a new branch as well. Its summary links to a form with which you merge that one into the branch of the pull request.

Leave the Actions of the fork disabled, as they are at first, and delete the token when you no longer need it.
