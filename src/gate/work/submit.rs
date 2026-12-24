//! Whether the result of a run still fits the work that it was for.
use anyhow::{Result, bail, ensure};

use super::{Actor, Contributor, Item, Work};
use crate::{gate::Task, policy::Policy, submit as submission};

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
                self.goes_on(pull)?;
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
                })
            }
        }
    }
}
