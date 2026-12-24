# Contribute without Scripts

The [guide for contributors](contributors.md) uses two short scripts, `join` and `send`, which need GitHub CLI. Without them, everything happens on the pages of GitHub, except that the token for a [Claude subscription](claude-subscription.md) comes from a command.

## Set Up the Repository

1. Fork [Donagent](https://github.com/ciuzhienki/donagent), which has the workflow, and enable the workflows on the Actions page of the fork. If the project has its own `donagent.yml`, a fork of the project does as well. You can then leave `project` empty.
2. Open Settings → Environments and create the environment `donagent`. Make yourself a required reviewer, and allow only the default branch.
3. Add the key as a secret of this environment, under the name in the [table](contributors.md#setup).

To [get a newer version](contributors.md#get-a-newer-version), choose Sync fork. It can bring new workflows, so read what has changed before you approve the next run.

## Let a Run Push to Your Fork

A run normally has no access to your other repositories. With a token, it can push a new branch to your fork of a project:

1. Create a [fine-grained token](https://github.com/settings/personal-access-tokens/new?name=Donagent&expires_in=30&contents=write) for this fork only. The link fills in the permission Contents: Read and write and a short life. A run refuses any other kind of token, since that could write to all your repositories.
2. Add it to the environment `donagent` as `DONAGENT_FORK_TOKEN`.
3. Sync the fork, and enter its name under `project`. The run waits for a second approval before it pushes, and its summary links to the form for the pull request.

The token goes only to the steps that check the access and push the change, and neither runs code from the agent. Until you open the pull request for a branch, or delete the branch, later runs skip its work.

When a run goes on with a pull request, it makes a new branch as well. Its summary links to a form with which you merge that one into the branch of the pull request.

Leave the Actions of the fork disabled, as they are at first, and delete the token when you no longer need it.
