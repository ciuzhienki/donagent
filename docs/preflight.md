# Guide to Preflight

The workflow Preflight runs the tests of a project the way a contribution would, but without an agent, a key, or a model. It costs only a few minutes on a machine of GitHub.

| What You Want | What to Enter |
| --- | --- |
| Get a first policy for a public project without one | The `project`, in a [fork of Donagent](https://github.com/ciuzhienki/donagent/fork) |
| Try the policy of any public project | The same |
| Try the policy of your own project | Nothing, in your project |
| Try a change of it before it counts | The same, but choose the branch with the change |
| Repeat the tests of a pull request | Its `number`, in the project itself |
| See if the tests of a pull request depend on its change | Its `number`, with `tests` in the policy |
| Run the check of a [job](compute.md) instead of the tests | Also the `job` |

## Get a First Policy

If the project has no `.github/donagent.toml`, Preflight looks at the names of its files, writes a policy for its language, and tries that one. It knows Rust, Go, Java and Kotlin with Maven or Gradle, .NET, PHP with Composer, Ruby with Bundler, Python with `pip`, `uv`, or `poetry`, JavaScript with `npm`, `pnpm`, `yarn`, or `bun`, and C++ with CMake. The policy opens only the directories that usually hold code, tests, and documents.

The summary shows the policy, and whether the tests pass with it. Its links lead to forms of GitHub that hold the new files, so nobody has to copy anything, and nothing changes before a person commits. Maintainers put the policy into the project. To change it a few times first, keep it in the fork of Donagent as `.github/donagent/<owner>/<name>.toml`, where Preflight finds it the next time. Contributors need no Preflight for this, since [a run without a policy](contributors.md#help-a-project-without-a-policy) starts with one by itself.

## Try a Policy

Open Actions → Preflight → Run workflow. The run stops at the first problem:

1. The policy is there, and each setting is valid.
2. The project accepts records of the version in the `donagent.yml` of the repository where you start Preflight.
3. The image exists, and `setup` succeeds with network access.
4. `setup` leaves nothing behind that Git does not ignore.
5. `test` succeeds without network access.

The summary says in plain words what the policy accepts, such as how many files are open to agents. It also names likely mistakes: a label that the project does not have, a pattern that fits no file, or a setting whose workflow is missing. It cannot see the settings of the repository, only what follows from them: whether the last pull request [could start Intake](setup.md#let-pull-requests-start-it), but not whether GitHub Actions may open pull requests for [Submit](submit.md).

## Repeat the Tests of a Pull Request

A record says in which environment the tests ran. If you later change the image, the commands, or the variables of the policy, the old result says little, and the check `donagent/evidence` fails. The work of the model is still good, so only the tests have to run again:

1. Start Preflight in your project with the number of the pull request.
2. It prepares the default branch as it is now, merges the pull request into it, and runs the tests without network access.
3. It writes the status `donagent/tests`, and grades the pull request again.

Donagent makes the merge itself, because the one that GitHub keeps can be many commits behind.

A success counts for one snapshot only: the last commit of the pull request, the last commit of the default branch, the merged files, the environment, and the version of Donagent. After any of them changes, the result is history, and Intake asks for a new one if the evidence needs it. So repeat the tests shortly before you merge.

A failure counts even if the record of the run is still good, and also for pull requests without a record. It stands until Preflight passes, whatever has changed since. A pull request with conflicts has no merge, so solve those first.

## Check the Tests of a Change

A test that passes with a change only proves something if it fails without it. Tell Donagent which files are tests:

```toml
tests = ["tests/", "*.test.ts"]
```

The patterns work like those of [`deny`](policy.md#what-it-may-change). They only see whole files, so tests in the same file as the code, as in many Rust projects, do not count.

The comment of Intake then lists the test files that a pull request adds, changes, or removes. It quotes lines that are gone from tests, and new lines with words such as `skip` or `ignore`. Lines that only moved do not count as gone.

If a pull request changes tests and other files, Preflight goes on after the tests of the whole change have passed. On a second machine, it first runs the tests of the default branch alone, and then the changed tests without the rest of the change. The comment shows the result as long as the snapshot is the same:

- **They fail.** The changed tests depend on the change. Look at the log, as a test that does not compile, or that runs out of time, fails too.
- **They pass.** The changed tests do not show that the change works. That is normal if it only cleans up the code or adds tests for old behavior.
- **The default branch fails by itself.** Then nobody can tell, so repair its tests first.

This never refuses a pull request, because a program cannot tell which of the two is right. A pull request without a record gets no comment, so its list is only in the summary of the Intake run.

## Add It to Your Project

Create `.github/workflows/preflight.yml` with the commit of your `intake.yml`. With another one, it cannot grade:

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

Two more triggers under `on` save you from starting it by hand:

- **`pull_request:` with `paths: [.github/donagent.toml]`** tries each change of the policy before it counts.
- **`schedule:` with `- cron: "17 5 * * 1"`** runs the tests each Monday. If they stop working in the environment of the policy, for example because a new one needs the network, GitHub [notifies](https://docs.github.com/en/actions/concepts/workflows-and-actions/notifications-for-workflow-runs) the person who last changed that line. Otherwise you hear of it from contributors, whose runs then stop before the agent starts.
