use anyhow::{Context, Result, ensure};
use chrono::DateTime;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::repository;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Pull {
    pub head: String,
    pub base: String,
    pub branch: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Subject {
    pub repo: String,
    pub repository_id: i64,
    pub number: i64,
    pub author_id: i64,
    pub title: String,
    pub body: String,
    pub updated: i64,
    pub pull: Option<Pull>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Intake {
    Open,
    Closed,
    Draft,
    Merged,
    Rejected,
}

pub struct Event {
    pub subject: Subject,
    pub intake: Intake,
    pub violations: Vec<&'static str>,
}

pub fn sha(s: &str) -> bool {
    s.len() == 40
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

use syndic_check::{check_text, text_fields};

fn positive(value: &Value, pointer: &str) -> Result<i64> {
    value
        .pointer(pointer)
        .and_then(Value::as_i64)
        .filter(|i| *i > 0)
        .context("Invalid GitHub identifier")
}

fn string(value: &Value, pointer: &str) -> Result<String> {
    value
        .pointer(pointer)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .context("Missing GitHub field")
}

pub fn parse(event: &str, body: &[u8]) -> Result<Option<Event>> {
    let payload: Value = serde_json::from_slice(body)?;
    let kind = match event {
        "issues" => "issue",
        "pull_request" => "pull_request",
        _ => return Ok(None),
    };
    let action = string(&payload, "/action")?;
    let pr = kind == "pull_request";
    if !(matches!(action.as_str(), "opened" | "edited" | "reopened" | "closed")
        || pr
            && matches!(
                action.as_str(),
                "synchronize" | "ready_for_review" | "converted_to_draft"
            )
        || !pr && matches!(action.as_str(), "deleted" | "transferred"))
    {
        return Ok(None);
    }
    let item = payload.get(kind).context("Missing issue or pull request")?;
    ensure!(pr || item.get("pull_request").is_none(), "Wrong event type");
    ensure!(
        payload
            .pointer("/repository/private")
            .and_then(Value::as_bool)
            == Some(false)
            && payload
                .pointer("/repository/visibility")
                .is_none_or(|v| v == "public"),
        "Only public repositories are supported"
    );
    let repo = string(&payload, "/repository/full_name")?.to_ascii_lowercase();
    ensure!(repository(&repo), "Invalid repository");
    let (title, text) = text_fields(item)?;
    let updated = DateTime::parse_from_rfc3339(&string(item, "/updated_at")?)?.timestamp();
    let violations = check_text(title, text, pr);
    let intake = if matches!(action.as_str(), "closed" | "deleted" | "transferred")
        || item.get("state").is_some_and(|s| s == "closed")
    {
        if pr && item.get("merged").and_then(Value::as_bool) == Some(true) {
            Intake::Merged
        } else {
            Intake::Closed
        }
    } else {
        ensure!(
            item.get("state").is_some_and(|s| s == "open"),
            "Unexpected state"
        );
        if pr
            && item
                .get("draft")
                .and_then(Value::as_bool)
                .context("Missing draft flag")?
        {
            Intake::Draft
        } else if !violations.is_empty() {
            Intake::Rejected
        } else {
            Intake::Open
        }
    };
    let pull = if pr {
        let head = string(item, "/head/sha")?;
        let base = string(item, "/base/sha")?;
        ensure!(sha(&head) && sha(&base), "Expected full commit IDs");
        Some(Pull {
            head,
            base,
            branch: string(item, "/base/ref")?,
        })
    } else {
        None
    };
    let mut subject = Subject {
        repo,
        repository_id: positive(&payload, "/repository/id")?,
        number: positive(item, "/number")?,
        author_id: positive(item, "/user/id")?,
        title: title.to_owned(),
        body: text.to_owned(),
        updated,
        pull,
    };
    if intake != Intake::Open {
        subject.title.clear();
        subject.body.clear();
    }
    Ok(Some(Event {
        subject,
        intake,
        violations,
    }))
}
