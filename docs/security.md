# Security Notes

## Report a Vulnerability

Choose Report a vulnerability on the Security page of the repository. Do not open a public issue or pull request. If a key may have leaked, revoke it at the provider first.

## Who Could Do What

| Who | What They Might Try | What Stops It |
| --- | --- | --- |
| Contributor | Lie about the model, the tokens, or the tests | The fixed workflow writes these facts, and GitHub signs them together with the commit of the workflow. Other commits do not count |
| Contributor | Run a job on their own machine, or add one that replaces files | Intake asks GitHub about every job of the run, and refuses the record if one ran elsewhere. Facts pass through the outputs of jobs, and files are checked against their hash |
| Contributor | Set easy rules for a project that has none | The record says so, and does not count once the project has its own |
| Contributor | Claim a different source for an answer | The record names one source and a check. Intake compares both with current policy. GitHub tests the answer and takes only the paths of the job |
| Measured worker | Supply evidence for another job | [TDX jobs](tdx.md) bind a fresh challenge, platform, Git inputs, command, and answer. The check must reject the base and accept the answer |
| Contributor | Undo the work of others with a merge commit | A merge needs no record only if it keeps all the work that was there |
| Author of an issue | Hide instructions or change the task | Contributors check the visible task before spending quota. With a project policy, runs reject hidden characters. Submit checks the task against the record for direct claims. Where a label is required, a maintainer must renew it after edits |
| Author of an issue, or an agent | Turn off the checks of the project with words such as `[skip ci]` | The commit and the pull request get the words without their effect |
| Contributor | Publish another person's work with Submit | Submit checks the signer, person, and files. One job reads the change without write access. Another pushes only to branches it made for that person |
| Contributor | Keep a grade from before the policy became stricter | A change of the policy makes every grade pending until Intake has judged the work again |
| Stranger | Run code with the rights of the project | Intake and Evidence read pull requests from the default branch. Neither can push or reach project caches. See [how to allow their trigger](setup.md#let-pull-requests-start-it) |
| Stranger | Instruct the agent in a comment | Only the contributor, maintainers, and installed apps are heard. The words of others count once one of these has replied after them |
| Agent, or an issue that misleads it | Steal the key, spend too much, or send data out | The container has no network and no privileges. The proxy is the only way out, and it limits the address, the requests, the model, the fields, the kinds of content, and the total use |
| Agent | Attack the machine that reads its files | Repositories among them are deleted, since their settings can name commands, and Git uses one that the agent never saw. Links, hidden characters, credentials, and closed paths never get through |
| Agent | Change what others download or run, as with `.npmrc`, `package.json`, or `AGENTS.md` | Such files are [closed](policy.md#what-it-may-change) unless the policy names them, and then the comment on the pull request does too |
| Agent | Hide words in its summary, a change in a file that looks generated, or another name behind letters that look the same | Whatever GitHub would not show loses its effect. The comment names the files that it folds away, and words with such letters |
| Agent | Send data out through the tests | `setup` has network access but runs before the change is there. The tests have the change but no network |
| Agent | Write to a repository | Publishing from the run needs [access to the fork](by-hand.md#let-a-run-push-to-your-fork) and a second approval. The steps that get the token run no code from the change |
| Contributor or agent | Replace the files before publication | `send` checks the signature on public runs and rebuilds the tree in a temporary Git index. It runs no code from the change |
| Project | Change its workflow to read the keys of contributors | The keys are in an environment that asks the contributor first, as the [guide](contributors.md) explains |
| Project or package | Leave commands for the host | `setup` runs before the key arrives. Donagent deletes any repository it leaves before invoking Git outside. Submodules come over HTTPS without credentials |
| Anyone | Use a flaw of an old version | Once `src/withdrawn.txt` on `main` lists the version, its runs stop before they get a key, and Intake refuses its records |
| Anyone who can change a release | Replace the programs of Donagent | GitHub must have signed the programs for the exact commit. Otherwise the run builds that commit |

In the Rehearsal, a hostile setup and a hostile agent try these attacks. The [guide to abuse](moderation.md) is about useless work and blocking people.

## Automatic Checks for Leaks

| When | What Is Checked |
| --- | --- |
| During setup | `join` checks the owner, public repository, required review, and a single rule for the default branch. It refuses forks, archives, and a copy of the selected key in repository secrets |
| Before public runs | The run checks the default branch, the presence of branch restrictions and reviewers, and whether the caller exposes secrets before approval. A push needs a token with fine-grained access |
| At the end of each run | The real key is compared with the logs, the answer, the count of tokens, and the change before any is published |
| In each change of an agent | A change that adds something like a credential is refused, whoever it belongs to |
| In issues and pull requests | With `text = true`, Intake asks the author to remove and revoke a credential |
| In each rehearsal of Donagent | A hostile script looks for a test key in the environment, the processes, and the files |
| In each test of Donagent | Every step of a workflow that gets a secret is on a list, and a new one fails. `gitleaks` looks for credentials in the whole history |

The check at the end of a run also finds a key that is backwards, in hex, in Base64, or broken into lines, and any 20 letters and digits of it in a row, but none that is encrypted or cut into shorter pieces.

In a public repository, also turn on Secret Protection and Push protection under Settings → Advanced Security.

## What a Record Contains

A record names the project ID, base commit, resulting tree, task, tests, and person who started the run. It also names either the agent, model, and tokens, or the job and source of its answer. Only time on GitHub counts on the board.

`send` checks the owner, actor, jobs, and latest successful run before publication. For a public run it verifies the signed task, base, and tree. A retry of publication can use the signature of an earlier attempt of that run. Review the commit message and pull request text separately. A signature on the tree leaves those words up to you. A private run can only send to its own project. Intake checks the policy separately.

## Known Gaps

- **Models.** The model and the tokens are what the provider reports. Donagent cannot tell if a provider swaps a model.
- **Cost.** Set a spending limit at the provider too. A subscription only reports remaining quota after a request, so the last request can go past `keep`. Its token can do more than a limited key.
- **Machines.** Nothing here protects against an escape from the container or a break-in at GitHub. Use keys with a low limit, a short life, and no other purpose.
- **Tests.** A change can weaken a test and then pass it. Add important tests to `deny`, or let the comment [show what changes in them](preflight.md#check-the-tests-of-a-change).
- **Later changes.** The record covers the files the run saw. [Repeat the tests](preflight.md#repeat-the-tests-of-a-pull-request) before merging with newer work.
- **Jobs.** Check answers as data. Protect the checker and test it with wrong answers. A known machine can sign an answer without computing it.
- **Remote execution.** A [TDX job](tdx.md) provides hardware evidence. Other machines outside GitHub can only offer an answer to check.
- **Branches of Submit.** They are in the project, so once a maintainer approves its checks, these run code of an agent beside the secrets of the project. Leave out `submit.yml` if that is not enough.
- **Evidence that disappears.** Contributors can delete their signatures and runs, and GitHub keeps runs for only 90 days by default. Check the evidence before the merge. Only the comment stays.
- **Undeclared agents.** A pull request without a record looks like any other. Set `ordinary = false` to accept only work with a record.
- **Limits on pull requests.** `limits.pulls` counts what is open when a run starts, so someone can first collect several runs. The limit of GitHub stops that.
- **Private repositories.** Approval checks only warn here. Anyone with write access can forge `recorded`. Use it only among people who trust each other.
