use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Result, anyhow, ensure};
use ring::{
    digest, hmac,
    rand::{SecureRandom, SystemRandom},
};

use crate::config::Config;
use serde::Deserialize;

#[derive(Deserialize)]
struct Envelope {
    repository: Option<Target>,
}

#[derive(Deserialize)]
struct Target {
    full_name: String,
}

pub fn fingerprint(data: &[u8]) -> String {
    hex::encode(digest::digest(&digest::SHA256, data))
}

fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| anyhow!("Random generator unavailable"))?;
    Ok(bytes)
}

pub fn secret() -> Result<String> {
    Ok(hex::encode(random::<32>()?))
}

pub fn draw(names: &[String]) -> Result<Option<String>> {
    if names.is_empty() {
        return Ok(None);
    }
    let index = usize::from_ne_bytes(random()?) % names.len();
    Ok(names.get(index).cloned())
}

pub struct Credentials {
    app_hook: Option<hmac::Key>,
    repo_hooks: BTreeMap<String, hmac::Key>,
    workers: BTreeMap<String, String>,
    pub merge: BTreeMap<String, String>,
}

impl Credentials {
    pub fn load(
        cfg: &Config,
        live: bool,
        mut env: impl FnMut(&str) -> Option<String>,
    ) -> Result<Self> {
        let mut used = BTreeSet::new();
        let mut read = |key: &str| -> Result<String> {
            let value = env(key).unwrap_or_default();
            ensure!(
                (32..=512).contains(&value.len())
                    && value.bytes().all(|b| b.is_ascii_graphic())
                    && used.insert(fingerprint(value.as_bytes())),
                "{key} must be a distinct secret with 32 to 512 printable ASCII characters"
            );
            Ok(value)
        };
        let mut app_hook = None;
        let mut repo_hooks = BTreeMap::new();
        for (repo, p) in &cfg.projects {
            if let Some(key) = &p.webhook_secret_env {
                repo_hooks.insert(
                    repo.clone(),
                    hmac::Key::new(hmac::HMAC_SHA256, read(key)?.as_bytes()),
                );
            } else if app_hook.is_none() {
                app_hook = Some(hmac::Key::new(
                    hmac::HMAC_SHA256,
                    read("SYNDIC_WEBHOOK_SECRET")?.as_bytes(),
                ));
            }
        }
        let mut workers = BTreeMap::new();
        for (id, worker) in &cfg.workers {
            workers.insert(fingerprint(read(&worker.token_env)?.as_bytes()), id.clone());
        }
        let mut merge = BTreeMap::new();
        if live {
            for (repo, p) in &cfg.projects {
                if let Some(key) = &p.merge_token_env {
                    merge.insert(repo.clone(), read(key)?);
                }
            }
            ensure!(!merge.is_empty(), "No repository allows automatic merges");
        }
        Ok(Self {
            app_hook,
            repo_hooks,
            workers,
            merge,
        })
    }

    pub fn identify(&self, header: &str) -> Option<String> {
        let token = header.strip_prefix("Bearer ")?;
        self.workers.get(&fingerprint(token.as_bytes())).cloned()
    }

    pub fn valid_signature(&self, signature: &str, body: &[u8]) -> bool {
        let Some(tag) = signature
            .strip_prefix("sha256=")
            .filter(|s| s.len() == 64)
            .and_then(|s| hex::decode(s).ok())
        else {
            return false;
        };
        // This untrusted hint only selects a key. Never fall back after a failed verification.
        let repo_key = if self.repo_hooks.is_empty() {
            None
        } else {
            let Ok(envelope) = serde_json::from_slice::<Envelope>(body) else {
                return false;
            };
            envelope
                .repository
                .and_then(|r| self.repo_hooks.get(&r.full_name.to_ascii_lowercase()))
        };
        repo_key
            .or(self.app_hook.as_ref())
            .is_some_and(|hook| hmac::verify(hook, body, &tag).is_ok())
    }
}
