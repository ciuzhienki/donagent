use anyhow::{Context, Result, ensure};
use chrono::Utc;
use ring::hmac;
use serde_json::{Value, json};

use crate::{
    auth::{self, Credentials},
    config::Config,
    protocol::{Action, Answer, Claim, Kind, Output, Report},
    store::{Hub, inspect},
};

pub const SETTINGS: &str = include_str!("../examples/syndic.toml");
pub const ISSUE: &[u8] = include_bytes!("../examples/issue.json");
pub const PULL: &[u8] = include_bytes!("../examples/pull.json");

pub fn sign(key: &str, data: &[u8]) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA256, key.as_bytes());
    format!("sha256={}", hex::encode(hmac::sign(&key, data).as_ref()))
}

pub fn run() -> Result<Value> {
    let cfg = Config::parse(SETTINGS)?;
    let key = auth::secret()?;
    let credentials = Credentials::load(&cfg, false, |env| {
        if env == "SYNDIC_WEBHOOK_SECRET" {
            Some(key.clone())
        } else {
            auth::secret().ok()
        }
    })?;
    let dir = tempfile::tempdir()?;
    let db = dir.path().join("demo.sqlite3");
    let hub = Hub::open(&db, cfg, credentials)?;
    let now = Utc::now().timestamp();
    let mut events = Vec::new();
    for (id, event, data) in [
        ("demo-1", "issues", ISSUE),
        ("demo-2", "pull_request", PULL),
    ] {
        hub.webhook(id, event, &sign(&key, data), data, now)?;
    }
    let mut act = |name: &str, repo: &str, kind: Kind, output: Output| -> Result<()> {
        let req = Claim {
            repo: Some(repo.into()),
            kinds: vec![kind],
        };
        let grant = hub
            .claim(name, &req, now)?
            .context("Missing demonstration task")?;
        let report = Report {
            receipt: grant.receipt,
            answer: Answer {
                summary: format!("Simulated {kind:?} by {name}"),
                output,
            },
        };
        let response = hub.submit(name, &report, now)?;
        events.push(json!({"repo":repo,"worker":name,"kind":kind,"state":response.get("status")}));
        Ok(())
    };
    let tools = "example/tools";
    act(
        "atlas",
        tools,
        Kind::Plan,
        Output::PlanIssue {
            min_level: 1,
            trusted_only: false,
        },
    )?;
    act(
        "guest",
        tools,
        Kind::Work,
        Output::Proposal {
            pull_number: None,
            patch: None,
        },
    )?;
    act(
        "atlas",
        tools,
        Kind::Decide,
        Output::Decision {
            action: Action::AcceptProposal,
        },
    )?;
    let docs = "example/docs";
    let status = hub.status("atlas", 2)?;
    let manager = status
        .pointer("/tasks/0/invited")
        .and_then(Value::as_str)
        .context("No manager")?;
    act(
        manager,
        docs,
        Kind::Plan,
        Output::PlanPull {
            reviewer: "sage".into(),
        },
    )?;
    act(
        "osaka",
        docs,
        Kind::Replicate,
        Output::Test {
            suite: "docs".into(),
            passed: true,
        },
    )?;
    act(
        "sage",
        docs,
        Kind::Review,
        Output::Review { approved: true },
    )?;
    ensure!(
        hub.claim(
            manager,
            &Claim {
                repo: Some(docs.into()),
                kinds: vec![Kind::Decide]
            },
            now
        )?
        .is_none(),
        "Community tests must not replace trusted tests"
    );
    act(
        "ci",
        docs,
        Kind::Test,
        Output::Test {
            suite: "docs".into(),
            passed: true,
        },
    )?;
    act(
        manager,
        docs,
        Kind::Decide,
        Output::Decision {
            action: Action::Merge,
        },
    )?;
    Ok(json!({"mode":"offline","github_writes":0,"steps":events,"cases":inspect(&db,None)?}))
}
