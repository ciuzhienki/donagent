# Guide to Abuse

Anyone can open a pull request, and some people will send useless or hostile ones. This guide says how to keep them from using up your time and the quota of your reviewers.

## Stop Abuse Early

Each layer costs less than the next one, so set up the first ones first.

| When | What to Do | What It Stops |
| --- | --- | --- |
| Before a pull request | In a public repository, open Settings → Moderation options → Interaction limits and set a [pull request limit](https://docs.github.com/en/communities/moderating-comments-and-conversations/limiting-interactions-in-your-repository). Two for each person is a good start. Count drafts, and exempt only people with merged work | One person with many pull requests |
| Before a pull request | Open Settings → General → Features, let only collaborators open pull requests, and [add Submit](submit.md#set-up-a-project), which can still open them | Every pull request of a stranger without a signed run, even if a person wrote it |
| Before a pull request | [Block the account](https://docs.github.com/en/communities/maintaining-your-safety-on-github/blocking-a-user-from-your-personal-account) on GitHub | Everything from this person in all your repositories |
| Before any check | Block the person in Donagent, as described below | Everything from this person in this repository |
| Before a cloud review | Leave `evidence` at `attested`, and only ask for a review if `donagent/evidence` passes | Forged models, tokens, and test results |
| During an attack | Limit interactions to prior contributors for a while, and set `open = false` | Many new accounts |

A block does not stop someone who keeps making new accounts. The limit on pull requests and the evidence do more against that: a signed record exists only if a real run paid for its tokens. It still does not show that the change is useful.

## Manage the List of Blocked People

Check both the [moderation file](../.github/donagent-moderation.json) and the label `donagent-blocked`. The label blocks the author in this repository unless the account is exempt.

| Goal | How to Do It |
| --- | --- |
| See the list | Filter the pull requests with `is:pr label:donagent-blocked`, and the issues with `is:issue label:donagent-blocked`. Clear `is:open` from the filter, since the items are closed |
| See who added a label, and when | Open the item and read its timeline |
| Block a person | Add the label to any of their issues or pull requests, or to one that Submit opened for them |
| Unblock a person | Remove the account from `blocked` and the label from all their items. Then unlock and reopen what you want to go on with |

When you add the label, Intake closes and locks everything that the person has open here. Before it builds or checks anything, it does the same to whatever they open or edit later. The lock also keeps them from asking for a review in a comment.

Intake checks current permissions. Anyone with write access or higher is exempt, even with hidden membership. Everyone can see the label in a public repository. For a block that nobody sees, use the one of GitHub.

The label works once Intake has the triggers of the [setup guide](setup.md#add-intake), and [pull requests can start it](setup.md#let-pull-requests-start-it).

## Pause Repeated Submissions

Create a label named `donagent-quality` in the project. With `text = true`, Intake marks an issue or pull request when its author opens it and its text fails the project checks. Edits, test failures and changes of policy do not add marks. The checks cover form and content requirements. They cannot judge the merits of a proposal.

Three distinct marked items created in the past seven days pause new claims, submissions and personal reviews, and the [worker](worker.md) stops taking jobs. A pause leaves work open. Remove an incorrect mark to lift it early. The next check uses the current labels and dates. No timer needs to run on GitHub.

Maintainers can edit [the moderation file](../.github/donagent-moderation.json) on the default branch. Use numeric GitHub account IDs. A missing file acts like three empty lists.

| List | Effect |
| --- | --- |
| `exempt` | Ignore all blocks and pauses, even a manual block |
| `blocked` | Block the account on the next check, even if verified |
| `verified` | Skip automatic pauses and new blocks by Codex. A manual block or an existing block label still applies |

To lift a block, remove the ID from `blocked` and remove any remaining block labels. Check closed and locked work separately. Granting an exemption changes future decisions. It does not reopen past work.

## Use Codex Sparingly

A cloud review of Codex uses the quota of your plan. In the [settings of Codex](https://chatgpt.com/codex/cloud/settings/general), turn off Automatic review for the repository and under Personal preferences. Leave code review itself on. Then comment `@codex review` on a pull request once its evidence passes and it looks worth the quota.

OpenAI does not say whether a stranger can start a review with such a comment, and whose quota that would use. If you see this happen, turn off code review for the repository and block the person.

## Let Codex Block People

Codex can add the label itself when a review finds an attack or spam. This needs three things:

1. Copy the section `Code Review Rules` of [`AGENTS.md`](../AGENTS.md) to the file of the same name in the root of your project. It tells Codex to report such a case under the exact title `Block the author`.
2. Keep the trigger `issue_comment` in `intake.yml`.
3. Ask Codex for a review, as described above.

Intake reads the findings after each review. If it sees that title in a finding of Codex, it adds the label, and closes and locks what the person has open.

A pull request can contain text that tries to steer Codex, so this power is limited:

- Codex can only block the author of the pull request that it reviews, and nobody for one that Submit opened.
- It cannot block people with write access or with merged work. Intake then writes a note in its log, and you decide.
- A finding counts only for 15 minutes, so an old one cannot undo your decision to unblock someone.
- An attacker may talk Codex out of a block. A review without this finding does not mean that a change is safe.

Look at the list from time to time, and remove the label where Codex was wrong.
