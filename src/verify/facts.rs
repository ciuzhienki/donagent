//! What GitHub says about a pull request, a signature, and a run, as far as the grade depends on it.
use serde::Deserialize;

use crate::{record::Record, submit};

#[derive(Deserialize)]
pub struct Answer {
    pub data: Data,
}

#[derive(Deserialize)]
pub struct Data {
    pub repository: Target,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    pub database_id: u64,
    pub default_branch_ref: Named,
    pub pull_request: Pull,
}

/// What a run in the project itself has to fit.
pub struct Project {
    pub id: u64,
    pub branch: String,
}

impl Target {
    pub fn project(&self) -> Project {
        Project {
            id: self.database_id,
            branch: self.default_branch_ref.name.clone(),
        }
    }
}

#[derive(Deserialize)]
pub struct Labels {
    pub nodes: Vec<Named>,
}

#[derive(Deserialize)]
pub struct Named {
    pub name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pull {
    pub head_ref_oid: String,
    pub head_ref_name: String,
    pub labels: Labels,
    pub author: Option<Author>,
    /// Whether the branch is in another repository.
    pub is_cross_repository: Option<bool>,
    pub commits: Commits,
}

impl Pull {
    /// The person who submitted the work, if a workflow of the project opened the pull request for them.
    pub fn submitted(&self) -> Option<u64> {
        let author = self.author.as_ref()?;
        let program = submit::program(&author.kind, &author.login);
        let own = self.is_cross_repository == Some(false);
        (program && own)
            .then(|| submit::person(&self.head_ref_name))
            .flatten()
    }

    /// Whose pull request it is.
    pub fn person(&self) -> Option<u64> {
        let author = self.author.as_ref().and_then(|author| author.database_id);
        self.submitted().or(author)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Author {
    #[serde(rename = "__typename", default)]
    pub kind: String,
    #[serde(default)]
    pub login: String,
    pub database_id: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Commits {
    pub total_count: usize,
    pub nodes: Vec<Node>,
}

#[derive(Deserialize)]
pub struct Node {
    pub commit: Commit,
}

#[derive(Deserialize)]
pub struct Commit {
    pub oid: String,
    pub tree: Object,
    pub parents: Parents,
}

#[derive(Deserialize)]
pub struct Parents {
    pub nodes: Vec<Parent>,
}

#[derive(Deserialize)]
pub struct Parent {
    pub oid: String,
    pub tree: Object,
}

#[derive(Deserialize)]
pub struct Object {
    pub oid: String,
}

/// One verified signature, as `gh attestation verify --format json` prints it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Attestation {
    pub verification_result: Verification,
}

#[derive(Deserialize)]
pub struct Verification {
    pub signature: Signature,
    pub statement: Statement,
}

#[derive(Deserialize)]
pub struct Signature {
    pub certificate: Certificate,
}

/// What GitHub itself says about the run. The run cannot change it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Certificate {
    pub build_signer_digest: String,
    pub runner_environment: String,
    pub source_repository_identifier: String,
    #[serde(rename = "runInvocationURI")]
    pub run_invocation_uri: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Statement {
    pub predicate_type: String,
    pub predicate: Record,
}

/// A run in this repository, as GitHub describes it.
#[derive(Deserialize)]
pub struct Run {
    pub id: u64,
    pub event: String,
    pub head_branch: Option<String>,
    pub html_url: String,
    pub actor: Numbered,
    pub repository: Numbered,
    pub head_repository: Numbered,
    #[serde(default)]
    pub referenced_workflows: Vec<Workflow>,
}

#[derive(Deserialize)]
pub struct Numbered {
    pub id: u64,
}

#[derive(Deserialize)]
pub struct Workflow {
    pub path: String,
    pub sha: String,
}

/// The status with which a workflow of the project tells what came of repeated tests, on the last commit of a pull request.
#[derive(Deserialize)]
pub struct Repeated {
    pub state: String,
    /// It names the snapshot that the tests ran on, and what the changed tests did without the rest of the change.
    pub description: Option<String>,
}

impl Repeated {
    /// The word of the description that follows another one.
    pub fn word(&self, name: &str) -> Option<&str> {
        let mut words = self.description.as_deref()?.split(' ');
        words.find(|word| *word == name)?;
        words.next().map(|word| word.trim_end_matches(','))
    }
}

/// The jobs of all attempts of a run, as GitHub lists them.
#[derive(Deserialize)]
pub struct Jobs {
    pub total_count: usize,
    pub jobs: Vec<Job>,
}

#[derive(Deserialize)]
pub struct Job {
    pub conclusion: Option<String>,
    pub runner_id: Option<u64>,
    pub runner_group_id: Option<u64>,
}
