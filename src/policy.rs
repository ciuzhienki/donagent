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
    /// The label with which a maintainer offers an issue to agents.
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
    /// The label of such work, besides the one that offers an issue.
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

/// Each of these is off until a maintainer turns it on.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Duty {
    /// Whether a model may read a pull request and write a first review.
    pub review: bool,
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
        let model = common(model);
        let known = |list: &[String]| {
            list.iter().map(|known| common(known)).any(|known| {
                known
                    .strip_suffix('*')
                    .map_or(known == model, |start| model.starts_with(start))
            })
        };
        let weaker = self.simple.as_ref().filter(|_| simple);
        self.models.is_empty()
            || known(&self.models)
            || weaker.is_some_and(|simple| known(&simple.models))
    }
}

/// The name of a model without what OpenRouter changes: it puts the maker in front, and writes `5.6` where Anthropic writes `5-6`. The makers here are those of the agents, whose names nobody else can use there.
fn common(model: &str) -> String {
    let makers = ["anthropic/", "google/", "openai/"];
    let name = makers.iter().find_map(|maker| model.strip_prefix(maker));
    name.unwrap_or(model).replace('.', "-")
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
pub mod tests {
    use super::*;

    pub fn policy() -> Policy {
        toml::from_str(&format!(
            "open = true\nlabel = \"donagent\"\nevidence = \"reported\"\ndeny = [\"scripts/\", \"AGENTS.md\", \"src/main.rs\"]\nmodels = [\"gemini-4-*\", \"gpt-5.5-codex\"]\n[limits]\nfiles = 3\nlines = 50\nminutes = 20\n[environment]\nimage = \"rust@sha256:{}\"\nsetup = \"cargo fetch\"\ntest = \"cargo test\"\n",
            "a".repeat(64)
        )).unwrap()
    }

    pub fn simple(label: &str) -> Simple {
        Simple {
            label: label.into(),
            models: vec!["z-ai/glm-5.3".into()],
        }
    }

    #[test]
    fn a_commit_has_a_name_of_either_hash() {
        for (length, good) in [(40, true), (64, true), (0, false), (41, false)] {
            assert_eq!(object(&"b".repeat(length)), good, "{length}");
        }
        assert!(!object(&"B".repeat(40)));
    }

    #[test]
    fn weaker_models_get_only_simple_work() {
        let mut policy = policy();
        policy.models = vec!["claude-opus-5-6".into(), "gpt-6.3-astra".into()];
        policy.simple = Some(simple("easy"));
        policy.validate().unwrap();
        for (model, any, easy) in [
            ("claude-opus-5-6", true, true),
            ("anthropic/claude-opus-5.6", true, true),
            ("openai/gpt-6.3-astra", true, true),
            ("someone/claude-opus-5.6", false, false),
            ("claude-opus-5", false, false),
            ("anthropic/claude-opus-5.6:batch", false, false),
            ("z-ai/glm-5.3", false, true),
            ("z-ai/glm-5.3:free", false, false),
            ("glm-5.3", false, false),
        ] {
            let found = [false, true].map(|simple| policy.allows_model(model, simple));
            assert_eq!(found, [any, easy], "{model}");
        }
    }

    #[test]
    fn mistakes_in_a_policy_are_found() {
        policy().validate().unwrap();
        let claimed = Policy {
            claim: Some(2),
            ..policy()
        };
        claimed.validate().unwrap();
        type Case = (fn(&mut Policy), &'static str);
        let cases: [Case; 14] = [
            (|p| p.allow.clear(), "allow"),
            (|p| p.label = " ".into(), "label"),
            (|p| p.environment.image = "rust:latest".into(), "digest"),
            (|p| p.environment.test = " ".into(), "test"),
            (|p| p.workflows = vec!["main".into()], "commit"),
            (|p| p.simple = Some(simple("donagent")), "simple"),
            (
                |p| {
                    p.models.clear();
                    p.simple = Some(simple("easy"));
                },
                "simple",
            ),
            (|p| p.limits.minutes = 301, "limits"),
            (|p| p.limits.files = 0, "limits"),
            (|p| p.limits.pulls = 0, "limits"),
            (|p| p.claim = Some(1), "claim"),
            (|p| p.claim = Some(169), "claim"),
            (
                |p| {
                    p.environment.variables = [("a b".to_owned(), String::new())].into();
                },
                "variables",
            ),
            (
                |p| {
                    p.environment.variables = [(String::new(), "x".to_owned())].into();
                },
                "variables",
            ),
        ];
        for (change, part) in cases {
            let mut policy = policy();
            change(&mut policy);
            let error = policy.validate().unwrap_err().to_string();
            assert!(error.contains(part), "{error}");
        }
    }

    #[test]
    fn a_policy_needs_only_an_environment() {
        let text = format!(
            "[environment]\nimage = \"rust@sha256:{}\"\ntest = \"cargo test\"\n",
            "a".repeat(64)
        );
        let policy: Policy = toml::from_str(&text).unwrap();
        policy.validate().unwrap();
        let duty = policy.duty;
        assert!(!duty.review && !duty.split && !duty.comment);
        assert!(policy.open && policy.ordinary && !policy.text && policy.label == "donagent");
        // Whoever wants less protection has to say so.
        assert_eq!(
            (policy.evidence, policy.limits.pulls),
            (Evidence::Attested, 3)
        );
        let part: Policy = toml::from_str(&format!("[limits]\nfiles = 3\n{text}")).unwrap();
        assert_eq!((part.limits.files, part.limits.lines), (3, 400));
        assert!(toml::from_str::<Policy>("open = true").is_err());
    }

    #[test]
    fn unknown_settings_are_errors() {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join("donagent.toml");
        let text = toml::to_string(&policy()).unwrap();
        std::fs::write(&path, &text).unwrap();
        assert_eq!(Policy::read(&path).unwrap().limits.files, 3);
        std::fs::write(&path, format!("evidense = \"attested\"\n{text}")).unwrap();
        assert!(Policy::read(&path).is_err());
        assert!(Policy::read(home.path()).is_err());
    }

    #[test]
    fn models_match_their_patterns() {
        let policy = policy();
        for (model, expected) in [
            ("gemini-4-neon", true),
            ("gpt-5.5-codex", true),
            ("gpt-5.5-codex-mini", false),
            ("gemini-3.8-flash", false),
        ] {
            assert_eq!(policy.allows_model(model, false), expected, "{model}");
        }
    }
}
