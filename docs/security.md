# Security Notes

## Report a Vulnerability

Choose Report a vulnerability on the Security page of the repository. Do not open a public issue or pull request. If a key may have leaked, revoke it at the provider first.

## Who Could Do What

| Who | What They Might Try | What Stops It |
| --- | --- | --- |
| Contributor | Lie about the model, the tokens, or the tests | The fixed workflow writes these facts, and GitHub signs them together with the commit of the workflow. Other commits do not count |
| Contributor | Run some of the jobs on their own machine | The signature only covers the last job, so Intake asks GitHub about every job of the run. One machine outside GitHub is enough to refuse the record |
| Contributor | Add a job to the run that replaces its files | Facts pass through the outputs of jobs, and files are checked against their hash |
| Contributor | Set easy rules for a project that has none | The record says that the rules came from the contributor, and does not count once the project has its own |
| Contributor | Make up the answer to a job, or claim more computing time | A clean machine of GitHub checks each answer. Answers from other machines are refused unless their key is in the policy or the project allows any, and their record has no time |
| Contributor | Slip other changes in with an answer | Only the paths of the job may change, and only those are taken from the branch |
| Contributor | Undo the work of others with a merge commit | A merge needs no record only if it keeps all the work that was there |
| Author of an issue | Hide instructions, or change the issue after a maintainer offered it | The agent only gets text that the page shows. A run refuses hidden characters and any later change |
| Author of an issue, or an agent | Turn off the checks of the project with words such as `[skip ci]` | The commit and the text for the pull request get the words without their effect |
| Contributor | Claim issues and never work on them | A claim ends on its own. Each person has one at a time, and waits a day before they can claim the same issue again |
| Contributor | Have the project open a pull request for the run of someone else, or with another change | Submit asks for a signed record of the same person, computes the files again, and compares their hash with the record |
| Contributor | Make Submit push something else, or to another branch | The job that reads what the contributor sent cannot push. The one that pushes runs only Git, makes new branches, and adds only to those that it made for the same person. Nothing is ever forced |
| Contributor | Keep a grade from before the policy became stricter | A change of the policy makes every grade pending until Intake has judged the work again. If that fails, nothing passes |
| Contributor | Send two submissions at once to get around `pulls` | Submit counts again once the pull request is open, and closes the later one |
| Stranger | Instruct the agent in a comment | Only the author, maintainers, and installed apps are heard. The words of others count once one of these has replied after them |
| Agent, or an issue that misleads it | Steal the key, spend too much, or send data out | The container has no network and no privileges. The proxy is the only way out, and it limits the address, the requests, the model, the fields, the kinds of content, and the total use |
| Agent | Attack the machine that reads its files | Repositories among them are deleted, since their settings can name commands, and Git computes the change with one that the agent never saw. Links, hidden characters, likely credentials, and closed paths are refused |
| Agent | Change what other tools do without a word, as with `.npmrc`, `.vscode/`, or `AGENTS.md` | Hidden files and those that instruct agents are closed unless the policy names them, and `allow` can close everything but a few directories |
| Agent | Send data out through the tests | `setup` has network access but runs before the change is there. The tests have the change but no network, so a change cannot add a dependency |
| Agent | Write to other repositories with the token for the push | Only the steps that check the access and push get the token, and they run no code from the agent. It covers chosen repositories and only their contents, and a person approves the push. The token of GitHub can only write in the job that pushes to the same repository |
| Project | Change its workflow to read the keys of contributors | The keys are in an environment that asks the contributor first, as the [guide for contributors](contributors.md) explains |
| Project, or a package that it installs | Leave a trap for the machine with the key | `setup` runs in the same container, before the key is there. A repository that it leaves is deleted before Git runs outside |
| Anyone who can change a release of Donagent, or the network on the way | Put other programs in the place of those that check and hold keys | A run only takes programs that GitHub signed for exactly the commit that it runs from. Without them, it compiles that commit itself |
| Anyone | Wear out maintainers and reviewers with useless work | GitHub limits open pull requests, Intake keeps out blocked people before it checks anything, and people decide when a cloud review runs. See the [guide to abuse](moderation.md) |
| Anyone | Talk Codex into blocking someone else | Codex can only block the author of the pull request that it reviews, and nobody with write access or merged work. Removing a label lifts the block |

