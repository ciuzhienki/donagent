//! Who can claim an issue, and whether a claim is good enough for a run.
use anyhow::{Context as _, Result, bail, ensure};

use super::{Contributor, Issue, Item};
use crate::{claim::Claims, policy::Policy};

impl Contributor {
    /// The claims, which count only if the policy asks for them.
    pub(super) fn claims(&self) -> Result<Claims> {
        let path = self.claims.as_deref();
        Claims::read(path.context("the claims are missing")?)
    }

    /// Checks that the contributor has claimed the issue, for long enough to finish a run. Whoever a maintainer assigned needs no claim.
    pub(super) fn claimed(&self, issue: &Issue, policy: &Policy) -> Result<bool> {
        let assigned = issue.assignees.nodes.iter().any(|actor| self.is(actor));
        if policy.claim.is_none() || self.rehearse || assigned {
            return Ok(false);
        }
        let claims = self.claims()?;
        let claim = claims.on(issue.number, self.now).context(
            "nobody has claimed the issue, so comment `/donagent take` on it before you start a run",
        )?;
        let left = claim.until.saturating_sub(self.now) / 60;
        ensure!(
            claim.holder == self.actor_id,
            "someone else has claimed the issue for {left} more minutes"
        );
        ensure!(
            left >= 2 * policy.limits.minutes,
            "your claim ends in {left} minutes, and the agent and the tests may need {}",
            2 * policy.limits.minutes
        );
        Ok(true)
    }

    /// Decides whether the contributor can claim the issue that they want, and tells when the claim ends. The rules for a run apply too, so that nobody claims what they cannot work on.
    pub fn take(&self, items: &[Item], policy: &Policy) -> Result<u64> {
        let hours = policy
            .claim
            .context("no issue here needs a claim, so just start a run")?;
        let Some(Item::Issue(issue)) = items.first() else {
            bail!("only an issue can be claimed");
        };
        if let Some(reason) = self.full(policy) {
            bail!("{reason}");
        }
        self.issue(issue, &policy.label, false)?;
        ensure!(
            issue.assignees.nodes.is_empty(),
            "a maintainer assigned it to you, so you need no claim"
        );
        let (claims, now) = (self.claims()?, self.now);
        if let Some(claim) = claims.on(issue.number, now) {
            let who = if claim.holder == self.actor_id {
                "you have"
            } else {
                "someone else has"
            };
            let left = claim.until.saturating_sub(now) / 60;
            bail!("{who} claimed it for {left} more minutes");
        }
        if let Some(claim) = claims.of(self.actor_id, now) {
            bail!(
                "you have a claim on issue {}, so finish that one or give it back",
                claim.issue
            );
        }
        ensure!(
            !claims.rests(issue.number, self.actor_id, now),
            "you had it before, so others go first for a day"
        );
        Ok(now.saturating_add(hours.saturating_mul(3600)))
    }
}
