//! Whether the result of a run still fits the work that it was for.
use anyhow::{Result, bail, ensure};

use super::{Actor, Contributor, Item, Pull, Work};
use crate::{
    gate::{Task, Way},
    policy::Policy,
    submit as submission,
};

impl Contributor {
    /// Whether a pull request is the contributor's, also if the project opened it for them.
    pub(super) fn owns(
        &self,
        author: Option<&Actor>,
        branch: &str,
        crossing: Option<bool>,
    ) -> bool {
        author.is_some_and(|author| self.is(author)) || self.submitted(author, branch, crossing)
    }

    /// Whether the project opened a pull request for the contributor, on a branch that it made for this.
    pub(super) fn submitted(
        &self,
        author: Option<&Actor>,
        branch: &str,
        crossing: Option<bool>,
    ) -> bool {
        author.is_some_and(|author| submission::program(&author.kind, &author.login))
            && crossing == Some(false)
            && submission::person(branch) == Some(self.actor_id)
    }

    /// How the change gets to a pull request. The project can only add to those that it opened, and the contributor to all others of theirs.
    pub(super) fn way_for(&self, pull: &Pull) -> Way {
        let (author, crossing) = (pull.author.as_ref(), pull.is_cross_repository);
        let submitted = self.submitted(author, &pull.head_ref_name, crossing);
        if self.way == Way::Submit && !submitted {
            Way::Send
        } else {
            self.way
        }
    }

    /// Checks that the change of a run can go to a pull request. A rehearsal changes none, so any will do.
    pub(super) fn goes_on(&self, pull: &Pull, way: Way) -> Result<()> {
        ensure!(pull.state == "OPEN", "the pull request is not open");
        let place = pull.head_repository.as_ref().map(|place| place.database_id);
        ensure!(place.is_some(), "the repository of its branch is gone");
        if self.rehearse {
            return Ok(());
        }
        let (author, crossing) = (pull.author.as_ref(), pull.is_cross_repository);
        ensure!(
            self.owns(author, &pull.head_ref_name, crossing),
            "only its author can let an agent go on with a pull request"
        );
        // Anyone can open a pull request from any branch of the project, such as its main one, and Submit must never push there. Nobody but Submit can push to the branches that it made.
        let submitted = self.submitted(author, &pull.head_ref_name, crossing);
        match way {
            Way::Submit => ensure!(
                submitted,
                "the project did not open this pull request for you, so its workflow cannot add to it"
            ),
            Way::Send => ensure!(
                !submitted,
                "the project opened this pull request for you, and now its policy has no `submit`"
            ),
            Way::Push => ensure!(
                place == Some(self.own_id),
                "its branch is not in the fork that gets the change, so enter that fork as the project"
            ),
        }
        Ok(())
    }

    /// Checks that the project still wants the result, from this contributor. The rules for a run apply again, since hours can lie between the two.
    pub fn submit(&self, items: &[Item], policy: &Policy, task: &Task, base: &str) -> Result<Work> {
        let (kind, number) = (task.kind.words(), task.number);
        let Some(item) = items.first().filter(|item| item.number() == number) else {
            bail!("the run worked on {kind} {number}, so write the comment there");
        };
        match item {
            Item::Issue(issue) => {
                if let Some(reason) = self.full(policy) {
                    bail!("{reason}");
                }
                let assigned = issue.assignees.nodes.iter().any(|actor| self.is(actor));
                if policy.claim.is_some() && !assigned {
                    let claims = self.claims()?;
                    let other = claims
                        .on(number, self.now)
                        .is_some_and(|claim| claim.holder != self.actor_id);
                    ensure!(!other, "your claim has ended, and someone else has one now");
                }
                let work = self.issue(issue, &policy.label, true)?;
                ensure!(
                    work.sha256() == task.sha256,
                    "the issue has changed since the run"
                );
                Ok(work)
            }
            Item::PullRequest(pull) => {
                self.goes_on(pull, self.way)?;
                ensure!(
                    pull.head_ref_oid == base,
                    "the pull request has other commits than when the run started"
                );
                Ok(Work {
                    kind: task.kind,
                    number,
                    title: pull.title.clone(),
                    text: String::new(),
                    head: Some((pull.head_ref_oid.clone(), pull.head_ref_name.clone())),
                    simple: task.simple,
                    way: self.way,
                })
            }
        }
    }
}
