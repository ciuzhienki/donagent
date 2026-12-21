use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use chrono::Utc;
use reqwest::{Client, RequestBuilder, Response, StatusCode};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};

use crate::{
    case::State,
    config::Project,
    diff::FilePatch,
    intake::{Pull, Subject, sha},
    store::Hub,
};

pub fn client() -> Result<Client> {
    Ok(Client::builder()
        .user_agent(concat!("syndic/", env!("CARGO_PKG_VERSION")))
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .timeout(Duration::from_secs(10))
        .build()?)
}

pub async fn bounded<T: DeserializeOwned>(mut response: Response, limit: usize) -> Result<T> {
    ensure!(response.status().is_success(), "HTTP {}", response.status());
    let mut bytes = vec![];
    while let Some(chunk) = response.chunk().await? {
        ensure!(bytes.len() + chunk.len() <= limit, "Response too large");
        bytes.extend_from_slice(&chunk);
    }
    Ok(serde_json::from_slice(&bytes)?)
}

pub struct Github {
    client: Client,
    root: String,
}

impl Github {
    pub fn new() -> Result<Self> {
        Ok(Self {
            client: client()?,
            root: "https://api.github.com".into(),
        })
    }

    #[cfg(test)]
    pub fn simulated(root: String) -> Result<Self> {
        Ok(Self {
            client: client()?,
            root,
        })
    }

    pub async fn process(&self, hub: &Hub) -> Result<bool> {
        let Some(job) = hub.next_merge(Utc::now().timestamp())? else {
            return Ok(false);
        };
        let s = &job.subject;
        let gate = Gate {
            api: self,
            subject: s,
            policy: hub
                .config
                .projects
                .get(&s.repo)
                .context("Project unavailable")?,
            token: hub
                .credentials
                .merge
                .get(&s.repo)
                .context("Merge disabled")?,
            pull: s.pull.as_ref().context("PR missing")?,
        };
        let verified = gate.verify().await;
        if let Err(error) = verified {
            let reason = error
                .downcast_ref::<Blocked>()
                .map_or("Could not verify the current GitHub revision", |b| b.0);
            hub.move_merge(
                &job,
                State::Verifying,
                State::Manual,
                reason,
                Utc::now().timestamp(),
            )?;
            return Ok(true);
        }
        if !hub.move_merge(
            &job,
            State::Verifying,
            State::Sending,
            "",
            Utc::now().timestamp(),
        )? {
            return Ok(true);
        }
        let (state, reason) = gate.send().await;
        hub.move_merge(&job, State::Sending, state, reason, Utc::now().timestamp())?;
        Ok(true)
    }
}

#[derive(Debug)]
struct Blocked(&'static str);
impl std::fmt::Display for Blocked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for Blocked {}

struct Gate<'a> {
    api: &'a Github,
    subject: &'a Subject,
    policy: &'a Project,
    token: &'a str,
    pull: &'a Pull,
}

#[derive(Deserialize)]
struct Tree {
    sha: String,
    truncated: bool,
    tree: Vec<Entry>,
}

#[derive(Deserialize, PartialEq, Eq)]
struct Entry {
    path: String,
    mode: String,
    sha: String,
    size: Option<u64>,
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Deserialize)]
struct Changed {
    #[serde(flatten)]
    diff: FilePatch,
    changes: u32,
    sha: String,
}

