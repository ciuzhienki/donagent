use std::fmt;

use anyhow::{Result, ensure};
use clap::ValueEnum;
use serde::{Deserialize, Serialize};

use crate::intake::Subject;
use syndic_check::safe_text;

#[derive(Debug)]
pub struct Fault(pub u16, pub &'static str);

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.1)
    }
}

impl std::error::Error for Fault {}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, ValueEnum)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Plan,
    Work,
    Review,
    Test,
    Replicate,
    Confirm,
    Decide,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Budget {
    pub daily_claims: u32,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Claim {
    pub repo: Option<String>,
    #[serde(default)]
    pub kinds: Vec<Kind>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub case_id: i64,
    pub kind: Kind,
    pub token: String,
}

#[derive(Deserialize, Serialize)]
pub struct Grant {
    pub receipt: Receipt,
    pub expires_at: i64,
    pub job: Job,
}

#[derive(Deserialize, Serialize)]
pub struct Job {
    pub kind: Kind,
    pub subject: Subject,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reviewers: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suite: Option<String>,
    pub reports: Vec<Evidence>,
}

#[derive(Deserialize, Serialize)]
pub struct Evidence {
    pub worker: String,
    pub kind: Kind,
    pub trusted: bool,
    pub answer: Answer,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub receipt: Receipt,
    pub answer: Answer,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    pub summary: String,
    pub output: Output,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Output {
    PlanIssue {
        min_level: u8,
        trusted_only: bool,
    },
    PlanPull {
        reviewer: String,
    },
    Proposal {
        pull_number: Option<i64>,
        patch: Option<String>,
    },
    Review {
        approved: bool,
    },
    Test {
        suite: String,
        passed: bool,
    },
    Decision {
        action: Action,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Manual,
    AcceptProposal,
    RequestChanges,
    Merge,
}

impl Answer {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.summary.trim().chars().count() >= 4
                && self.summary.chars().count() <= 2000
                && safe_text(&self.summary),
            Fault(422, "Use a safe summary with 4 to 2000 characters")
        );
        match &self.output {
            Output::PlanIssue { min_level, .. } => {
                ensure!((1..=3).contains(min_level), Fault(422, "Invalid level"))
            }
            Output::Proposal { pull_number, patch } => {
                ensure!(
                    pull_number.is_none_or(|n| n > 0),
                    Fault(422, "Invalid pull number")
                );
                ensure!(
                    patch
                        .as_ref()
                        .is_none_or(|s| s.len() <= 32000 && safe_text(s)),
                    Fault(422, "Invalid patch")
                );
            }
            _ => {}
        }
        Ok(())
    }
}
