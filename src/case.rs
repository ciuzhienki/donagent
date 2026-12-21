use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::{
    auth,
    config::{Config, Project, Provider},
    intake::{Event, Intake, Subject},
    protocol::{Answer, Evidence, Fault, Grant, Job, Kind, Output, Receipt},
};

mod transition;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Active,
    Manual,
    Accepted,
    ChangesRequested,
    Queued,
    Verifying,
    Sending,
    Uncertain,
    Merged,
    Closed,
    Draft,
    Rejected,
}

#[derive(Deserialize, Serialize)]
pub struct Assignment {
    pub worker: String,
    pub owner: i64,
    pub trusted: bool,
    pub provider: Provider,
    pub proof: String,
    pub due: i64,
}

#[derive(Deserialize, Serialize)]
pub struct Task {
    pub kind: Kind,
    pub invited: Option<String>,
    pub exclusive_until: i64,
    pub attempts: u8,
    pub holder: Option<Assignment>,
    pub answer: Option<Answer>,
}

impl Task {
    pub fn new(kind: Kind, invited: Option<String>, now: i64, cfg: &Config) -> Self {
        Self {
            kind,
            invited,
            exclusive_until: now + cfg.invitation_seconds,
            attempts: 0,
            holder: None,
            answer: None,
        }
    }

    fn offered_to(&self, name: &str, now: i64) -> bool {
        self.answer.is_none()
            && self.holder.is_none()
            && (now >= self.exclusive_until || self.invited.as_deref().is_none_or(|id| name == id))
    }
}

#[derive(Deserialize, Serialize)]
pub struct Case {
    pub subject: Subject,
    pub intake: Intake,
    pub state: State,
    pub reason: String,
    pub suite: String,
    pub tasks: Vec<Task>,
}

impl Case {
    pub fn from_event(
        event: Event,
        cfg: &Config,
        project: &Project,
        now: i64,
        available: impl Fn(&str) -> Result<bool>,
    ) -> Result<Self> {
        let state = match event.intake {
            Intake::Open => State::Active,
            Intake::Closed => State::Closed,
            Intake::Draft => State::Draft,
            Intake::Merged => State::Merged,
            Intake::Rejected => State::Rejected,
        };
        let mut case = Self {
            subject: event.subject,
            intake: event.intake,
            state,
            reason: event.violations.join(", "),
            suite: project.suite.clone(),
            tasks: vec![],
        };
        if state == State::Active {
            let mut eligible = false;
            let mut candidates = Vec::new();
            for name in &project.managers {
                if case.can_start(Kind::Plan, name, cfg, project) {
                    eligible = true;
                    if available(name)? {
                        candidates.push(name.clone());
                    }
                }
            }
            if eligible {
                // When everyone is busy or paused, leave the invitation open.
                let invitation = auth::draw(&candidates)?;
                case.tasks.push(Task::new(Kind::Plan, invitation, now, cfg));
            } else {
                case.stop("No independent team for the required roles");
            }
        }
        Ok(case)
    }

    pub fn stop(&mut self, reason: &str) {
        self.state = State::Manual;
        self.reason = reason.into();
    }

    pub fn task(&self, kind: Kind) -> Option<&Task> {
        self.tasks.iter().find(|t| t.kind == kind)
    }

    pub fn result(&self, kind: Kind) -> Option<&Output> {
        self.task(kind)?.answer.as_ref().map(|a| &a.output)
    }

    pub fn evidence(&self) -> Vec<Evidence> {
        self.tasks
            .iter()
            .filter_map(|t| {
                let a = t.holder.as_ref()?;
                Some(Evidence {
                    worker: a.worker.clone(),
                    kind: t.kind,
                    trusted: a.trusted,
                    answer: t.answer.clone()?,
                })
            })
            .collect()
    }

    fn eligible(&self, kind: Kind, name: &str, cfg: &Config, p: &Project) -> bool {
        let Some(w) = cfg.workers.get(name) else {
            return false;
        };
        let trusted = p.trusted.contains(name);
        if !p.members.contains(name)
            || w.owner_id == self.subject.author_id
            || p.repository_id != self.subject.repository_id
            || p.suite != self.suite
        {
            return false;
        }
        // The manager may return to decide. All other roles require independent owners.
        for task in &self.tasks {
            if task.kind != kind
                && !matches!(
                    (kind, task.kind),
                    (Kind::Decide, Kind::Plan) | (Kind::Plan, Kind::Decide)
                )
                && task.holder.as_ref().is_some_and(|h| h.owner == w.owner_id)
            {
                return false;
            }
        }
        match kind {
            Kind::Plan | Kind::Decide => {
                p.managers.contains(name) && trusted && w.agent() && w.level == 3
            }
            Kind::Review => trusted && w.agent() && w.level >= 2,
            Kind::Work => {
                w.agent()
                    && matches!(self.result(Kind::Plan), Some(Output::PlanIssue {min_level, trusted_only})
                if w.level >= *min_level && (!trusted_only || trusted))
            }
            Kind::Test | Kind::Replicate | Kind::Confirm => {
                !w.agent()
                    && w.suites.contains(&self.suite)
                    && if kind != Kind::Replicate {
                        trusted
                    } else {
                        p.community_tests && !trusted
                    }
            }
        }
    }