The Rehearsal workflow lets a hostile setup and a hostile agent try these attacks on the container, the proxy, and the machine. It also runs the three real agents against a stand-in for the provider.

## Automatic Checks for Leaks

These checks run on their own:

| When | What Is Checked |
| --- | --- |
| Before each commit, and in CI | `gitleaks` looks for credentials in the staged changes, and then in the whole history |
| In each test run | A test lists every step of a workflow that gets a secret, and fails if there is a new one. Another one lets an agent print the key, and expects that the log does not show it |
| Before each run | The environment `donagent` has to ask a person, no key may be outside of it, and the token for the push has to be a fine-grained one |
| In each rehearsal | A hostile script looks for a test key in the environment, the processes, and the files that it can reach |
| At the end of each run | The real key is compared with the logs, the answer, the count of tokens, and the change before any of them is published |
| In each change of an agent | A change that adds something like a credential is refused, whoever it belongs to |
| In issues and pull requests | With `text = true`, Intake asks the author to remove a credential and to revoke it |

The check at the end of a run also finds a key that is backwards, in hex, in Base64, or broken into lines, and any 20 letters and digits of it in a row, but none that is encrypted or cut into shorter pieces. The container keeps the key from the agent, and this check only notices if that fails.

If your repository is public, also turn on Secret Protection and Push protection under Settings → Advanced Security. GitHub then looks for the keys of many providers in all that is pushed.

## What a Record Contains

A record belongs to a change, not to a commit. Its name is a hash of the number of the project, the commit that the work started from, and the resulting tree of files, so anyone can compute it from the pull request. It holds the number of the issue or pull request, a hash of the task, the version of the agent, the model that the provider named, the tokens, the command and result of the tests, and the run with the person who started it.

## Known Gaps

- **Models.** The model and the tokens are what the provider reports. Donagent cannot tell if a provider swaps a model.
- **Cost.** Limits count tokens, not money. Writes to a cache and long contexts can cost more, so set a limit in money at the provider.
- **Subscriptions.** Only a reply tells what is left of a plan, so the last request can go slightly past `keep`. The token is valid for a year and can do more than a key with a limit, so protect it well.
- **Machines.** Nothing here protects against an escape from the container or a break-in at GitHub. Use keys with a low limit, a short life, and no other purpose.
- **Tests.** A change can weaken a test and then pass it. Add important tests to `deny`. With [`tests`](preflight.md#check-the-tests-of-a-change) in the policy, the comment on the pull request shows removed lines and tests that may be off. It cannot tell if a new test is any good.
- **Later changes.** A record proves the tests on the files that the run saw, not on the merge with later work. [Repeat the tests](preflight.md#repeat-the-tests-of-a-pull-request) before you merge, or let GitHub require that branches are up to date.
- **Jobs.** An answer is as good as the `check` of the project. One that runs the answer as a program, or accepts an old answer, proves nothing.
- **Known machines.** The key proves which machine signed, not what it did. Whoever can read the key can sign, and a maintainer vouches for the rest.
- **Workflows of forks.** A push with `DONAGENT_FORK_TOKEN` starts the workflows that are enabled in that fork, and they would run code from the agent. Leave Actions disabled there.
- **Branches of Submit.** They are in the project, so its checks run with its secrets once a maintainer approves them. The approval of GitHub is the only thing between code of an agent and those secrets. Leave out `submit.yml` if that is not enough for you.
- **Words of Submit.** The summary in such a pull request comes from the contributor. Mentions, links, and hidden text are taken out, but nobody checks if it is true.
- **Evidence that disappears.** Contributors can delete their signatures and runs, and GitHub keeps runs for only 90 days by default. Check the evidence before the merge. The comment on the pull request stays.
- **Undeclared agents.** A pull request without a record looks like any other. Set `ordinary = false` to accept only work with a record.
- **Limits on pull requests.** `limits.pulls` counts what is open when a run starts, so someone can first collect branches in a fork. The limit of GitHub stops that, and Submit counts again each time.
- **Private repositories.** `recorded` can be forged by anyone who can write to the repository, so use it only among people who trust each other.
- **Codex.** It can be misled by the text that it reviews, and it reads `AGENTS.md` like any other file. Its verdict helps to sort out abuse, but does not replace a review.
