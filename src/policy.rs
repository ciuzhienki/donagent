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

/// Paths that decide what runs or what reviewers see. No policy can open them to agents.
const PROTECTED: [&str; 4] = [".github/", ".gitattributes", ".gitmodules", ".git/"];

/// How well the origin of a change is known, from least to most.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Evidence {
    /// Nothing but the word of the author.
    #[default]
    Reported,
    /// A run of the workflow in this repository left the record, which people who can write here could forge.
    Recorded,
    /// GitHub signed the record for a run of an approved workflow.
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
    /// Commits of the workflow whose signed records count, besides the one that Intake itself runs from.
    #[serde(default)]
    pub workflows: Vec<String>,
    /// Models that may do any work here, all if empty. A final `*` stands for any ending.
    #[serde(default)]
    pub models: Vec<String>,
    /// The providers whose answers count, all if empty. A run with any other one stops before it uses the key.
    #[serde(default)]
    pub providers: Vec<Provider>,
    /// What weaker models may do, if anything.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub simple: Option<Simple>,
    /// Paths that agents may not change, besides the protected ones.
    #[serde(default)]
    pub deny: Vec<String>,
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
    /// How many open pull requests from agents one contributor may have before a run starts on another issue, any number if absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pulls: Option<usize>,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            files: 10,
            lines: 400,
            minutes: 30,
            pulls: None,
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

fn label() -> String {
    "donagent".into()
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Environment {
    /// The container image, with its digest.
    pub image: String,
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
            files > 0 && lines > 0 && pulls != Some(0) && (1..=300).contains(&minutes),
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
                name.chars()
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

/// Whether a path is closed to agents. As in a `.gitignore`, a pattern covers all that is in a directory, a slash at its end means only a directory, and one with no other slash matches at any depth. Case does not matter, as it does not on many machines.
pub fn denied(deny: &[String], path: &str) -> bool {
    let path = path.to_lowercase();
    let known = PROTECTED.into_iter().chain(deny.iter().map(String::as_str));
    known.map(str::to_lowercase).any(|pattern| {
        let name = pattern.trim_end_matches('/');
        let covers = |start: &str| {
            let rest = start.strip_prefix(name.trim_start_matches('/'));
            rest.is_some_and(|rest| rest.starts_with('/') || (rest.is_empty() && name == pattern))
        };
        let depths = path
            .match_indices('/')
            .filter_map(|(at, _)| path.get(at + 1..));
        covers(&path) || (!name.contains('/') && depths.into_iter().any(covers))
    })
}

/// Whether the text is a hash of this many lower-case hexadecimal digits.
pub fn hex(text: &str, length: usize) -> bool {
    text.len() == length && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn policy() -> Policy {
        toml::from_str(&format!(
            "open = true\nlabel = \"donagent\"\ndeny = [\"scripts/\", \"AGENTS.md\", \"src/main.rs\"]\nmodels = [\"gemini-4-*\", \"gpt-5.5-codex\"]\n[limits]\nfiles = 3\nlines = 50\nminutes = 20\n[environment]\nimage = \"rust@sha256:{}\"\nsetup = \"cargo fetch\"\ntest = \"cargo test\"\n",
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
        let cases: [Case; 11] = [
            (|p| p.label = " ".into(), "label"),
            (|p| p.environment.image = "rust:latest".into(), "digest"),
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
            (|p| p.limits.pulls = Some(0), "limits"),
            (|p| p.claim = Some(1), "claim"),
            (|p| p.claim = Some(169), "claim"),
            (
                |p| {
                    p.environment.variables = [("a b".to_owned(), String::new())].into();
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
    fn paths_and_models_match_their_patterns() {
        let policy = policy();
        for (path, expected) in [
            (".github/workflows/ci.yml", true),
            ("docs/.gitattributes", true),
            ("scripts/build", true),
            ("sub/AGENTS.md", true),
            ("src/main.rs", true),
            ("src/lib.rs", false),
            ("sub/scripts/build", true),
            ("sub/scripts", false),
            ("AGENTS.md/x", true),
            ("agents.MD", true),
            (".GitHub/x", true),
            ("my-scripts/build", false),
            ("lib/src/main.rs", false),
            ("src/main.rs.bak", false),
        ] {
            assert_eq!(denied(&policy.deny, path), expected, "{path}");
        }
        let root = ["/scripts/".to_owned()];
        assert!(denied(&root, "scripts/build") && !denied(&root, "sub/scripts/build"));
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
