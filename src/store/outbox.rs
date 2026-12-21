use anyhow::Result;
use rusqlite::{OptionalExtension, params};

use super::{Hub, audit, load, save};
use crate::{
    case::{Case, State},
    intake::Subject,
    protocol::{Action, Kind, Output},
};

pub struct Pending {
    pub id: i64,
    pub subject: Subject,
    generation: i64,
}

impl Hub {
    fn authorized(&self, case: &Case) -> bool {
        self.credentials.merge.contains_key(&case.subject.repo)
            && self
                .config
                .projects
                .get(&case.subject.repo)
                .is_some_and(|p| case.gates_pass(&self.config, p))
            && matches!(
                case.result(Kind::Decide),
                Some(Output::Decision {
                    action: Action::Merge
                })
            )
    }

    // Verifying is read-only and can be reclaimed. Sending may have reached GitHub.
    pub fn next_merge(&self, now: i64) -> Result<Option<Pending>> {
        self.write(|tx| {
            let row = tx
                .query_row(
                    "SELECT id, fence FROM cases WHERE current=1 AND (state='queued'
                 OR (state IN ('verifying','sending') AND touched<=?1)) ORDER BY id LIMIT 1",
                    [now - 120],
                    |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
                )
                .optional()?;
            let Some((id, fence)) = row else {
                return Ok(None);
            };
            let mut case = load(tx, id)?;
            if case.state == State::Sending {
                case.state = State::Uncertain;
                case.reason = "Interrupted during merge. Check GitHub before retrying".into();
            } else if !self.authorized(&case) {
                case.stop("Merge authorization changed");
            } else {
                case.state = State::Verifying;
            }
            save(tx, id, &case, now)?;
            audit(tx, id, now, "coordinator", &format!("{:?}", case.state))?;
            tx.execute("UPDATE cases SET fence=fence+1 WHERE id=?1", [id])?;
            Ok((case.state == State::Verifying).then_some(Pending {
                id,
                subject: case.subject,
                generation: fence + 1,
            }))
        })
    }

    pub fn move_merge(
        &self,
        job: &Pending,
        expected: State,
        next: State,
        reason: &str,
        now: i64,
    ) -> Result<bool> {
        self.write(|tx| {
            let valid: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM cases WHERE id=?1 AND current=1 AND fence=?2)",
                params![job.id, job.generation],
                |r| r.get(0),
            )?;
            if !valid {
                return Ok(false);
            }
            let mut case = load(tx, job.id)?;
            if case.state != expected || case.subject != job.subject {
                return Ok(false);
            }
            if next == State::Sending && !self.authorized(&case) {
                case.stop("Merge no longer authorized");
            } else {
                case.state = next;
                case.reason = reason.to_owned();
            }
            save(tx, job.id, &case, now)?;
            audit(tx, job.id, now, "coordinator", &format!("{:?}", case.state))?;
            Ok(case.state == next)
        })
    }
}
