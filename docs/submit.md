# Guide to Submit

With the workflow Submit, contributors publish a run with a comment, without a fork or a program on their machine. The project checks the record and opens the pull request on a branch of its own. Without Submit, they [send the change](contributors.md#publish-the-change) from their fork, which asks for no permission in your project and gives the checks of the pull request no secrets. So add Submit only if that keeps people away, or if signed runs should be [the only way](moderation.md#stop-abuse-early) for strangers to open a pull request.

## Submit a Run

If the project opens pull requests itself, the summary shows what the pull request will say, and a comment such as `/donagent submit https://github.com/you/donagent/actions/runs/123`. Write that on the issue or the pull request that the run worked on. Within a few minutes, a workflow of the project checks the record and answers with the new pull request, or says what is wrong.

- **Who can submit.** Only the person who started the run, from a public repository of their account or from the project itself. The commit names you as the author, and the board counts the work for you.
- **When.** The issue must still be open and nobody else may hold a claim. With direct claims, a change to the title or visible description requires a new run. If the project requires a label, a maintainer must renew it after an edit and the pull request flags the change.
- **What follows.** You cannot push to the branch. To answer a review, start a run with the number of the pull request, and submit that one there. The change then joins the pull request directly.

## Set Up a Project

1. Create `.github/workflows/submit.yml` with the commit of your `intake.yml`:

   ```yaml
   name: Submit
   on:
     issue_comment:
       types: [created]
   permissions: {}
   jobs:
     submit:
       permissions:
         contents: write
         issues: write
         pull-requests: write
         actions: read
         attestations: read
         statuses: write
       uses: ciuzhienki/donagent/.github/workflows/submit.yml@<commit>
   ```

2. Under Settings → Actions → General, turn on Allow GitHub Actions to create and approve pull requests.

3. Add `submit = true` to the policy.

The branch is in your project, so **its checks can read the secrets of your project** and run code that an agent wrote. GitHub therefore waits until a maintainer approves them. Read the change before you do, and begin with changes to tests and with the files that the comment puts first. Submit itself runs nothing of the change.

Submit always asks for a record, whatever `evidence` says, and holds each person to `pulls` when it opens a pull request. It judges the change by the policy of that moment, not by the one of the run. If its author no longer answers, close it, or push to the branch yourself. Submit cleans up after itself: the next time it opens a pull request, it deletes the branches of those that are closed. The page of a closed pull request can restore its branch.
