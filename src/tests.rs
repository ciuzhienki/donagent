use std::{path::Path, sync::Arc};

use anyhow::Result;
use serde_json::{Value, json};

use crate::{
    auth::{self, Credentials},
    config::Config,
    demo,
    protocol::{Action, Answer, Claim, Grant, Kind, Output, Report},
    store::Hub,
};

mod gates;
mod http;
mod lifecycle;
mod policy;
mod resources;
mod scheduling;

const DOCS: &str = "example/docs";
const TOOLS: &str = "example/tools";
const NOW: i64 = 172800;

fn config() -> Config {
    let mut cfg = Config::parse(demo::SETTINGS).unwrap();
    cfg.workers.get_mut("colab").unwrap().daily_claims = 2;
    let p = cfg.projects.get_mut(DOCS).unwrap();
    p.managers.remove("birch");
    p.merge_files.insert("README.md".to_owned());
    p.merge_token_env = Some("DOCS_MERGE".into());
    cfg
}

fn key(var: &str) -> String {
    auth::fingerprint(var.as_bytes())
}

fn open(db: &Path, cfg: Config, write: bool) -> Arc<Hub> {
    cfg.validate().unwrap();
    let auth = Credentials::load(&cfg, write, |var| Some(key(var))).unwrap();
    Arc::new(Hub::open(db, cfg, auth).unwrap())
}

fn hub() -> Arc<Hub> {
    open(Path::new(":memory:"), config(), true)
}

fn deliver(h: &Hub, body: &[u8]) -> Result<Value> {
    let v: Value = serde_json::from_slice(body)?;
    let event = if v.get("issue").is_some() {
        "issues"
    } else {
        "pull_request"
    };
    h.webhook(
        &auth::fingerprint(body),
        event,
        &demo::sign(&key("SYNDIC_WEBHOOK_SECRET"), body),
        body,
        NOW,
    )
}

fn changed(data: &[u8], mutator: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut v: Value = serde_json::from_slice(data).unwrap();
    mutator(&mut v);
    serde_json::to_vec(&v).unwrap()
}

fn filter(kind: Kind) -> Claim {
    Claim {
        repo: None,
        kinds: vec![kind],
    }
}

fn take(h: &Hub, name: &str, kind: Kind) -> Grant {
    h.claim(name, &filter(kind), NOW).unwrap().unwrap()
}

fn report(grant: &Grant, output: Output) -> Report {
    Report {
        receipt: grant.receipt.clone(),
        answer: Answer {
            summary: "Evidence for the current revision".into(),
            output,
        },
    }
}

fn act(h: &Hub, name: &str, kind: Kind, output: Output) -> Value {
    h.submit(name, &report(&take(h, name, kind), output), NOW)
        .unwrap()
}

fn approved(h: &Hub) {
    deliver(h, demo::PULL).unwrap();
    act(
        h,
        "atlas",
        Kind::Plan,
        Output::PlanPull {
            reviewer: "sage".into(),
        },
    );
    act(h, "sage", Kind::Review, Output::Review { approved: true });
    act(
        h,
        "ci",
        Kind::Test,
        Output::Test {
            suite: "docs".into(),
            passed: true,
        },
    );
}

fn queue(h: &Hub) {
    approved(h);
    assert_eq!(
        act(
            h,
            "atlas",
            Kind::Decide,
            Output::Decision {
                action: Action::Merge
            }
        )["status"],
        "queued"
    );
}

#[test]
fn demo_runs_without_credentials() {
    let result = demo::run().unwrap();
    assert_eq!(result["github_writes"], 0);
    assert_eq!(result["cases"][0]["state"], "manual");
    assert_eq!(result["cases"][1]["state"], "accepted");
    assert_eq!(result["steps"].as_array().unwrap().len(), 8);
}
