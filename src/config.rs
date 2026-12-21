use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub lease_seconds: i64,
    pub invitation_seconds: i64,
    pub max_attempts: u8,
    pub projects: BTreeMap<String, Project>,
    pub workers: BTreeMap<String, Worker>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub repository_id: i64,
    pub webhook_secret_env: Option<String>,
    pub branch: String,
    pub members: BTreeSet<String>,
    pub trusted: BTreeSet<String>,
    pub managers: BTreeSet<String>,
    pub daily_claims: u32,
    pub suite: String,
    #[serde(default)]
    pub community_tests: bool,
    #[serde(default)]
    pub merge_files: BTreeSet<String>,
    pub merge_token_env: Option<String>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Worker {
    pub token_env: String,
    pub owner_id: i64,
    pub provider: Provider,
    pub level: u8,
    pub daily_claims: u32,
    pub model_hint: Option<String>,
    #[serde(default)]
    pub suites: BTreeSet<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Provider {
    Agent,
    Osaka,
    Colab,
    Modal,
    GithubActions,
    Other,
}

impl Worker {
    pub fn agent(&self) -> bool {
        self.provider == Provider::Agent
    }
}

fn identifier(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

fn env_name(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && !s.starts_with(|c: char| c.is_ascii_digit())
        && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

pub fn repository(s: &str) -> bool {
    s.split_once('/').is_some_and(|(org, name)| {
        identifier(org)
            && !name.starts_with('.')
            && (1..=100).contains(&name.len())
            && name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
    })
}

pub fn document(path: &str) -> bool {
    if path == "README.md" {
        return true;
    }
    path.strip_prefix("docs/")
        .and_then(|f| f.strip_suffix(".md").or_else(|| f.strip_suffix(".txt")))
        .is_some_and(|f| f.split('/').all(identifier))
}

impl Config {
    pub fn parse(text: &str) -> Result<Self> {
        let cfg: Self = toml::from_str(text)
            .map_err(|e| anyhow::anyhow!("Invalid configuration: {}", e.message()))?;
        cfg.validate()?;
        Ok(cfg)
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            (30..=3600).contains(&self.lease_seconds),
            "Invalid lease duration"
        );
        ensure!(
            (5..=3600).contains(&self.invitation_seconds),
            "Invalid invitation duration"
        );
        ensure!(
            (1..=10).contains(&self.max_attempts),
            "Invalid attempt limit"
        );
        ensure!(!self.projects.is_empty(), "No projects configured");
        let mut envs = BTreeSet::from(["SYNDIC_WEBHOOK_SECRET"]);
        let mut ids = BTreeSet::new();
        for (name, w) in &self.workers {
            ensure!(
                identifier(name) && w.owner_id > 0,
                "Invalid worker identity"
            );
            ensure!(
                env_name(&w.token_env) && envs.insert(&w.token_env),
                "Invalid or reused token variable for {name}"
            );
            ensure!((1..=3).contains(&w.level), "Invalid level for {name}");
            ensure!(
                w.agent() == w.suites.is_empty() && w.suites.iter().all(|s| identifier(s)),
                "Only runners must have test suites"
            );
            ensure!(
                w.model_hint
                    .as_ref()
                    .is_none_or(|s| w.agent() && s.len() <= 128),
                "Invalid model hint"
            );
        }
        for (repo, p) in &self.projects {
            ensure!(
                repository(repo) && repo == &repo.to_ascii_lowercase(),
                "Use lowercase owner/repo"
            );
            ensure!(
                p.repository_id > 0 && ids.insert(p.repository_id),
                "Invalid or duplicate repository ID"
            );
            ensure!(
                identifier(&p.branch) && identifier(&p.suite),
                "Invalid branch or suite"
            );
            ensure!(
                !p.managers.is_empty()
                    && p.managers.is_subset(&p.trusted)
                    && p.trusted.is_subset(&p.members),
                "Managers must be trusted project members"
            );
            for name in &p.members {
                let w = self.worker(name)?;
                ensure!(
                    !p.managers.contains(name) || (w.agent() && w.level == 3),
                    "A manager must be a level 3 agent"
                );
            }
            ensure!(
                p.merge_token_env.is_none() == p.merge_files.is_empty(),
                "Set merge_files and merge_token_env together"
            );
            ensure!(
                p.merge_files.iter().all(|s| document(s)),
                "Only explicit documentation files can be approved"
            );
            if let Some(env) = &p.webhook_secret_env {
                ensure!(
                    env_name(env) && envs.insert(env),
                    "Invalid or reused webhook variable"
                );
            }
            if let Some(env) = &p.merge_token_env {
                ensure!(
                    env_name(env) && envs.insert(env),
                    "Invalid or reused merge credential variable"
                );
            }
        }
        Ok(())
    }

    pub fn worker(&self, name: &str) -> Result<&Worker> {
        self.workers.get(name).context("Unknown worker")
    }
}
