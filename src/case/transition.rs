use anyhow::{Result, ensure};

use super::{Case, State, Task};
use crate::{
    config::{Config, Project},
    protocol::{Action, Fault, Kind, Output, Receipt, Report},
};

impl Case {
    pub fn refresh(&mut self, cfg: &Config, now: i64) -> bool {
        if self.state != State::Active {
            return false;
        }
        let mut changed = false;
        let mut exhausted = false;
        self.tasks.retain_mut(|task| {
            if task.answer.is_none() && task.holder.as_ref().is_some_and(|a| a.due <= now) {
                task.holder = None;
                task.invited = None;
                changed = true;
                if task.attempts >= cfg.max_attempts {
                    if task.kind == Kind::Replicate {
                        return false;
                    }
                    exhausted = true;
                }
            }
            true
        });
        if exhausted {
            self.stop("Lease attempt limit reached");
        } else if changed {
            self.advance(cfg, now);
        }
        changed
    }

    pub fn release(&mut self, name: &str, receipt: &Receipt, cfg: &Config, now: i64) -> Result<()> {
        let task = self.authentic(name, receipt)?;
        ensure!(
            self.state == State::Active
                && task.answer.is_none()
                && task.holder.as_ref().is_some_and(|a| a.due > now),
            Fault(409, "Lease is not active")
        );
        if let Some(holder) = self
            .tasks
            .iter_mut()
            .find(|t| t.kind == receipt.kind)
            .and_then(|t| t.holder.as_mut())
        {
            holder.due = now;
        }
        self.refresh(cfg, now);
        Ok(())
    }

    fn current_role(&self, kind: Kind, cfg: &Config, p: &Project) -> bool {
        let Some(a) = self.task(kind).and_then(|t| t.holder.as_ref()) else {
            return false;
        };
        cfg.workers.get(&a.worker).is_some_and(|w| {
            a.owner == w.owner_id
                && w.provider == a.provider
                && a.trusted == p.trusted.contains(&a.worker)
                && self.eligible(kind, &a.worker, cfg, p)
        })
    }

    pub fn gates_pass(&self, cfg: &Config, p: &Project) -> bool {
        self.subject
            .pull
            .as_ref()
            .is_some_and(|pull| pull.branch == p.branch)
            && matches!(
                self.result(Kind::Review),
                Some(Output::Review { approved: true })
            )
            && matches!(self.result(Kind::Test), Some(Output::Test {suite, passed:true}) if suite == &p.suite)
            && (!self.disputed()
                || (self.current_role(Kind::Confirm, cfg, p)
                    && matches!(self.result(Kind::Confirm),Some(Output::Test {suite, passed:true}) if suite==&p.suite)))
            && [Kind::Plan, Kind::Review, Kind::Test, Kind::Decide]
                .into_iter()
                .all(|kind| self.current_role(kind, cfg, p))
    }

