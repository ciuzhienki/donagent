use std::{path::Path, sync::Mutex, time::Duration};

use anyhow::{Context, Result, anyhow, ensure};
use rusqlite::{
    Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior, params,
};
use serde_json::{Value, json};

use crate::{
    auth::{self, Credentials},
    case::{Case, State},
    config::Config,
    intake::{self, Event, Intake},
    protocol::Fault,
};

mod outbox;
mod queue;
mod schema;

pub struct Hub {
    pub config: Config,
    pub credentials: Credentials,
    db: Mutex<Connection>,
}

impl Hub {
    pub fn open(path: &Path, config: Config, credentials: Credentials) -> Result<Self> {
        let db = if path == Path::new(":memory:") {
            Connection::open_in_memory()?
        } else {
            let mut new = std::fs::OpenOptions::new();
            new.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                new.mode(0o600);
            }
            if let Err(e) = new.open(path)
                && e.kind() != std::io::ErrorKind::AlreadyExists
            {
                return Err(e.into());
            }
            Connection::open_with_flags(
                path,
                OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
            )?
        };
        db.busy_timeout(Duration::from_secs(4))?;
        let version: i64 = db.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        ensure!(matches!(version, 0 | 1), "Unsupported database schema");
        db.execute_batch(schema::SCHEMA)?;
        Ok(Self {
            config,
            credentials,
            db: Mutex::new(db),
        })
    }

    fn write<T>(&self, f: impl FnOnce(&Transaction<'_>) -> Result<T>) -> Result<T> {
        let mut db = self
            .db
            .lock()
            .map_err(|_| anyhow!("Database lock failed"))?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let result = f(&tx)?;
        tx.commit()?;
        Ok(result)
    }

    pub fn webhook(
        &self,
        delivery: &str,
        event: &str,
        signature: &str,
        body: &[u8],
        now: i64,
    ) -> Result<Value> {
        ensure!(
            self.credentials.valid_signature(signature, body),
            Fault(401, "Invalid webhook signature")
        );
        ensure!(
            (1..=80).contains(&delivery.len())
                && delivery
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-'),
            Fault(400, "Invalid delivery ID")
        );
        let Some(input) =
            intake::parse(event, body).map_err(|_| Fault(422, "Invalid public GitHub event"))?
        else {
            return Ok(json!({"status":"ignored"}));
        };
        let project = self
            .config
            .projects
            .get(&input.subject.repo)
            .filter(|p| p.repository_id == input.subject.repository_id)
            .ok_or(Fault(403, "Unknown project"))?;
        let delivery = format!("{}/{}", input.subject.repo, delivery);
        let digest = auth::fingerprint(body);
        self.write(|tx| {
            let fresh = tx.execute(
                "INSERT OR IGNORE INTO deliveries VALUES (?1,?2,?3)",
                params![delivery, digest, now],
            )?;
            if fresh == 0 {
                return Ok(json!({"status":"duplicate"}));
            }
            let previous: Option<i64> = tx
                .query_row(
                    "SELECT id FROM cases WHERE repo=?1 AND number=?2 AND current=1",
                    params![input.subject.repo, input.subject.number],
                    |row| row.get(0),
                )
                .optional()?;
            let mut ambiguous = false;
            if let Some(id) = previous {
                let old = load(tx, id)?;
                if outdated(&old, &input) {
                    return Ok(json!({"status":"stale","case_id":id}));
                }
                ambiguous =
                    old.subject.updated == input.subject.updated && input.intake == Intake::Open;
                tx.execute("UPDATE cases SET current=0 WHERE id=?1", [id])?;
                tx.execute(
                    "UPDATE claims SET finished=?1 WHERE case_id=?2 AND finished IS NULL",
                    [now, id],
                )?;
                audit(tx, id, now, "github", "superseded")?;
            }
            let checks = input.violations.clone();
            let mut case = Case::from_event(input, &self.config, project, now, |name| {
                has_capacity(tx, name, self.config.worker(name)?, now)
            })?;
            if ambiguous {
                case.stop("Two revisions have the same GitHub timestamp");
            }
            tx.execute(
                "INSERT INTO cases(snapshot,touched) VALUES (?1,?2)",
                params![serde_json::to_string(&case)?, now],
            )?;
            let id = tx.last_insert_rowid();
            audit(tx, id, now, "github", "received")?;
            Ok(json!({"case_id":id,"status":case.state,"violations":checks}))
        })
    }

    pub fn budget(&self, name: &str, limit: u32) -> Result<Value> {
        let worker = self.config.worker(name)?;
        ensure!(
            limit <= worker.daily_claims,
            Fault(422, "Requested budget exceeds the configured maximum")
        );
        self.write(|tx| {
            tx.execute(
                "INSERT INTO offers(worker,owner,daily_claims) VALUES (?1,?2,?3)
                 ON CONFLICT(worker) DO UPDATE SET owner=excluded.owner,daily_claims=excluded.daily_claims",
                params![name,worker.owner_id,limit],
            )?;
            Ok(json!({"daily_claims":limit}))
        })
    }

    pub fn me(&self, name: &str, now: i64) -> Result<Value> {
        let w = self.config.worker(name)?;
        let db = self
            .db
            .lock()
            .map_err(|_| anyhow!("Database lock failed"))?;
        let used: u32 = db.query_row(
            "SELECT count(*) FROM claims WHERE worker=?1 AND started>=?2",
            params![name, midnight(now)],
            |r| r.get(0),
        )?;
        let cap = daily_limit(&db, name, w)?;
        let projects = self
            .config
            .projects
            .iter()
            .filter(|(_, p)| p.members.contains(name))
            .map(|(repo, p)| {
                json!({
                    "repo": repo,
                    "trusted": p.trusted.contains(name),
                    "manager": p.managers.contains(name),
                    "suite": p.suite,
                    "community_tests": p.community_tests,
                })
            })
            .collect::<Vec<_>>();
        Ok(json!({
            "worker": name, "provider": w.provider, "model_hint": w.model_hint,
            "level": w.level, "suites": w.suites, "projects": projects,
            "maximum": w.daily_claims, "daily_claims": cap, "remaining": cap.saturating_sub(used)
        }))
    }

    pub fn status(&self, name: &str, id: i64) -> Result<Value> {
        let db = self
            .db
            .lock()
            .map_err(|_| anyhow!("Database lock failed"))?;
        let case = load(&db, id)?;
        let p = self
            .config
            .projects
            .get(&case.subject.repo)
            .filter(|p| p.repository_id == case.subject.repository_id && p.members.contains(name))
            .ok_or(Fault(404, "Unknown case"))?;
        let manager = p.managers.contains(name);
        let owner = self.config.worker(name)?.owner_id;
        ensure!(
            manager
                || case.tasks.iter().any(|t| t
                    .holder
                    .as_ref()
                    .is_some_and(|a| a.worker == name && a.owner == owner)),
            Fault(404, "Unknown case")
        );
        view(&db, id, &case, manager)
    }
}

