//! Plans the run that a contributor pays for.
use std::{collections::BTreeMap, fmt::Write as _, path::PathBuf};

use anyhow::{Context as _, Result, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::{
    change::Repository,
    job::{self, Planned},
    ledger,
    policy::{Policy, hex},
    provider::Provider,
    record::read,
};

mod work;

use work::Work;
pub use work::{Contributor, Item, Kind};

const RELEASES: &str = include_str!("../agents/releases.toml");
const PROMPT: &str = include_str!("../agents/prompt.md");
/// Fewer tokens than this are gone before an agent has read a project.
pub const LEAST_TOKENS: u64 = 20_000;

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
    /// Whether the project itself opens the pull request, once the contributor asks for it.
    pub submit: bool,
    pub base: String,
    pub task: Task,
    pub title: String,
    /// The branch of the pull request, which waits for the change.
    pub branch: Option<String>,
    #[serde(flatten)]
    pub means: Means,
    /// The rules of the project. For a job, its label and its check stand in for those of agents.
    pub policy: Policy,
    /// Whether the policy is that of the contributor, as the project has none.
    pub guest: bool,
}

/// What does the work.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(untagged)]
pub enum Means {
    Agent(Box<Lent>),
    Job(Planned),
}

/// An agent, and the quota that it may use.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Lent {
    pub agent: Agent,
    pub release: Release,
    pub provider: Provider,
    pub model: String,
    pub effort: Effort,
    pub limits: ledger::Limits,
    /// The percent of each limit of a subscription that the run leaves unused.
    pub keep: u8,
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
    #[arg(long, required_unless_present = "job")]
    agent: Option<Agent>,
    /// The job to compute instead of an agent, by its name in the policy
    #[arg(long, conflicts_with = "agent")]
    job: Option<String>,
    /// The branch of the fork with an answer to the job that another machine computed
    #[arg(long, requires = "job")]
    answer: Option<String>,
    /// The provider of the key, if not the usual one of the agent
    #[arg(long)]
    provider: Option<Provider>,
    #[arg(long, default_value = "")]
    model: String,
    #[arg(long, default_value = "medium")]
    effort: Effort,
    /// The most tokens for this run
    #[arg(long, default_value_t = 0)]
    tokens: u64,
    /// The most tokens for all runs of a day
    #[arg(long, default_value_t = 0)]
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
    pub fn provider(self, wanted: Option<Provider>) -> Result<Provider> {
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

    pub fn release(self) -> Result<Release> {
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
    let list = |start: &[&str], patterns: &[String]| {
        let more = patterns.iter().map(String::as_str);
        let all: Vec<_> = start.iter().copied().chain(more).collect();
        all.join("`, `")
    };
    let head = PROMPT
        .replace("{repository}", &plan.repository.name)
        .replace("{open}", &list(&[], &plan.policy.allow))
        .replace("{closed}", &list(&[".github/"], &plan.policy.deny))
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
    let mut rows = vec![(item, link)];
    match &plan.means {
        Means::Agent(lent) => {
            let host = lent.provider.base().trim_start_matches("https://");
            rows.extend([
                (
                    "Agent",
                    format!("{:?} {}", lent.agent, lent.release.version),
                ),
                ("Provider", host.to_owned()),
                ("Model", format!("{} ({:?})", lent.model, lent.effort)),
                ("Most tokens", lent.limits.tokens.to_string()),
                ("Most requests", lent.limits.requests.to_string()),
            ]);
            if lent.provider == Provider::Subscription {
                let left = format!("{} percent or more", lent.keep);
                rows.push(("Left of each limit of your plan", left));
            }
        }
        Means::Job(job) => rows.extend([
            ("Job", job.job.clone()),
            ("Computed on", job.machine.name().to_owned()),
            ("Paths", job.paths.join(", ")),
        ]),
    }
    rows.push(("Most minutes", plan.policy.limits.minutes.to_string()));
    if plan.submit {
        let how = "opened by the project, once you ask for it in a comment";
        rows.push(("Pull request", how.to_owned()));
    }
    if plan.guest {
        rows.push(("Rules", "yours, as the project has none".to_owned()));
    }
    for (item, value) in rows {
        writeln!(text, "| {item} | {value} |")?;
    }
    if !skipped.is_empty() {
        writeln!(text, "\n## Skipped\n")?;
    }
    for (number, reason) in skipped {
        writeln!(text, "- {name}#{number}: {reason}")?;
    }
    let (about, shown) = match &plan.means {
        // The page of the issue may say something else by now.
        Means::Agent(lent) => (
            "The agent gets this text, whatever the page says later.",
            lent.prompt.clone(),
        ),
        Means::Job(job) => {
            let check = &plan.policy.environment.test;
            let command = match &job.answer {
                Some(branch) => format!("the answer comes from the branch {branch}"),
                None => job.run.clone(),
            };
            (
                "The first line gives the answer, and the rest checks it on a clean machine.",
                format!("{command}\n{check}"),
            )
        }
    };
    let longest = shown.split(|c| c != '`').map(str::len).max();
    let fence = "`".repeat(longest.unwrap_or(0).max(2) + 1);
    writeln!(
        text,
        "\n## Task\n\n{about}\n\n{fence}text\n{}\n{fence}",
        shown.trim_end()
    )?;
    Ok(text)
}

/// Checks the name of the model.
pub fn model<'a>(model: &'a str, policy: &Policy) -> Result<&'a str> {
    let model = model.trim();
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
        "this repository does not accept {model}, only {}",
        policy.known_models().join(", ")
    );
    Ok(model)
}