impl Gate<'_> {
    fn request(&self, method: reqwest::Method, path: &str) -> RequestBuilder {
        let url = format!("{}/repos/{}/{}", self.api.root, self.subject.repo, path);
        self.api
            .client
            .request(method, url)
            .bearer_auth(self.token)
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2026-03-10")
    }

    async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        let response = self.request(reqwest::Method::GET, path).send().await?;
        bounded(response, 8 * 1024 * 1024).await
    }

    async fn files_at(
        &self,
        commit: &str,
        parent: Option<&str>,
    ) -> Result<BTreeMap<String, Entry>> {
        let data: Value = self.get(&format!("git/commits/{commit}")).await?;
        ensure!(
            data.get("sha").and_then(Value::as_str) == Some(commit),
            "Wrong commit"
        );
        if let Some(base) = parent {
            ensure!(
                data.get("parents")
                    .and_then(Value::as_array)
                    .is_some_and(|p| p.len() == 1)
                    && data.pointer("/parents/0/sha").and_then(Value::as_str) == Some(base),
                Blocked("Only a single commit directly on the verified base may merge")
            );
        }
        let id = data
            .pointer("/tree/sha")
            .and_then(Value::as_str)
            .filter(|s| sha(s))
            .context("Missing tree")?;
        let tree: Tree = self.get(&format!("git/trees/{id}?recursive=1")).await?;
        ensure!(
            !tree.truncated && tree.sha == id,
            Blocked("Incomplete Git tree")
        );
        let mut files = BTreeMap::new();
        for entry in tree.tree {
            if entry.kind == "tree" {
                continue;
            }
            ensure!(
                files.insert(entry.path.clone(), entry).is_none(),
                "Duplicate Git path"
            );
        }
        Ok(files)
    }

    async fn verify(&self) -> Result<()> {
        let s = self.subject;
        let path = format!("pulls/{}", s.number);
        let before: Value = self.get(&path).await?;
        let expected = self.verify_pull(&before)?;
        let files: Vec<Changed> = self.get(&format!("{path}/files?per_page=100")).await?;
        let names = files
            .iter()
            .map(|f| &f.diff.filename)
            .collect::<BTreeSet<_>>();
        ensure!(
            files.len() == expected
                && names.len() == expected
                && files.iter().all(|f| {
                    self.policy.merge_files.contains(&f.diff.filename)
                        && f.diff.is_clean()
                        && f.diff.additions.checked_add(f.diff.deletions) == Some(f.changes)
                })
                && files.iter().map(|f| u64::from(f.changes)).sum::<u64>() <= 100,
            Blocked("Only small edits to approved text documents may merge")
        );
        let old = self.files_at(&self.pull.base, None).await?;
        let new = self
            .files_at(&self.pull.head, Some(&self.pull.base))
            .await?;
        ensure!(
            old.keys().eq(new.keys())
                && old.iter().all(|(k, v)| {
                    if names.contains(k) {
                        true
                    } else {
                        new.get(k) == Some(v)
                    }
                }),
            Blocked("The changed file list does not match the Git trees")
        );
        for file in files {
            let a = old.get(&file.diff.filename).context("Missing base file")?;
            let b = new.get(&file.diff.filename).context("Missing head file")?;
            ensure!(
                sha(&a.sha)
                    && sha(&b.sha)
                    && a.sha != b.sha
                    && b.sha == file.sha
                    && [a, b].iter().all(|f| {
                        f.kind == "blob" && f.mode == "100644" && f.size.is_some_and(|n| n <= 65536)
                    }),
                Blocked("Document type, mode or size is not permitted")
            );
        }
        let branch: Value = self
            .get(&format!("branches/{}", self.policy.branch))
            .await?;
        ensure!(
            branch.get("protected") == Some(&Value::Bool(true))
                && branch.pointer("/commit/sha").and_then(Value::as_str) == Some(&self.pull.base),
            Blocked("Target branch is unprotected or has moved")
        );
        let after: Value = self.get(&path).await?;
        ensure!(
            self.verify_pull(&after)? == expected,
            Blocked("PR changed during verification")
        );
        Ok(())
    }

    fn verify_pull(&self, data: &Value) -> Result<usize> {
        let s = self.subject;
        let text = |pointer| data.pointer(pointer).and_then(Value::as_str);
        let id = |pointer| data.pointer(pointer).and_then(Value::as_i64);
        let flag = |pointer| data.pointer(pointer).and_then(Value::as_bool);
        ensure!(
            id("/number") == Some(s.number)
                && id("/user/id") == Some(s.author_id)
                && id("/base/repo/id") == Some(s.repository_id)
                && text("/base/repo/full_name")
                    .is_some_and(|name| name.eq_ignore_ascii_case(&s.repo))
                && flag("/base/repo/private") == Some(false)
                && text("/head/sha") == Some(&self.pull.head)
                && text("/base/sha") == Some(&self.pull.base)
                && text("/base/ref") == Some(&self.policy.branch)
                && text("/title") == Some(&s.title)
                && text("/body") == Some(&s.body),
            Blocked("Repository, author, revision or PR text changed")
        );
        ensure!(
            text("/state") == Some("open")
                && flag("/draft") == Some(false)
                && flag("/mergeable") == Some(true)
                && text("/mergeable_state") == Some("clean"),
            Blocked("PR has conflicts, is not clean, or is awaiting checks")
        );
        ensure!(
            id("/commits") == Some(1),
            Blocked("Only single-commit PRs may merge")
        );
        let n = id("/changed_files")
            .filter(|n| (1..=5).contains(n))
            .ok_or(Blocked("Expected one to five modified files"))?;
        Ok(usize::try_from(n)?)
    }

    async fn send(&self) -> (State, &'static str) {
        let url = format!("pulls/{}/merge", self.subject.number);
        let title = format!(
            "docs: update approved documentation (#{})",
            self.subject.number
        );
        let result = self
            .request(reqwest::Method::PUT, &url)
            .json(&json!({
                "sha": self.pull.head,
                "merge_method": "squash",
                "commit_title": title,
                "commit_message": ""
            }))
            .send()
            .await;
        if let Ok(response) = result {
            if response.status().is_client_error()
                && response.status() != StatusCode::REQUEST_TIMEOUT
            {
                return (State::Manual, "GitHub declined the merge");
            }
            if let Ok(body) = bounded::<Value>(response, 65536).await
                && body.get("merged").and_then(Value::as_bool) == Some(true)
            {
                return (State::Merged, "GitHub confirmed the merge");
            }
        }
        (
            State::Uncertain,
            "Merge outcome unknown. Check GitHub before retrying",
        )
    }
}