fn daily_limit(db: &Connection, name: &str, worker: &crate::config::Worker) -> Result<u32> {
    let maximum = worker.daily_claims;
    let offer: Option<u32> = db
        .query_row(
            "SELECT daily_claims FROM offers WHERE worker=?1 AND owner=?2",
            params![name, worker.owner_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(maximum.min(offer.unwrap_or(maximum)))
}

fn has_capacity(
    db: &Connection,
    name: &str,
    worker: &crate::config::Worker,
    now: i64,
) -> Result<bool> {
    let busy: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM claims WHERE worker=?1 AND finished IS NULL AND due>?2)",
        params![name, now],
        |r| r.get(0),
    )?;
    if busy {
        return Ok(false);
    }
    let used: u32 = db.query_row(
        "SELECT count(*) FROM claims WHERE worker=?1 AND started>=?2",
        params![name, midnight(now)],
        |r| r.get(0),
    )?;
    Ok(used < daily_limit(db, name, worker)?)
}

fn midnight(now: i64) -> i64 {
    now - now.rem_euclid(86400)
}

fn outdated(old: &Case, input: &Event) -> bool {
    old.subject.updated > input.subject.updated
        || (old.subject.updated == input.subject.updated
            && (old.subject == input.subject && old.intake == input.intake
                || matches!(old.intake, Intake::Merged | Intake::Closed)
                    && !matches!(input.intake, Intake::Merged)))
}

