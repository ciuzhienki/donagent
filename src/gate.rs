//! Plans the run that a contributor pays for.
use std::{collections::BTreeMap, fmt::Write as _, path::PathBuf};

use anyhow::{Context as _, Result, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::{
    change::Repository,
    ledger,
    policy::{Policy, hex},
    provider::Provider,
    record::read,
};

mod work;

use work::{Contributor, Item, Kind, Work};

const RELEASES: &str = include_str!("../agents/releases.toml");
const PROMPT: &str = include_str!("../agents/prompt.md");
/// Fewer tokens than this are gone before an agent has read a project.
const LEAST_TOKENS: u64 = 20_000;

#[derive(
    Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize, clap::ValueEnum,
)]
#[serde(rename_all = "lowercase")]
pub enum Agent {
    Agy,
    Claude,
    Codex,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Effort {
    Low,
    Medium,
    High,
}

/// The program of an agent, fixed by its checksum.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Release {
    pub version: String,
    #[serde(flatten)]
    pub program: Download,
    /// Other programs that it starts, by the names that it looks for beside itself.
    #[serde(default)]
    pub helpers: BTreeMap<String, Download>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Download {
    pub url: String,
    pub sha256: String,
    /// The program inside an archive.
    #[serde(default)]
    pub member: String,
}

/// The issue or the pull request that a run works on.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Task {
    pub kind: Kind,
    pub number: u64,
    /// The hash of the title and the text that the agent reads.
    pub sha256: String,
    /// Whether it had the label for simple work.
    #[serde(default)]
    pub simple: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Plan {
    pub repository: Repository,
    /// The repository that gets the branch, which has the base too.
    pub fork: String,
    pub base: String,
    pub task: Task,
    pub title: String,
    /// The branch of the pull request, which waits for the change.
    pub branch: Option<String>,
    pub agent: Agent,
    pub release: Release,
    pub provider: Provider,
    pub model: String,
    pub effort: Effort,
    pub limits: ledger::Limits,
    /// The percent of each limit of a subscription that the run leaves unused.
    pub keep: u8,
    pub policy: Policy,
    /// Whether the policy is that of the contributor, as the project has none.
    pub guest: bool,
    pub prompt: String,
}

#[derive(clap::Args)]
pub struct Options {
    #[arg(long)]
    policy: PathBuf,
    /// The name of the project, as in owner/name
    #[arg(long)]
    repository: String,
    /// The number of the project on GitHub
    #[arg(long)]
    repository_id: u64,
    /// The name of the repository that gets the branch
    #[arg(long)]
    fork: String,
    /// The list of issues and pull requests to choose from, as queries/work.graphql asks for them, with null for each one that does not exist
    #[arg(long)]
    work: PathBuf,
    #[command(flatten)]
    contributor: Contributor,
    /// The names of the artifacts of earlier runs in the repository of the contributor, one on each line
    #[arg(long)]
    artifacts: PathBuf,
    /// The commit that the agent starts from, unless it goes on with a pull request
    #[arg(long)]
    base: String,
    #[arg(long)]
    agent: Agent,
    /// The provider of the key, if not the usual one of the agent
    #[arg(long)]
    provider: Option<Provider>,
    #[arg(long)]
    model: String,
    #[arg(long, default_value = "medium")]
    effort: Effort,
    /// The most tokens for this run
    #[arg(long)]
    tokens: u64,
    /// The most tokens for all runs of a day
    #[arg(long)]
    daily_tokens: u64,
    #[arg(long, default_value_t = 300)]
    requests: u64,
    /// The percent of each limit of a subscription that the run leaves unused
    #[arg(long, default_value_t = 5, value_parser = clap::value_parser!(u8).range(..100))]
    keep: u8,
    /// The day in UTC, as in 20261231
    #[arg(long)]
    day: String,
    /// The directory for plan.json and summary.md
    #[arg(long)]
    output: PathBuf,
}

impl Agent {
    fn provider(self, wanted: Option<Provider>) -> Result<Provider> {
        let known: &[Provider] = match self {
            Self::Agy => &[Provider::Gemini],
            Self::Claude => &[
                Provider::Anthropic,
                Provider::Subscription,
                Provider::OpenRouter,
            ],
            Self::Codex => &[Provider::OpenAi, Provider::OpenRouter],
        };
        let provider = wanted.or_else(|| known.first().copied());
        provider
            .filter(|provider| known.contains(provider))
            .with_context(|| format!("{self:?} does not work with this provider"))
    }

