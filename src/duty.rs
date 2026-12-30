//! Helps maintainers to keep an eye on open work. Facts need no model. Advice does, and each kind of it is off until the policy turns it on.
use std::{collections::BTreeMap, fmt::Write as _, path::PathBuf};

use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

use crate::{
    change::Repository,
    gate::{self, Agent, Effort, Lent},
    ledger::Limits,
    pack,
    policy::{Policy, object},
    provider::Provider,
    record::read,
    text,
    verify::quote,
};

/// Where the agent finds the change that it reviews.
const PATCH: &str = ".donagent.patch";
/// The most characters of a description that an agent reads.
const LONGEST: usize = 20_000;
/// The room for advice, which GitHub limits to 65,536 characters in a comment.
const ROOM: usize = 20_000;

#[derive(clap::Args)]
pub struct Look {
    /// The answer of GitHub to queries/duty.graphql
    open: PathBuf,
    /// The time, as in 2026-12-31T00:00:00Z, before which work counts as left alone
    #[arg(long)]
    before: String,
}

#[derive(Deserialize)]
struct Answer {
    data: Data,
}

#[derive(Deserialize)]
struct Data {
    repository: Open,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Open {
    pull_requests: Nodes<Pull>,
    issues: Nodes<Issue>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Nodes<T> {
    total_count: usize,
    #[serde(default = "Vec::new")]
    nodes: Vec<T>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pull {
    number: u64,
    title: String,
    updated_at: String,
    files: Option<Nodes<File>>,
}

#[derive(Deserialize)]
struct File {
    path: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Issue {
    number: u64,
    title: String,
    updated_at: String,
    assignees: Nodes<serde_json::Value>,
}

pub fn look(options: &Look) -> Result<()> {
    let open = read::<Answer>(&options.open)?.data.repository;
    print!("{}", report(&open, &options.before)?);
    Ok(())
}

fn report(open: &Open, before: &str) -> Result<String> {
    let mut files = BTreeMap::<&str, Vec<u64>>::new();
    let pulls = &open.pull_requests.nodes;
    let mut partial = open.pull_requests.total_count > pulls.len()
        || open.issues.total_count > open.issues.nodes.len();
    for pull in pulls {
        for file in pull.files.iter().flat_map(|files| &files.nodes) {
            files.entry(&file.path).or_default().push(pull.number);
        }
        partial |= pull
            .files
            .as_ref()
            .is_none_or(|files| files.total_count > files.nodes.len());
    }
    // The same pull requests often share many files.
    let mut shared = BTreeMap::<Vec<u64>, Vec<&str>>::new();
    for (path, mut numbers) in files {
        if numbers.len() > 1 {
            numbers.sort_unstable();
            shared.entry(numbers).or_default().push(path);
        }
    }
    let mut text = String::from("## Pull requests that change the same files\n\n");
    if shared.is_empty() {
        text.push_str("None.\n");
    }
    for (numbers, paths) in &shared {
        let numbers: Vec<_> = numbers.iter().map(|number| format!("#{number}")).collect();
        let few: Vec<_> = paths.iter().take(5).map(|path| quote(path)).collect();
        let more = paths.len().saturating_sub(few.len());
        write!(text, "- {}: {}", numbers.join(", "), few.join(", "))?;
        if more > 0 {
            write!(text, ", and {more} more")?;
        }
        text.push('\n');
    }
    let day = before.get(..10).unwrap_or(before);
    // Times are in UTC and in one format, so they compare as text.
    let quiet = |time: &str| time < before;
    let mut list = |head: &str, items: Vec<(u64, &str, &str)>| -> Result<()> {
        writeln!(text, "\n## {head} without any change since {day}\n")?;
        if items.is_empty() {
            text.push_str("None.\n");
        }
        for (number, title, time) in items {
            let last = time.get(..10).unwrap_or(time);
            writeln!(text, "- #{number} {}, last changed on {last}", quote(title))?;
        }
        Ok(())
    };
    let old = pulls.iter().filter(|pull| quiet(&pull.updated_at));
    let old = old.map(|pull| (pull.number, pull.title.as_str(), pull.updated_at.as_str()));
    list("Open pull requests", old.collect())?;
    let kept = open.issues.nodes.iter();
    let kept = kept.filter(|issue| issue.assignees.total_count > 0 && quiet(&issue.updated_at));
    let kept = kept.map(|issue| {
        (
            issue.number,
            issue.title.as_str(),
            issue.updated_at.as_str(),
        )
    });
    list("Assigned issues for agents", kept.collect())?;
    if partial {
        text.push_str(
            "\nThere is more than this list covers: it reads 100 pull requests, 100 files of each, and 100 issues.\n",
        );
    }
    Ok(text)
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Task {
    Review,
    Split,
}

#[derive(clap::Args)]
pub struct Advise {
    #[arg(long)]
    policy: PathBuf,
    #[arg(long)]
    task: Task,
    /// The name of the project, as in owner/name
    #[arg(long)]
    repository: String,
    #[arg(long)]
    repository_id: u64,
    /// The issue or the pull request with its number, title, and body
    #[arg(long)]
    item: PathBuf,
    /// The commit of the project whose files the agent reads
    #[arg(long)]
    base: String,
    #[arg(long)]
    agent: Agent,
    #[arg(long)]
    provider: Option<Provider>,
    #[arg(long)]
    model: String,
    #[arg(long, default_value = "high")]
    effort: Effort,
    /// Percent of each Claude subscription limit to leave in reserve.
    #[arg(long, default_value_t = 50, value_parser = clap::value_parser!(u8).range(..100))]
    keep: u8,
    /// Plan it whether the policy allows it or not, since a test server stands in for the provider
    #[arg(long)]
    rehearse: bool,
    /// The file for the plan
    #[arg(long)]
    output: PathBuf,
}

#[derive(Deserialize)]
struct Item {
    number: u64,
    title: String,
    body: Option<String>,
}

/// What the scripts need that also run the agents of contributors.
#[derive(Deserialize, Serialize)]
struct Plan {
    repository: Repository,
    number: u64,
    base: String,
    task: Task,
    /// Whether the policy lets the advice become a comment.
    comment: bool,
    #[serde(flatten)]
    lent: Lent,
    policy: Policy,
}

pub fn advise(options: &Advise) -> Result<()> {
    let mut policy = Policy::read(&options.policy)?;
    let duty = policy.duty.clone();
    let (allowed, name, start) = match options.task {
        Task::Review => (duty.review, "review", include_str!("../agents/review.md")),
        Task::Split => (duty.split, "split", include_str!("../agents/split.md")),
    };
    ensure!(
        allowed || options.rehearse,
        "the policy does not allow this, so set `{name} = true` under `[duty]` first"
    );
    ensure!(object(&options.base), "the base is no commit");
    policy.check_effort(options.effort)?;
    let provider = gate::provider(options.agent, options.provider, &policy)?;
    let mut rules = policy.clone();
    rules.simple = None;
    if options.task == Task::Review {
        if !duty.review_only.is_empty() {
            ensure!(
                !policy.allows_model(options.model.trim(), true),
                "choose a model outside the implementation lists for this review"
            );
            rules.models.clone_from(&duty.review_only);
        }
        // A fresh home and a fixed image. Never restore settings, run setup, or fetch modules from the project under review.
        policy.environment.image = "debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979".into();
        policy.environment.variables.clear();
        policy.environment.setup.clear();
        policy.environment.submodules = false;
    }
    let model = gate::model(&options.model, &rules)?;
    if options.task == Task::Review && !duty.review_models.is_empty() {
        let mut review = rules.clone();
        review.models.clone_from(&duty.review_models);
        ensure!(
            review.allows_model(model, false),
            "choose a model from duty.review_models"
        );
    }
    let item: Item = read(&options.item)?;
    let body = text::clean(item.body.as_deref().unwrap_or_default());
    let body: String = body.chars().take(LONGEST).collect();
    let head = start
        .replace("{number}", &item.number.to_string())
        .replace("{repository}", &options.repository)
        .replace("{patch}", PATCH)
        .replace("{base}", &options.base)
        .replace("{tokens}", &duty.tokens.to_string())
        .replace("{minutes}", &policy.limits.minutes.to_string())
        .replace("{files}", &policy.limits.files.to_string())
        .replace("{lines}", &policy.limits.lines.to_string());
    let plan = Plan {
        repository: Repository {
            name: options.repository.clone(),
            id: options.repository_id,
        },
        number: item.number,
        base: options.base.clone(),
        task: options.task,
        comment: duty.comment && !options.rehearse,
        lent: Lent {
            agent: options.agent,
            release: options.agent.release()?,
            provider,
            model: model.to_owned(),
            effort: options.effort,
            limits: Limits {
                tokens: duty.tokens,
                requests: 100,
            },
            // A subscription here is that of a maintainer, who needs it for other work too.
            keep: options.keep,
            prompt: format!("{head}\n# {}\n\n{body}\n", text::clean(&item.title)),
        },
        policy,
    };
    std::fs::write(&options.output, serde_json::to_string(&plan)?)?;
    Ok(())
}

#[derive(clap::Args)]
pub struct Advice {
    #[arg(long)]
    plan: PathBuf,
    /// The last message of the agent
    #[arg(long)]
    answer: PathBuf,
    #[arg(long)]
    ledger: PathBuf,
}

pub fn advice(options: &Advice) -> Result<()> {
    let plan: Plan = read(&options.plan)?;
    plan.policy.check_effort(plan.lent.effort)?;
    let usage: crate::ledger::Report = read(&options.ledger)?;
    ensure!(
        usage.sent_effort == Some(plan.lent.effort),
        "the proxy did not confirm the planned effort"
    );
    ensure!(
        usage.provider == plan.lent.provider
            && !usage.models.is_empty()
            && usage.unmetered == 0
            && usage
                .models
                .iter()
                .all(|entry| entry.requested == plan.lent.model
                    && crate::verify::same(&entry.requested, &entry.served)
                    && (plan.task != Task::Review
                        || plan.policy.duty.review_only.is_empty()
                        || !plan.policy.allows_model(&entry.served, true))),
        "cannot confirm the model that gave this advice"
    );
    let answer = std::fs::read(&options.answer)?;
    let answer = pack::shown(&String::from_utf8_lossy(&answer), ROOM);
    let what = match plan.task {
        Task::Review => "A first review",
        Task::Split => "A proposal to split this issue",
    };
    let (agent, model) = (plan.lent.agent, quote(&plan.lent.model));
    let effort = plan.lent.effort.name();
    println!(
        "**{what} by {agent:?} with {model} ({effort} effort requested).** It is only advice. A model can be wrong, and the text that it read can mislead it, so a person decides.\n\n{answer}"
    );
    Ok(())
}

#[cfg(test)]
mod tests;
