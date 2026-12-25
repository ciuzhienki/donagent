# Security Notes

## Report a Vulnerability

Choose Report a vulnerability on the Security page of the repository. Do not open a public issue or pull request. If a key may have leaked, revoke it at the provider first.

## Who Could Do What

| Who | What They Might Try | What Stops It |
| --- | --- | --- |
| Contributor | Lie about the model, the tokens, or the tests | The fixed workflow writes these facts, and GitHub signs them together with the commit of the workflow. Other commits do not count |
| Contributor | Run a job on their own machine, or add one that replaces files | Intake asks GitHub about every job of the run, and refuses the record if one ran elsewhere. Facts pass through the outputs of jobs, and files are checked against their hash |
| Contributor | Set easy rules for a project that has none | The record says so, and does not count once the project has its own |
| Contributor | Make up the answer to a job, or slip other changes in | A clean machine of GitHub checks each answer, and takes only the paths of the job from it. Other machines are refused unless the policy has their key or allows any |
| Contributor | Undo the work of others with a merge commit | A merge needs no record only if it keeps all the work that was there |
| Author of an issue | Hide instructions, or change the issue after a maintainer offered it | The agent only gets text that the page shows. A run refuses hidden characters and any later change. Without a policy, the contributor reads the text first |
| Author of an issue, or an agent | Turn off the checks of the project with words such as `[skip ci]` | The commit and the pull request get the words without their effect |
| Contributor | Make Submit publish the run of someone else, another change, or on another branch | Submit asks for a signed record of the same person, and compares the hash of the files. The job that reads what the contributor sent cannot push. The one that pushes runs only Git, and adds only to branches that it made for this person |
| Contributor | Keep a grade from before the policy became stricter | A change of the policy makes every grade pending until Intake has judged the work again |
| Stranger | Send code in a pull request that runs with the rights of the project | Intake and Evidence come from the default branch, and only read what a pull request brings. Their tokens cannot push, and no workflow of Donagent can reach the caches of the project. So you can [allow their trigger](setup.md#let-pull-requests-start-it) |
| Stranger | Instruct the agent in a comment | Only the contributor, maintainers, and installed apps are heard. The words of others count once one of these has replied after them |
| Agent, or an issue that misleads it | Steal the key, spend too much, or send data out | The container has no network and no privileges. The proxy is the only way out, and it limits the address, the requests, the model, the fields, the kinds of content, and the total use |
| Agent | Attack the machine that reads its files | Repositories among them are deleted, since their settings can name commands, and Git uses one that the agent never saw. Links, hidden characters, credentials, and closed paths never get through |
| Agent | Change what others download or run, as with `.npmrc`, `package.json`, or `AGENTS.md` | Such files are [closed](policy.md#what-it-may-change) unless the policy names them, and then the comment on the pull request does too |
| Agent | Hide words in its summary, a change in a file that looks generated, or another name behind letters that look the same | Whatever GitHub would not show loses its effect. The comment names the files that it folds away, and words with such letters |
| Agent | Send data out through the tests | `setup` has network access but runs before the change is there. The tests have the change but no network |
| Agent | Write to a repository | No job of a run can, unless the contributor adds [a token for their fork](by-hand.md#let-a-run-push-to-your-fork). The two steps that get it run no code from the agent, and a person approves the push |
| Agent | Harm the machine from which the contributor sends the change | The script `send` shows the change and asks first. It runs nothing of it, and never puts its files into a folder |
| Project | Change its workflow to read the keys of contributors | The keys are in an environment that asks the contributor first, as the [guide](contributors.md) explains |
| Project, or a package that it installs | Leave a trap for the machine with the key | `setup` runs in the same container, before the key is there. A repository that it leaves is deleted before Git runs outside. Submodules only come over HTTPS, without an account, and nothing in them runs outside |
| Anyone | Use a flaw of an old version | Once `src/withdrawn.txt` on `main` lists the version, its runs stop before they get a key, and Intake refuses its records |
| Anyone who can change a release of Donagent, or the network on the way | Replace the programs that check evidence and hold keys | A run only takes programs that GitHub signed for exactly its commit. Without them, it compiles that commit itself |

In the Rehearsal, a hostile setup and a hostile agent try these attacks. The [guide to abuse](moderation.md) is about useless work and blocking people.

## Automatic Checks for Leaks

| When | What Is Checked |
| --- | --- |
| Before each run | The environment `donagent` has to ask a person, no key may be outside of it, and a token for the push has to be a fine-grained one |
| At the end of each run | The real key is compared with the logs, the answer, the count of tokens, and the change before any is published |
| In each change of an agent | A change that adds something like a credential is refused, whoever it belongs to |
| In issues and pull requests | With `text = true`, Intake asks the author to remove and revoke a credential |
| In each rehearsal of Donagent | A hostile script looks for a test key in the environment, the processes, and the files |
| In each test of Donagent | Every step of a workflow that gets a secret is on a list, and a new one fails. `gitleaks` looks for credentials in the whole history |

The check at the end of a run also finds a key that is backwards, in hex, in Base64, or broken into lines, and any 20 letters and digits of it in a row, but none that is encrypted or cut into shorter pieces.

In a public repository, also turn on Secret Protection and Push protection under Settings → Advanced Security.

## What a Record Contains

A record belongs to a change, not to a commit. Its name is a hash of the number of the project, the commit that the work started from, and the resulting tree of files, so anyone can compute it from the pull request. It holds the number of the issue or pull request, a hash of the task, the version of the agent, the model that the provider named, the tokens, the command and result of the tests, and the run with the person who started it.

## Known Gaps

- **Models.** The model and the tokens are what the provider reports. Donagent cannot tell if a provider swaps a model.
- **Cost.** Limits count tokens, not money, so also set a limit in money at the provider. Only a reply tells what is left of a subscription, so the last request can go slightly past `keep`, and its token can do more than a key with a limit.
- **Machines.** Nothing here protects against an escape from the container or a break-in at GitHub. Use keys with a low limit, a short life, and no other purpose.
- **Tests.** A change can weaken a test and then pass it. Add important tests to `deny`, or let the comment [show what changes in them](preflight.md#check-the-tests-of-a-change).
- **Later changes.** A record proves the tests on the files that the run saw, not on the merge with later work. [Repeat the tests](preflight.md#repeat-the-tests-of-a-pull-request) before you merge, or let GitHub require that branches are up to date.
- **Jobs.** An answer is as good as the `check` of the project. One that runs the answer as a program, or accepts an old answer, proves nothing. The key of a known machine proves which one signed, not what it did.
- **Branches of Submit.** They are in the project, so once a maintainer approves its checks, these run code of an agent beside the secrets of the project. Leave out `submit.yml` if that is not enough.
- **Evidence that disappears.** Contributors can delete their signatures and runs, and GitHub keeps runs for only 90 days by default. Check the evidence before the merge. Only the comment stays.
- **Undeclared agents.** A pull request without a record looks like any other. Set `ordinary = false` to accept only work with a record.
- **Limits on pull requests.** `limits.pulls` counts what is open when a run starts, so someone can first collect several runs. The limit of GitHub stops that.
- **Private repositories.** Anyone who can write to the repository can forge `recorded`, so use it only among people who trust each other.
