//! What the owner of a repository accepts, as `.github/donagent.toml` on its default branch says.
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use anyhow::{Context as _, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{
    change::sha256,
    gate::LEAST_TOKENS,
    job::{Job, Registered},
    provider::Provider,
};

mod efforts;
mod models;

/// How well the origin of a change is known, from least to most.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Evidence {
    /// Nothing but the word of the author.
    Reported,
    /// A run of the workflow in this repository left the record, which people who can write here could forge.
    Recorded,
    /// GitHub signed the record for a run of an approved workflow.
    #[default]
    Attested,
}

impl Evidence {
    pub fn name(self) -> &'static str {
        match self {
            Self::Reported => "reported",
            Self::Recorded => "recorded",
            Self::Attested => "attested",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    /// Whether agents may work on issues.
    #[serde(default = "yes")]
    pub open: bool,
    /// Whether a maintainer must label each issue before model work can start.
    #[serde(default = "yes")]
    pub require_label: bool,
    /// Intake marks agent pull requests with this label. It can also open issues to agents.
    #[serde(default = "label")]
    pub label: String,
    /// How many hours a claim on an issue lasts. Without it, nobody has to claim one before a run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claim: Option<u64>,
    /// Whether the workflow Submit opens the pull requests, so that contributors need no fork.
    #[serde(default)]
    pub submit: bool,
    /// Whether Intake also checks the text of what people write, with or without an agent.
    #[serde(default)]
    pub text: bool,
    /// The least evidence that a pull request needs to pass.
    #[serde(default)]
    pub evidence: Evidence,
    /// Whether a pull request without any sign of an agent passes. The least evidence is only for the others.
    #[serde(default = "yes")]
    pub ordinary: bool,
    /// Commits of the workflow whose signed records count, besides the one that Intake itself runs from and the versions before it.
    #[serde(default)]
    pub workflows: Vec<String>,
    /// Commits of the workflow that Donagent has withdrawn, and why. Their records never count, and no policy can say so itself.
    #[serde(skip)]
    pub withdrawn: BTreeMap<String, String>,
    /// Models that may do any work here, all if empty. A final `*` stands for any ending.
    #[serde(default)]
    pub models: Vec<String>,
    /// These effort levels apply to all model work including advice.
    #[serde(default = "efforts::defaults")]
    pub efforts: Vec<crate::gate::Effort>,
    /// The providers whose answers count, all if empty. A run with any other one stops before it uses the key.
    #[serde(default)]
    pub providers: Vec<Provider>,
    /// What weaker models may do, if anything.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub simple: Option<Simple>,
    /// The only paths that agents may change. Hidden files, those that instruct agents, and those that others build with need a pattern with their name.
    #[serde(default = "everything")]
    pub allow: Vec<String>,
    /// Paths that agents may not change, besides the protected ones, even if they are among those above.
    #[serde(default)]
    pub deny: Vec<String>,
    /// Paths of tests. Intake shows what a change does to them, and Preflight runs them without the rest of the change.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tests: Vec<String>,
    /// The issue whose description lists the contributors, if any.
    #[serde(default)]
    pub board: Option<u64>,
    #[serde(default)]
    pub limits: Limits,
    /// What the duty agent may do besides listing facts, which needs no model.
    #[serde(default)]
    pub duty: Duty,
    /// Machines that a maintainer vouches for, by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub machines: BTreeMap<String, Registered>,
    /// Work for machines instead of agents, by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub jobs: BTreeMap<String, Job>,
    pub environment: Environment,
}

/// Work that a maintainer finds easy, and the models that may do nothing else.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Simple {
    /// The label required for weaker models even when other work needs none.
    pub label: String,
    pub models: Vec<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Limits {
    pub files: usize,
    pub lines: u64,
    /// The longest time for the agent, and for the tests.
    pub minutes: u64,
    /// How many open pull requests from agents one contributor may have before a run starts on another issue.
    pub pulls: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            files: 10,
            lines: 400,
            minutes: 30,
            pulls: 3,
        }
    }
}

/// Which pull requests may merge after a signed review and the checks.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Merge {
    #[default]
    Never,
    Donagent,
    Always,
}

/// Each of these is off until a maintainer turns it on.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Duty {
    /// Whether a model may read a pull request and write a first review.
    pub review: bool,
    pub request_review: bool,
    pub merge: Merge,
    /// The subset of allowed models for a review that can lead to a merge.
    pub review_models: Vec<String>,
    /// If present, only these models may review. They must be outside the list for implementation.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub review_only: Vec<String>,
    /// Whether a model may propose how to split an issue.
    pub split: bool,
    /// Whether the workflow may hand the advice to a job that posts it as a comment.
    pub comment: bool,
    /// The most tokens for one piece of advice.
    pub tokens: u64,
}

impl Default for Duty {
    fn default() -> Self {
        Self {
            review: false,
            request_review: false,
            merge: Merge::Never,
            review_models: Vec::new(),
            review_only: Vec::new(),
            split: false,
            comment: false,
            tokens: 200_000,
        }
    }
}

fn yes() -> bool {
    true
}

/// The label of a policy that names none.
pub const LABEL: &str = "donagent";

fn label() -> String {
    LABEL.into()
}