    // A manager who also owns the only trusted test node cannot coordinate this PR.
    fn has_review_team(&self, manager: i64, cfg: &Config, p: &Project) -> bool {
        let mut reviewers = std::collections::BTreeSet::new();
        let mut testers = std::collections::BTreeSet::new();
        for name in &p.trusted {
            let Some(w) = cfg.workers.get(name) else {
                continue;
            };
            if w.owner_id == manager || w.daily_claims == 0 {
                continue;
            }
            if self.eligible(Kind::Review, name, cfg, p) {
                reviewers.insert(w.owner_id);
            }
            if self.eligible(Kind::Test, name, cfg, p) {
                testers.insert(w.owner_id);
            }
        }
        !reviewers.is_empty() && !testers.is_empty() && reviewers.union(&testers).nth(1).is_some()
    }

    // Changes to the daily cap apply only to new claims.
    fn can_start(&self, kind: Kind, name: &str, cfg: &Config, p: &Project) -> bool {
        let Some(w) = cfg.workers.get(name) else {
            return false;
        };
        if w.daily_claims == 0 || !self.eligible(kind, name, cfg, p) {
            return false;
        }
        if kind == Kind::Plan && self.subject.pull.is_some() {
            return self.has_review_team(w.owner_id, cfg, p);
        }
        // A community identity must not occupy a slot needed by its trusted owner.
        if kind == Kind::Replicate {
            return !p.trusted.iter().any(|id| {
                cfg.workers
                    .get(id)
                    .is_some_and(|member| member.owner_id == w.owner_id)
            });
        }
        let other = match kind {
            Kind::Review => Kind::Test,
            Kind::Test => Kind::Review,
            _ => return true,
        };
        // Leave an independent candidate for the other role until someone claims it.
        self.task(other).is_some_and(|task| task.holder.is_some())
            || p.trusted.iter().any(|id| {
                cfg.workers.get(id).is_some_and(|candidate| {
                    candidate.owner_id != w.owner_id && candidate.daily_claims > 0
                }) && self.eligible(other, id, cfg, p)
            })
    }

    fn reviewers(&self, cfg: &Config, p: &Project) -> Vec<String> {
        p.trusted
            .iter()
            .filter(|n| self.can_start(Kind::Review, n, cfg, p))
            .cloned()
            .collect()
    }

    pub fn claim(
        &mut self,
        id: i64,
        name: &str,
        kinds: &[Kind],
        cfg: &Config,
        p: &Project,
        now: i64,
    ) -> Result<Option<Grant>> {
        if self.state != State::Active {
            return Ok(None);
        }
        let kind = self
            .tasks
            .iter()
            .find(|task| {
                (kinds.is_empty() || kinds.contains(&task.kind))
                    && task.offered_to(name, now)
                    && self.can_start(task.kind, name, cfg, p)
            })
            .map(|t| t.kind);
        let Some(kind) = kind else {
            return Ok(None);
        };
        let token = auth::secret()?;
        let expires_at = now + cfg.lease_seconds;
        let w = cfg.worker(name)?;
        let task = self
            .tasks
            .iter_mut()
            .find(|t| t.kind == kind)
            .context("Task missing")?;
        task.attempts += 1;
        task.holder = Some(Assignment {
            worker: name.to_owned(),
            owner: w.owner_id,
            provider: w.provider,
            trusted: p.trusted.contains(name),
            proof: auth::fingerprint(token.as_bytes()),
            due: expires_at,
        });
        let pr = self.subject.pull.is_some();
        let job = Job {
            kind,
            subject: self.subject.clone(),
            reviewers: if pr && kind == Kind::Plan {
                self.reviewers(cfg, p)
            } else {
                vec![]
            },
            suite: pr.then(|| self.suite.clone()),
            reports: self
                .evidence()
                .into_iter()
                .filter(|e| {
                    kind == Kind::Decide
                        || (e.kind == Kind::Plan && matches!(kind, Kind::Work | Kind::Review))
                })
                .collect(),
        };
        Ok(Some(Grant {
            receipt: Receipt {
                case_id: id,
                kind,
                token,
            },
            expires_at,
            job,
        }))
    }

    fn authentic(&self, name: &str, receipt: &Receipt) -> Result<&Task> {
        let task = self
            .task(receipt.kind)
            .ok_or(Fault(409, "Task is not assigned"))?;
        ensure!(
            task.holder.as_ref().is_some_and(|a| {
                a.worker == name && a.proof == auth::fingerprint(receipt.token.as_bytes())
            }),
            Fault(409, "Lease is stale or belongs to another worker")
        );
        Ok(task)
    }
}
