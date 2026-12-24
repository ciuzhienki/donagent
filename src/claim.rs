//! Claims on issues, so that two people do not work on the same one, and nobody keeps one without working on it. A claim is a comment of Intake that names a person and a time. It ends on its own, without anything that has to run then.
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use serde::Deserialize;

/// How long someone waits before they can claim an issue again that they had before, in seconds. Others go first in this time.
pub const WAIT: u64 = 24 * 3600;

/// A claim, as `scripts/claims` reads it from the comments. Times are in seconds since 1970.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Claim {
    pub issue: u64,
    /// The number of the comment.
    pub id: u64,
    /// The number of the person on GitHub.
    pub holder: u64,
    pub from: u64,
    pub until: u64,
}

/// The claims that count, from the first to the last.
#[derive(Debug, Default)]
pub struct Claims(Vec<Claim>);

impl Claims {
    pub fn read(path: &Path) -> Result<Self> {
        let text = std::fs::read(path)
            .with_context(|| format!("cannot read the claims in {}", path.display()))?;
        Ok(Self::new(serde_json::from_slice(&text)?))
    }

    /// Two runs of Intake can answer two people at once. The first comment counts, and so does the first of two claims of one person.
    fn new(mut all: Vec<Claim>) -> Self {
        all.sort_unstable_by_key(|claim| (claim.from, claim.id));
        let mut counted: Vec<Claim> = Vec::new();
        for claim in all {
            let taken = counted.iter().any(|other| {
                (other.issue == claim.issue || other.holder == claim.holder)
                    && claim.from < other.until
            });
            if !taken {
                counted.push(claim);
            }
        }
        Self(counted)
    }

    /// The claim that keeps others from an issue now.
    pub fn on(&self, issue: u64, now: u64) -> Option<&Claim> {
        let mut running = self.0.iter().filter(|claim| now < claim.until);
        running.find(|claim| claim.issue == issue)
    }

    /// The issue that a person has now.
    pub fn of(&self, holder: u64, now: u64) -> Option<&Claim> {
        let mut running = self.0.iter().filter(|claim| now < claim.until);
        running.find(|claim| claim.holder == holder)
    }

    /// Whether a claim of this person on the issue ended a short time ago.
    pub fn rests(&self, issue: u64, holder: u64, now: u64) -> bool {
        self.0.iter().any(|claim| {
            claim.issue == issue && claim.holder == holder && now < claim.until.saturating_add(WAIT)
        })
    }
}

#[derive(clap::Args)]
pub struct Options {
    /// The claims, as scripts/claims prints them
    #[arg(long)]
    claims: PathBuf,
    /// The time, in seconds since 1970
    #[arg(long)]
    now: u64,
    issue: u64,
}

/// Prints the numbers of the comment and of the person whose claim on an issue counts now, or nothing.
pub fn run(options: &Options) -> Result<()> {
    if let Some(claim) = Claims::read(&options.claims)?.on(options.issue, options.now) {
        println!("{} {}", claim.id, claim.holder);
    }
    Ok(())
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Claims in the order of their comments, each as an issue, a person, a start, and an end.
    pub fn claims(all: &[(u64, u64, u64, u64)]) -> Claims {
        let all = (1..).zip(all);
        Claims::new(
            all.map(|(id, &(issue, holder, from, until))| Claim {
                issue,
                id,
                holder,
                from,
                until,
            })
            .collect(),
        )
    }

    #[test]
    fn the_first_of_two_claims_counts() {
        for (second, counts) in [
            // Another person on the same issue, at the same second, later, and after the end.
            ((7, 4, 100, 200), false),
            ((7, 4, 199, 300), false),
            ((7, 4, 200, 300), true),
            // The same person on another issue.
            ((8, 3, 150, 300), false),
            ((8, 3, 200, 300), true),
            // Someone else on another issue.
            ((8, 4, 150, 300), true),
        ] {
            let claims = claims(&[(7, 3, 100, 200), second]);
            assert_eq!(claims.0.len() == 2, counts, "{second:?}");
        }
        // One that did not count shuts out nobody.
        let claims = claims(&[(7, 3, 100, 200), (7, 4, 150, 400), (7, 5, 250, 350)]);
        assert_eq!(claims.on(7, 300).unwrap().holder, 5);
    }

    #[test]
    fn a_claim_ends_on_its_own() {
        let claims = claims(&[(7, 3, 100, 200)]);
        assert!(claims.on(7, 199).is_some() && claims.of(3, 199).is_some());
        assert!(claims.on(7, 200).is_none() && claims.of(3, 200).is_none());
        assert!(claims.on(8, 150).is_none() && claims.of(4, 150).is_none());
        assert!(claims.rests(7, 3, 199 + WAIT) && !claims.rests(7, 3, 200 + WAIT));
        assert!(!claims.rests(7, 4, 200) && !claims.rests(8, 3, 200));
    }
}
