# Guide to Preflight

The workflow Preflight runs the tests of a project the way a contribution would, but without an agent, a key, or a model. It costs only a few minutes on a machine of GitHub.

| What You Want | What to Enter |
| --- | --- |
| Try the policy of any public project | The `project`, in a fork of Donagent |
| Try the policy of your own project | Nothing, in your project |
| Repeat the tests of a pull request | Its `number`, in the project itself |
| Run the check of a [job](compute.md) instead of the tests | Also the `job` |

## Try a Policy

Open Actions → Preflight → Run workflow. The run stops at the first problem:

1. The policy is there, and each setting is valid.
2. The project accepts records of the version in the `donagent.yml` of the repository where you start Preflight.
3. The image exists, and `setup` succeeds with network access.
4. `setup` leaves nothing behind that Git does not ignore.
5. `test` succeeds without network access.

It cannot see the settings of the repository. Whether GitHub Actions may open pull requests, for example, only shows with the first use of [Submit](submit.md). To try a policy for a project that has none, put it in your fork as `.github/donagent/<owner>/<name>.toml`.

## Repeat the Tests of a Pull Request

A record says in which environment the tests ran. If you later change the image, the commands, or the variables of the policy, the old result says little, and the check `donagent/evidence` fails. The work of the model is still good, so only the tests have to run again:

1. Start Preflight in your project with the number of the pull request.
2. It prepares the default branch, puts the merge with the pull request in its place, and runs the tests without network access.
3. It writes the status `donagent/tests`, and grades the pull request again.

The result counts for the last commit and for this environment only. After a new commit or another change of the environment, start it again. A pull request with conflicts has no merge, so solve those first.

## Add It to Your Project

Create `.github/workflows/preflight.yml` with the commit of your `intake.yml`:

```yaml
name: Preflight
on:
  workflow_dispatch:
    inputs:
      number:
        description: A pull request whose tests to repeat
        type: string
      job:
        description: The job whose check to run
        type: string
permissions: {}
jobs:
  preflight:
    permissions:
      contents: read
      issues: write
      pull-requests: write
      actions: read
      attestations: read
      statuses: write
    uses: ciuzhienki/donagent/.github/workflows/preflight.yml@<commit>
    with:
      number: ${{ inputs.number }}
      job: ${{ inputs.job }}
```

Only people who can write to the project can start it. The job that runs the change has read access and no secret. A second job writes the status and the grade. It runs nothing of the change.