/// Finds the provider that pays for an agent, if the project accepts it.
pub fn provider(agent: Agent, wanted: Option<Provider>, policy: &Policy) -> Result<Provider> {
    let provider = agent.provider(wanted)?;
    let known: Vec<_> = policy.providers.iter().map(|known| known.name()).collect();
    ensure!(
        policy.allows_provider(provider),
        "this repository does not accept the provider {}, only {}",
        provider.name(),
        known.join(", ")
    );
    Ok(provider)
}

/// Plans the use of an agent, whose prompt follows once the work is known.
fn lend(options: &Options, policy: &Policy, model: &str, artifacts: &str) -> Result<Lent> {
    let agent = options.agent.context("name an agent or a job")?;
    let provider = provider(agent, options.provider, policy)?;
    let spent = ledger::spent(artifacts.lines(), &options.day);
    let left = options.daily_tokens.saturating_sub(spent);
    let tokens = options.tokens.min(left);
    if tokens < LEAST_TOKENS {
        bail!(
            "{left} tokens are left for today, and this run asks for {}; a run needs {LEAST_TOKENS} or more",
            options.tokens
        );
    }
    Ok(Lent {
        agent,
        release: agent.release()?,
        provider,
        model: model.to_owned(),
        effort: options.effort,
        limits: ledger::Limits {
            tokens,
            requests: options.requests,
        },
        keep: options.keep,
        prompt: String::new(),
    })
}

#[derive(clap::Args)]
pub struct Take {
    #[arg(long)]
    policy: PathBuf,
    /// A list with the issue, as queries/work.graphql asks for it
    #[arg(long)]
    work: PathBuf,
    #[command(flatten)]
    contributor: Contributor,
}

/// Prints when the claim of a contributor on an issue would end, or fails with the reason why they cannot have it.
pub fn take(options: &Take) -> Result<()> {
    let policy = Policy::read(&options.policy)?;
    ensure!(policy.open, "this repository takes no work from agents now");
    let items: Vec<Item> = read(&options.work)?;
    println!("{}", options.contributor.take(&items, &policy)?);
    Ok(())
}

pub fn run(options: &Options) -> Result<()> {
    let mut policy = Policy::read(&options.policy)?;
    ensure!(policy.open, "this repository takes no work from agents now");
    // Many people can answer one job, and nobody hands out claims for a project without rules.
    if options.job.is_some() || options.contributor.guest {
        policy.claim = None;
    }
    let mut items: Vec<Item> = read::<Vec<Option<Item>>>(&options.work)?
        .into_iter()
        .flatten()
        .collect();
    let (model, job) = if let Some(name) = &options.job {
        // The answer to a job is a change of its own, so there is no pull request to go on with.
        items.retain(|item| matches!(item, Item::Issue(_)));
        let mut job = job::plan(
            &mut policy,
            name,
            options.answer.as_deref(),
            options.contributor.actor_id,
        )?;
        job.rehearsal = options.contributor.rehearse;
        ("", Some(job))
    } else {
        (model(&options.model, &policy)?, None)
    };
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

    let means = match job {
        Some(job) => Means::Job(job),
        None => Means::Agent(Box::new(lend(options, &policy, model, &artifacts)?)),
    };
    let mut plan = Plan {
        repository: Repository {
            name: options.repository.clone(),
            id: options.repository_id,
        },
        fork: options.fork.clone(),
        submit: options.contributor.submit,
        base,
        task: Task {
            kind,
            number,
            sha256: hash,
            simple,
        },
        title,
        branch,
        means,
        policy,
        guest: options.contributor.guest,
    };
    let words = prompt(&plan, &text);
    if let Means::Agent(lent) = &mut plan.means {
        lent.prompt = words;
    }
    let write = |name: &str, text: String| std::fs::write(options.output.join(name), text);
    write("summary.md", summary(&plan, &skipped)?)?;
    write("plan.json", serde_json::to_string(&plan)?)?;
    Ok(())
}

#[cfg(test)]
mod tests;