    fn release(self) -> Result<Release> {
        releases()?
            .remove(&self)
            .context("the agent has no release")
    }
}

/// The agents that a run can use.
pub fn releases() -> Result<BTreeMap<Agent, Release>> {
    Ok(toml::from_str(RELEASES)?)
}

fn prompt(plan: &Plan, text: &str) -> String {
    let number = plan.task.number;
    let (work, source) = match plan.task.kind {
        Kind::Issue if plan.guest => (format!("issue {number}"), "The issue follows."),
        Kind::Issue => (
            format!("issue {number}"),
            "The issue follows. A maintainer has read it, but someone else may have written it.",
        ),
        Kind::Pull => (
            format!("pull request {number}"),
            "The pull request follows, with the feedback that still needs an answer. The files already hold its changes. Answer each point of the feedback, and do not start over.",
        ),
    };
    let deny = plan.policy.deny.iter().map(String::as_str);
    let closed: Vec<_> = [".github/"].into_iter().chain(deny).collect();
    let head = PROMPT
        .replace("{repository}", &plan.repository.name)
        .replace("{closed}", &closed.join("`, `"))
        .replace("{files}", &plan.policy.limits.files.to_string())
        .replace("{lines}", &plan.policy.limits.lines.to_string())
        .replace("{test}", &plan.policy.environment.test)
        .replace("{work}", &work)
        .replace("{source}", source);
    format!("{head}\n# {}\n\n{text}\n", plan.title)
}

/// Tells the contributor what a run will do, before the key is used.
fn summary(plan: &Plan, skipped: &[(u64, String)]) -> Result<String> {
    let mut text = String::new();
    writeln!(text, "## Planned run\n\n| Item | Value |\n| --- | --- |")?;
    let (name, number) = (&plan.repository.name, plan.task.number);
    // GitHub leads from here to the pull request, if it is one.
    let link = format!("[{name}#{number}](https://github.com/{name}/issues/{number})");
    let item = match plan.task.kind {
        Kind::Issue => "Issue",
        Kind::Pull => "Pull request",
    };
    for (item, value) in [
        (item, link),
        (
            "Agent",
            format!("{:?} {}", plan.agent, plan.release.version),
        ),
        (
            "Provider",
            plan.provider
                .base()
                .trim_start_matches("https://")
                .to_owned(),
        ),
        ("Model", format!("{} ({:?})", plan.model, plan.effort)),
        ("Most tokens", plan.limits.tokens.to_string()),
        ("Most requests", plan.limits.requests.to_string()),
        ("Most minutes", plan.policy.limits.minutes.to_string()),
    ] {
        writeln!(text, "| {item} | {value} |")?;
    }
    if plan.provider == Provider::Subscription {
        writeln!(
            text,
            "| Left of each limit of your plan | {} percent or more |",
            plan.keep
        )?;
    }
    if plan.guest {
        writeln!(text, "| Rules | yours, as the project has none |")?;
    }
    if !skipped.is_empty() {
        writeln!(text, "\n## Skipped\n")?;
    }
    for (number, reason) in skipped {
        writeln!(text, "- {name}#{number}: {reason}")?;
    }
    // The page of the issue may say something else by now.
    let longest = plan.prompt.split(|c| c != '`').map(str::len).max();
    let fence = "`".repeat(longest.unwrap_or(0).max(2) + 1);
    writeln!(
        text,
        "\n## Task\n\nThe agent gets this text, whatever the page says later.\n\n{fence}text\n{}\n{fence}",
        plan.prompt.trim_end()
    )?;
    Ok(text)
}

pub fn run(options: &Options) -> Result<()> {
    let policy = Policy::read(&options.policy)?;
    ensure!(policy.open, "this repository takes no work from agents now");
    let model = options.model.trim();
    let plain = |c: char| c.is_ascii_alphanumeric() || "-._/:".contains(c);
    ensure!(
        !model.is_empty()
            && model.len() <= 80
            && model.chars().all(plain)
            && !model.starts_with('-'),
        "this is no name of a model"
    );
    // OpenRouter reads this part of a name as a wish for a web search, which leaves the sandbox and costs extra.
    ensure!(
        !model
            .split(':')
            .skip(1)
            .any(|part| part.eq_ignore_ascii_case("online")),
        "a model with :online searches the web, which runs may not do"
    );
    ensure!(
        policy.allows_model(model, true),
        "this repository does not accept {model}"
    );
    let items: Vec<Option<Item>> = read(&options.work)?;
    let items: Vec<_> = items.into_iter().flatten().collect();
    let artifacts = std::fs::read_to_string(&options.artifacts)?;
    let tried = |task: &str| ledger::tried(artifacts.lines(), task);
    let (work, skipped) = options.contributor.choose(&items, &policy, model, tried)?;
    let hash = work.sha256();
    let Work {
        kind,
        number,
        title,
        text,
        head,
        simple,
    } = work;
    let (base, branch) = head.map_or((options.base.clone(), None), |(base, branch)| {
        (base, Some(branch))
    });

    ensure!(hex(&base, 40), "the base is no commit");

    let spent = ledger::spent(artifacts.lines(), &options.day);
    let left = options.daily_tokens.saturating_sub(spent);
    let tokens = options.tokens.min(left);
    if tokens < LEAST_TOKENS {
        bail!(
            "{left} tokens are left for today, and this run asks for {}; a run needs {LEAST_TOKENS} or more",
            options.tokens
        );
    }

    let mut plan = Plan {
        repository: Repository {
            name: options.repository.clone(),
            id: options.repository_id,
        },
        fork: options.fork.clone(),
        base,
        task: Task {
            kind,
            number,
            sha256: hash,
            simple,
        },
        title,
        branch,
        agent: options.agent,
        release: options.agent.release()?,
        provider: options.agent.provider(options.provider)?,
        model: model.to_owned(),
        effort: options.effort,
        limits: ledger::Limits {
            tokens,
            requests: options.requests,
        },
        keep: options.keep,
        policy,
        guest: options.contributor.guest,
        prompt: String::new(),
    };
    plan.prompt = prompt(&plan, &text);
    let write = |name: &str, text: String| std::fs::write(options.output.join(name), text);
    write("summary.md", summary(&plan, &skipped)?)?;
    write("plan.json", serde_json::to_string(&plan)?)?;
    Ok(())
}

#[cfg(test)]
mod tests;
