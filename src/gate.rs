//! Plans the run that a contributor pays for.
use std::{collections::BTreeMap, path::PathBuf};

use anyhow::{Context as _, Result, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::{
    change::Repository,
    job::{self, Planned},
    ledger,
    policy::{Policy, object},
    provider::Provider,
    record::read,
};

mod words;
mod work;

use work::Work;
pub use work::{Contributor, Item, Kind};

const RELEASES: &str = include_str!("../agents/releases.toml");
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

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Effort {
    Low,
    Medium,
    High,
}

/// How the change of a run gets to the project.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Way {
    /// The run pushes a branch to its own repository, or to a fork with a token for it.
    #[default]
    Push,
    /// The contributor publishes it from their machine, so the run needs no access to anything.
    Send,
    /// A workflow of the project opens the pull request, once the contributor asks for it.
    Submit,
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
    /// The repository that has the base, and that gets the branch if the run pushes one: a fork of the contributor, or the project itself.
    pub fork: String,
    pub way: Way,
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
    /// Whether the tests have to pass before the agent starts, which can hardly make others pass than those for its task.
    pub tested: bool,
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
    /// The name of the repository with the base, which gets the branch if the run pushes one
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
    /// Select a measured worker for this run
    #[arg(long, requires = "job", conflicts_with_all = ["answer", "provider"])]
    tee: Option<crate::job::tee::Platform>,
    /// The provider of the key, if not the usual one of the agent
    #[arg(long)]
    provider: Option<Provider>,
    #[arg(long, default_value = "")]
    model: String,
    #[arg(long, default_value = "high")]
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
    /// The attempt of the run, of which only the first one tries the tests before the agent starts
    #[arg(long, default_value_t = 1)]
    attempt: u32,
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
    ensure!(
        options.tee.is_none() || (!options.contributor.guest && !options.contributor.rehearse),
        "TDX work needs the policy of the project and cannot run in a rehearsal"
    );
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
            options.tee,
        )?;
        job.rehearsal = options.contributor.rehearse;
        ("", Some(job))
    } else {
        policy.check_effort(options.effort)?;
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
        way,
        rivals,
    } = work;
    let (base, branch) = head.map_or((options.base.clone(), None), |(base, branch)| {
        (base, Some(branch))
    });

    ensure!(object(&base), "the base is no commit");

    let means = match job {
        Some(job) => Means::Job(job),
        None => Means::Agent(Box::new(lend(options, &policy, model, &artifacts)?)),
    };
    // A pull request may need its tests repaired, and so may an issue, for which a second attempt goes on. GitHub ends a job after six hours, and the agent needs its time too.
    let first = kind == Kind::Issue && options.attempt == 1 && policy.limits.minutes <= 100;
    let mut plan = Plan {
        repository: Repository {
            name: options.repository.clone(),
            id: options.repository_id,
        },
        fork: options.fork.clone(),
        way,
        base,
        task: Task {
            kind,
            number,
            sha256: hash,
            simple,
        },
        title,
        branch,
        tested: first && matches!(means, Means::Agent(_)),
        means,
        policy,
        guest: options.contributor.guest,
    };
    let prompt = words::prompt(&plan, &text);
    if let Means::Agent(lent) = &mut plan.means {
        lent.prompt = prompt;
    }
    let write = |name: &str, text: String| std::fs::write(options.output.join(name), text);
    let summary = words::summary(&plan, options.contributor.rehearse, &rivals, &skipped)?;
    write("summary.md", summary)?;
    write("plan.json", serde_json::to_string(&plan)?)?;
    Ok(())
}

#[cfg(test)]
mod tests;