fn audit(tx: &Transaction<'_>, id: i64, now: i64, actor: &str, action: &str) -> Result<()> {
    tx.execute(
        "INSERT INTO history(case_id,at,actor,action) VALUES(?1,?2,?3,?4)",
        params![id, now, actor, action],
    )?;
    Ok(())
}

fn load(db: &Connection, id: i64) -> Result<Case> {
    let snapshot: String = db
        .query_row(
            "SELECT snapshot FROM cases WHERE id=?1 AND current=1",
            [id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or(Fault(409, "Unknown or superseded case"))?;
    Ok(serde_json::from_str(&snapshot)?)
}

fn save(tx: &Transaction<'_>, id: i64, case: &Case, now: i64) -> Result<()> {
    let rows = tx.execute(
        "UPDATE cases SET snapshot=?1, touched=?2 WHERE id=?3 AND current=1",
        params![serde_json::to_string(case)?, now, id],
    )?;
    ensure!(rows == 1, Fault(409, "Case changed"));
    if case.state != State::Active {
        tx.execute(
            "UPDATE claims SET finished=?1 WHERE case_id=?2 AND finished IS NULL",
            [now, id],
        )?;
    }
    Ok(())
}

fn view(db: &Connection, id: i64, case: &Case, details: bool) -> Result<Value> {
    let mut value = json!({"case_id":id, "repo":case.subject.repo,"number":case.subject.number,
        "state":case.state, "reason":case.reason, "pull":case.subject.pull});
    if details {
        let mut query =
            db.prepare("SELECT at, actor, action FROM history WHERE case_id=?1 ORDER BY id")?;
        let events = query
            .query_map([id], |r| {
                Ok(json!({
                    "at": r.get::<_, i64>(0)?,
                    "actor": r.get::<_, String>(1)?,
                    "action": r.get::<_, String>(2)?
                }))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let tasks: Vec<_> = case
            .tasks
            .iter()
            .map(|t| {
                json!({
                    "kind": t.kind, "invited": t.invited,
                    "exclusive_until": t.invited.as_ref().map(|_| t.exclusive_until),
                    "worker": t.holder.as_ref().map(|h| &h.worker),
                    "expires_at": t.holder.as_ref().filter(|_| t.answer.is_none()).map(|h| h.due),
                    "attempts": t.attempts, "done": t.answer.is_some()
                })
            })
            .collect();
        let obj = value.as_object_mut().context("Invalid view")?;
        obj.insert("subject".into(), json!(case.subject));
        obj.insert("tasks".into(), json!(tasks));
        obj.insert("reports".into(), json!(case.evidence()));
        obj.insert("history".into(), json!(events));
    }
    Ok(value)
}

pub fn inspect(path: &Path, id: Option<i64>) -> Result<Value> {
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    if let Some(id) = id {
        let (snapshot, current): (String, bool) = db
            .query_row(
                "SELECT snapshot,current FROM cases WHERE id=?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .context("Unknown case")?;
        let mut result = view(&db, id, &serde_json::from_str(&snapshot)?, true)?;
        result
            .as_object_mut()
            .context("Invalid case view")?
            .insert("current".into(), json!(current));
        return Ok(result);
    }
    let mut stmt =
        db.prepare("SELECT id,snapshot FROM cases WHERE current=1 ORDER BY id DESC LIMIT 100")?;
    let mut rows = stmt.query([])?;
    let mut list = vec![];
    while let Some(row) = rows.next()? {
        let snapshot: String = row.get(1)?;
        list.push(view(
            &db,
            row.get(0)?,
            &serde_json::from_str(&snapshot)?,
            false,
        )?);
    }
    Ok(json!(list))
}
