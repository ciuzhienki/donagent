use anyhow::{Result, ensure};
use rusqlite::{Transaction, params};
use serde_json::{Value, json};

use super::{Hub, audit, load, midnight, save};
use crate::{
    case::Case,
    config::Project,
    protocol::{Claim, Fault, Grant, Receipt, Report},
};

impl Hub {
    fn expire(&self, tx: &Transaction<'_>, now: i64) -> Result<()> {
        let mut query =
            tx.prepare("SELECT DISTINCT case_id FROM claims WHERE finished IS NULL AND due<=?1")?;
        let stale = query
            .query_map([now], |r| r.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for id in stale {
            let mut case = load(tx, id)?;
            if case.refresh(&self.config, now) {
                save(tx, id, &case, now)?;
                audit(tx, id, now, "coordinator", "expired")?;
            }
        }
        tx.execute(
            "UPDATE claims SET finished=?1 WHERE due<=?1 AND finished IS NULL",
            [now],
        )?;
        Ok(())
    }

    // Start with the project served least recently today, counting expired and released leases.
    fn projects_for<'a>(
        &'a self,
        tx: &Transaction<'_>,
        name: &str,
        req: &Claim,
        now: i64,
    ) -> Result<Vec<(i64, &'a str, &'a Project)>> {
        let mut projects = Vec::new();
        let mut statement = tx.prepare(
            "SELECT count(*), coalesce(max(id),0) FROM claims WHERE repo=?1 AND started>=?2",
        )?;
        for (repo, p) in &self.config.projects {
            if !p.members.contains(name) || req.repo.as_ref().is_some_and(|r| r != repo) {
                continue;
            }
            let (used, last): (u32, i64) = statement
                .query_row(params![repo, midnight(now)], |row| {
                    Ok((row.get(0)?, row.get(1)?))
                })?;
            if used < p.daily_claims {
                projects.push((last, repo.as_str(), p));
            }
        }
        projects.sort_by_key(|(last, _, _)| *last);
        Ok(projects)
    }

    pub fn claim(&self, name: &str, req: &Claim, now: i64) -> Result<Option<Grant>> {
        if let Some(repo) = &req.repo {
            ensure!(
                self.config
                    .projects
                    .get(repo)
                    .is_some_and(|p| p.members.contains(name)),
                Fault(403, "Project not available")
            );
        }
        let worker = self.config.worker(name)?;
        self.write(|tx| {
            self.expire(tx, now)?;
            if !super::has_capacity(tx, name, worker, now)? {
                return Ok(None);
            }
            let mut query = tx.prepare(
                "SELECT id, snapshot FROM cases
                 WHERE current=1 AND state='active' AND repo=?1 ORDER BY id",
            )?;
            for (_, repo, p) in self.projects_for(tx, name, req, now)? {
                let mut rows = query.query([repo])?;
                while let Some(row) = rows.next()? {
                    let id = row.get(0)?;
                    let snapshot: String = row.get(1)?;
                    let mut case: Case = serde_json::from_str(&snapshot)?;
                    let Some(grant) = case.claim(id, name, &req.kinds, &self.config, p, now)?
                    else {
                        continue;
                    };
                    drop(rows);
                    let kind = serde_json::to_string(&grant.job.kind)?;
                    tx.execute(
                        "INSERT INTO claims(case_id,repo,worker,kind,started,due)
                         VALUES(?1,?2,?3,?4,?5,?6)",
                        params![id, repo, name, kind, now, grant.expires_at],
                    )?;
                    save(tx, id, &case, now)?;
                    audit(tx, id, now, name, &format!("claim {:?}", grant.job.kind))?;
                    return Ok(Some(grant));
                }
            }
            Ok(None)
        })
    }

    pub fn submit(&self, name: &str, report: &Report, now: i64) -> Result<Value> {
        self.write(|tx| {
            let id = report.receipt.case_id;
            let mut case = load(tx, id)?;
            let p = self
                .config
                .projects
                .get(&case.subject.repo)
                .ok_or(Fault(403, "Project disabled"))?;
            let live = self.credentials.merge.contains_key(&case.subject.repo);
            let fresh = case.report(name, report, &self.config, p, now, live)?;
            if fresh {
                finish(tx, name, &report.receipt, now, "submit")?;
                save(tx, id, &case, now)?;
            }
            Ok(json!({"case_id":id, "status":case.state, "duplicate":!fresh, "reason":case.reason}))
        })
    }

    pub fn release(&self, name: &str, receipt: &Receipt, now: i64) -> Result<Value> {
        self.write(|tx| {
            let mut case = load(tx, receipt.case_id)?;
            case.release(name, receipt, &self.config, now)?;
            finish(tx, name, receipt, now, "release")?;
            save(tx, receipt.case_id, &case, now)?;
            Ok(json!({"status":case.state}))
        })
    }
}

fn finish(
    tx: &Transaction<'_>,
    name: &str,
    receipt: &Receipt,
    now: i64,
    action: &str,
) -> Result<()> {
    let count = tx.execute(
        "UPDATE claims SET finished=?1 WHERE case_id=?2 AND kind=?3 AND worker=?4
         AND finished IS NULL AND due>?1",
        params![
            now,
            receipt.case_id,
            serde_json::to_string(&receipt.kind)?,
            name
        ],
    )?;
    ensure!(count == 1, Fault(409, "Lease is no longer active"));
    audit(
        tx,
        receipt.case_id,
        now,
        name,
        &format!("{action} {:?}", receipt.kind),
    )
}