fn everything() -> Vec<String> {
    vec!["*".into()]
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Environment {
    /// The container image, with its digest.
    pub image: String,
    /// Whether a run also gets the files of the submodules, which agents cannot change.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub submodules: bool,
    /// Prepares the files with network access before an agent has touched them.
    #[serde(default)]
    pub setup: String,
    /// Tests the change without network access.
    pub test: String,
    #[serde(default)]
    pub variables: BTreeMap<String, String>,
}

impl Environment {
    /// The SHA-256 hash of all that decides how the tests run.
    pub fn digest(&self) -> Result<String> {
        Ok(sha256(serde_json::to_vec(self)?))
    }
}

#[derive(clap::Args)]
pub struct Tested {
    #[arg(long)]
    policy: PathBuf,
    /// The job whose check stands for the tests
    #[arg(long)]
    job: Option<String>,
}

/// Prints what the scripts need to test a change without an agent: the policy as in a plan, and the hash of the environment.
pub fn tested(options: &Tested) -> Result<()> {
    let mut policy = Policy::read(&options.policy)?;
    policy.environment = policy
        .environment(options.job.as_deref())
        .context("this repository has no such job")?;
    let digest = policy.environment.digest()?;
    println!("{}", json!({"policy": policy, "digest": digest}));
    Ok(())
}

impl Policy {
    pub fn read(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("cannot read {}", path.display()))?;
        let policy: Self = toml::from_str(&text)?;
        policy.validate()?;
        Ok(policy)
    }

    fn validate(&self) -> Result<()> {
        ensure!(!self.label.trim().is_empty(), "`label` is empty");
        ensure!(
            self.simple.as_ref().is_none_or(|simple| {
                let label = simple.label.trim();
                !self.models.is_empty()
                    && !simple.models.is_empty()
                    && !label.is_empty()
                    && label != self.label
            }),
            "`simple` needs a label of its own and models, and `models` those for other work"
        );
        efforts::validate(&self.efforts)?;
        models::validate(self.known_models())?;
        models::validate(self.duty.review_only.iter().map(String::as_str).collect())?;
        ensure!(
            self.duty.review_only.is_empty() || !self.models.is_empty(),
            "list implementation models before setting duty.review_only"
        );
        let models = &self.duty.review_models;
        models::validate(models.iter().map(String::as_str).collect())?;
        ensure!(
            models
                .iter()
                .all(|name| !name.trim().is_empty() && !name.contains('*')),
            "use explicit names or minimum versions for duty.review_models"
        );
        ensure!(
            self.duty.merge == Merge::Never
                || (self.duty.review
                    && self.duty.request_review
                    && !models.is_empty()
                    && self.efforts.contains(&crate::gate::Effort::High)),
            "automatic merging needs review, request_review, review_models and high effort"
        );
        ensure!(
            !self.duty.request_review || self.duty.review,
            "review requests need duty.review"
        );
        let digest = self.environment.image.split_once("@sha256:");
        ensure!(
            digest.is_some_and(|(name, digest)| !name.is_empty() && hex(digest, 64)),
            "`environment.image` needs a digest, as in name@sha256:..."
        );
        // An empty command always succeeds, and so would the tests of any change.
        ensure!(
            !self.environment.test.trim().is_empty(),
            "`environment.test` is empty"
        );
        ensure!(
            !self.allow.is_empty(),
            "`allow` is empty, so agents could change nothing, and `open = false` says that better"
        );
        ensure!(
            self.workflows.iter().all(|commit| hex(commit, 40)),
            "`workflows` takes full commit hashes"
        );
        let Limits {
            files,
            lines,
            minutes,
            pulls,
        } = self.limits;
        ensure!(
            files > 0 && lines > 0 && pulls > 0 && (1..=300).contains(&minutes),
            "`limits` must be positive, and at most 300 minutes"
        );
        ensure!(
            self.duty.tokens >= LEAST_TOKENS,
            "`duty.tokens` is too low for any advice"
        );
        ensure!(
            self.claim
                .is_none_or(|hours| hours <= 168 && hours * 60 >= 2 * minutes + 60),
            "`claim` takes at most 168 hours, and at least one more than the agent and the tests may need"
        );
        ensure!(
            self.environment.variables.keys().all(|name| {
                name.starts_with(|c: char| c.is_ascii_uppercase() || c == '_')
                    && name
                        .chars()
                        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
            }),
            "`environment.variables` takes names in upper case"
        );
        self.machines
            .iter()
            .try_for_each(|(name, machine)| machine.validate(name))?;
        self.jobs
            .iter()
            .try_for_each(|(name, job)| job.validate(name, self))
    }

    /// Where the tests of a change run, or the check of a job, if there is such a job.
    pub fn environment(&self, job: Option<&str>) -> Option<Environment> {
        let mut environment = self.environment.clone();
        if let Some(job) = job {
            environment.test.clone_from(&self.jobs.get(job)?.check);
        }
        Some(environment)
    }

    pub fn allows_provider(&self, provider: Provider) -> bool {
        self.providers.is_empty() || self.providers.contains(&provider)
    }

    /// The models that may work here at all. Those for simple work come last.
    pub fn known_models(&self) -> Vec<&str> {
        let simple = self.simple.iter().flat_map(|simple| &simple.models);
        self.models
            .iter()
            .chain(simple)
            .map(String::as_str)
            .collect()
    }

    /// Whether a model may do the work, which is simple if it has the label for that.
    pub fn allows_model(&self, model: &str, simple: bool) -> bool {
        let known = |list: &[String]| models::matches(list, model);
        let weaker = self.simple.as_ref().filter(|_| simple);
        self.models.is_empty()
            || known(&self.models)
            || weaker.is_some_and(|simple| known(&simple.models))
    }
}

/// Whether the text is a hash of this many lower-case hexadecimal digits.
pub fn hex(text: &str, length: usize) -> bool {
    text.len() == length && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whether the text is the full name of a commit or a tree. Some projects on GitHub use SHA-256 for them.
pub fn object(text: &str) -> bool {
    hex(text, 40) || hex(text, 64)
}

#[cfg(test)]
pub mod tests;