    pub fn report(
        &mut self,
        name: &str,
        report: &Report,
        cfg: &Config,
        p: &Project,
        now: i64,
        live: bool,
    ) -> Result<bool> {
        let task = self.authentic(name, &report.receipt)?;
        if let Some(previous) = &task.answer {
            ensure!(
                previous == &report.answer,
                Fault(409, "Task already has a different answer")
            );
            return Ok(false);
        }
        let kind = task.kind;
        ensure!(
            self.state == State::Active && task.holder.as_ref().is_some_and(|a| a.due > now),
            Fault(409, "Lease expired or case is inactive")
        );
        ensure!(
            self.current_role(kind, cfg, p),
            Fault(403, "Role no longer authorized")
        );
        report.answer.validate()?;
        let pr = self.subject.pull.is_some();
        match (kind, &report.answer.output) {
            (Kind::Plan, Output::PlanIssue { .. }) if !pr => {
                self.tasks.push(Task::new(Kind::Work, None, now, cfg));
            }
            (Kind::Plan, Output::PlanPull { reviewer }) if pr => {
                ensure!(
                    self.can_start(Kind::Review, reviewer, cfg, p),
                    Fault(
                        422,
                        "Choose a trusted reviewer independent of the test runner"
                    )
                );
                self.tasks
                    .push(Task::new(Kind::Review, Some(reviewer.clone()), now, cfg));
                self.tasks.push(Task::new(Kind::Test, None, now, cfg));
                if p.community_tests {
                    self.tasks.push(Task::new(Kind::Replicate, None, now, cfg));
                }
            }
            (Kind::Work, Output::Proposal { .. }) | (Kind::Review, Output::Review { .. }) => {}
            (Kind::Test | Kind::Replicate | Kind::Confirm, Output::Test { suite, .. })
                if suite == &self.suite => {}
            (
                Kind::Plan | Kind::Decide,
                Output::Decision {
                    action: Action::Manual,
                },
            ) => self.stop("Manager requested human attention"),
            (
                Kind::Decide,
                Output::Decision {
                    action: Action::RequestChanges,
                },
            ) => {
                self.state = State::ChangesRequested;
            }
            (
                Kind::Decide,
                Output::Decision {
                    action: Action::AcceptProposal,
                },
            ) if !pr => {
                self.state = State::Accepted;
            }
            (
                Kind::Decide,
                Output::Decision {
                    action: Action::Merge,
                },
            ) if pr => {
                ensure!(
                    self.gates_pass(cfg, p),
                    Fault(
                        409,
                        "Merge gates failed. Request changes or hand off to a maintainer"
                    )
                );
                if live {
                    self.state = State::Queued;
                } else {
                    self.stop("Merge requested in read-only mode. GitHub was not contacted");
                }
            }
            _ => return Err(Fault(422, "Answer does not fit this task or test suite").into()),
        }
        if let Some(t) = self.tasks.iter_mut().find(|t| t.kind == kind) {
            t.answer = Some(report.answer.clone());
        }
        self.advance(cfg, now);
        Ok(true)
    }

    fn disputed(&self) -> bool {
        matches!(
            self.result(Kind::Replicate),
            Some(Output::Test { passed: false, .. })
        )
    }

    fn advance(&mut self, cfg: &Config, now: i64) {
        if self.state != State::Active || self.task(Kind::Decide).is_some() {
            return;
        }
        if self
            .task(Kind::Work)
            .is_some_and(|task| task.holder.is_none())
            && !cfg.projects.get(&self.subject.repo).is_some_and(|p| {
                p.members
                    .iter()
                    .any(|name| self.can_start(Kind::Work, name, cfg, p))
            })
        {
            self.stop("No independent agent meets the planned requirements");
            return;
        }
        let ready = self.result(Kind::Work).is_some()
            || (self.result(Kind::Review).is_some()
                && self.result(Kind::Test).is_some()
                && !self
                    .task(Kind::Replicate)
                    .is_some_and(|t| t.holder.is_some() && t.answer.is_none()));
        if ready {
            if self.disputed()
                && self.result(Kind::Confirm).is_none()
                && matches!(
                    self.result(Kind::Test),
                    Some(Output::Test { passed: true, .. })
                )
                && matches!(
                    self.result(Kind::Review),
                    Some(Output::Review { approved: true })
                )
                && cfg.projects.get(&self.subject.repo).is_some_and(|p| {
                    p.trusted
                        .iter()
                        .any(|w| self.can_start(Kind::Confirm, w, cfg, p))
                })
            {
                if self.task(Kind::Confirm).is_none() {
                    self.tasks.push(Task::new(Kind::Confirm, None, now, cfg));
                }
                return;
            }
            self.tasks
                .retain(|t| t.kind != Kind::Replicate || t.answer.is_some());
            let manager = self
                .task(Kind::Plan)
                .and_then(|t| t.holder.as_ref())
                .map(|a| a.worker.clone());
            self.tasks.push(Task::new(Kind::Decide, manager, now, cfg));
        }
    }
}
