//! Lists the people whose agents helped, from the comments with evidence on pull requests. GitHub keeps those, while it deletes statuses and runs after some months.
use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashSet},
    fmt::Write as _,
    path::PathBuf,
};

use anyhow::{Context as _, Result};
use clap::ValueEnum as _;
use reqwest::Url;
use serde::Deserialize;

use crate::{
    gate,
    policy::{Evidence, Policy},
    provider::Provider,
    record::{MARK, Source, Summary, read, sources},
    submit,
    verify::{cell, quote},
};

/// The most pull requests in the second table.
const LATEST: usize = 30;

#[derive(clap::Args)]
pub struct Options {
    #[arg(long)]
    policy: PathBuf,
    /// The answers of GitHub to queries/board.graphql
    pages: PathBuf,
}

#[derive(Deserialize)]
struct Page {
    data: Data,
}

#[derive(Deserialize)]
struct Data {
    repository: Repository,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Repository {
    name_with_owner: String,
    default_branch_ref: Branch,
    pull_requests: Nodes<Pull>,
}

#[derive(Deserialize)]
struct Branch {
    name: String,
}

#[derive(Deserialize)]
struct Nodes<T> {
    nodes: Vec<T>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pull {
    base_ref_name: String,
    number: u64,
    title: String,
    url: String,
    state: String,
    author: Option<Actor>,
    head_repository: Option<Place>,
    comments: Nodes<Comment>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Place {
    name_with_owner: String,
}

#[derive(Deserialize)]
struct Actor {
    login: String,
    #[serde(rename = "__typename", default)]
    kind: String,
}

#[derive(Deserialize)]
struct Comment {
    body: String,
    author: Option<Actor>,
    editor: Option<Actor>,
}

#[derive(Default)]
struct Person {
    merged: u64,
    /// Merged pull requests whose every commit GitHub signed.
    proven: u64,
    open: u64,
    tokens: u64,
    /// The answers to jobs, and the seconds that machines of GitHub computed for them.
    answers: u64,
    seconds: u64,
    models: Vec<String>,
    /// The runs that GitHub signed, and all runs.
    signed: u64,
    runs: u64,
    /// The repository of the latest runs.
    place: Option<String>,
}

/// The person behind a pull request. A workflow opens some for others, and then the runs tell.
fn person(author: &Actor, sources: &[Source]) -> Option<String> {
    if submit::program(&author.kind, &author.login) {
        sources.iter().rev().find_map(|source| source.by.clone())
    } else {
        Some(author.login.clone())
    }
}

/// Reads the comment that a workflow of the repository left, unless a person wrote or changed it.
fn evidence(pull: &Pull) -> Option<(Summary, Vec<Source>)> {
    let program = |actor: &Actor| submit::program(&actor.kind, &actor.login);
    let text = pull.comments.nodes.iter().find_map(|comment| {
        let own = comment.author.as_ref().is_some_and(program)
            && comment.editor.as_ref().is_none_or(program);
        comment.body.strip_prefix(MARK).filter(|_| own)
    })?;
    Some((text.lines().next()?.parse().ok()?, sources(text)))
}

/// Writes a number with a comma between each group of three digits.
fn grouped(number: u64) -> String {
    let mut text = number.to_string();
    let mut end = text.len();
    while end > 3 {
        end -= 3;
        text.insert(end, ',');
    }
    text
}

/// Tells what contributors can use here, and where work waits for them.
fn offer(repository: &Repository, policy: &Policy) -> Result<String> {
    let releases = gate::releases()?.into_iter();
    let agents = releases.map(|(agent, release)| format!("{agent:?} {}", release.version));
    let list = |models: &[String]| -> String {
        let models: Vec<_> = models.iter().map(|model| quote(model)).collect();
        models.join(", ")
    };
    let mut models = list(&policy.models);
    if models.is_empty() {
        models.push_str("any");
    }
    if let Some(simple) = &policy.simple {
        let more = list(&simple.models);
        write!(
            models,
            "; with the label {} also {more}",
            quote(&simple.label)
        )?;
    }
    let issues = format!("https://github.com/{}/issues", repository.name_with_owner);
    let find = |label: &str| {
        let search = format!("is:issue is:open label:\"{label}\"");
        Url::parse_with_params(&issues, [("q", search)])
    };
    let link = find(&policy.label)?;
    let work = if policy.open {
        format!("[the open issues for agents]({link}), and pull requests of their own")
    } else {
        "none for now".into()
    };
    let mut jobs = String::new();
    for (name, job) in policy.jobs.iter().filter(|_| policy.open) {
        let mut places = Vec::new();
        if !job.run.trim().is_empty() {
            places.push("GitHub".to_owned());
        }
        places.extend(job.machines.iter().map(|machine| quote(machine)));
        if job.elsewhere {
            places.push("any other machine".into());
        }
        let place = places.join(", ");
        let link = find(&job.label)?;
        writeln!(
            jobs,
            "- Job {}: [the open issues for it]({link}), on {place}",
            quote(name)
        )?;
    }
    let mut providers: Vec<_> = Provider::value_variants().to_vec();
    providers.retain(|provider| policy.allows_provider(*provider));
    let providers: Vec<_> = providers.iter().map(|provider| provider.name()).collect();
    let mut machines = String::from(
        "\n## Machines\n\n| Machine | Owner | About | How it is known |\n| --- | --- | --- | --- |\n| GitHub | the contributor of the run | hosted by GitHub | GitHub vouches for it |\n",
    );
    for (name, machine) in &policy.machines {
        let (name, owner, about) = (cell(name), cell(&machine.owner), cell(&machine.about));
        writeln!(
            machines,
            "| {name} | {owner} | {about} | A maintainer vouches for its key |"
        )?;
    }
    Ok(format!(
        "\n## What can help here\n\n- Agents: {}, each with a key or a subscription of the contributor\n- Providers: {}\n- Models: {}\n- Machines for agents: those of GitHub, in the account of the contributor\n- Work: {work}\n{jobs}{machines}",
        agents.collect::<Vec<_>>().join(", "),
        providers.join(", "),
        models,
    ))
}

pub fn run(options: &Options) -> Result<()> {
    let policy = Policy::read(&options.policy)?;
    let pages: Vec<Page> = read(&options.pages)?;
    let first = pages.first().context("GitHub did not answer")?;
    let offer = offer(&first.data.repository, &policy)?;
    print!("{}{offer}", board(&pages)?);
    Ok(())
}

fn board(pages: &[Page]) -> Result<String> {
    let mut people = BTreeMap::<String, Person>::new();
    let mut counted = HashSet::new();
    let mut latest = String::new();
    let pulls = pages.iter().flat_map(|page| {
        let repository = &page.data.repository;
        // Work for another branch counts once a pull request brings it to this one.
        let main = |pull: &&Pull| pull.base_ref_name == repository.default_branch_ref.name;
        repository.pull_requests.nodes.iter().filter(main)
    });
    let known = pulls.filter_map(|pull| Some((pull, evidence(pull)?, pull.author.as_ref()?)));
    for (index, (pull, (summary, sources), author)) in known.enumerate() {
        let Some(login) = person(author, &sources) else {
            continue;
        };
        let person = people.entry(login.clone()).or_default();
        person.merged += u64::from(pull.state == "MERGED");
        let proven = summary.evidence == Evidence::Attested && summary.share.is_none();
        person.proven += u64::from(pull.state == "MERGED" && proven);
        person.open += u64::from(pull.state == "OPEN");
        // Older comments do not name the repository of a run, which then had the branch too.
        let place = sources.iter().rev().find_map(|source| source.place.clone());
        let head = pull.head_repository.as_ref();
        person.place = person
            .place
            .take()
            .or(place)
            .or_else(|| head.map(|head| head.name_with_owner.clone()));
        // A second pull request can have the same runs, if the first one was closed.
        let new = sources
            .iter()
            .filter(|source| counted.insert((source.run, source.attempt)));
        for source in new {
            person.runs += 1;
            person.signed += u64::from(source.evidence == Evidence::Attested);
            person.tokens = person.tokens.saturating_add(source.tokens);
            person.answers += u64::from(source.job.is_some());
            person.seconds = person.seconds.saturating_add(source.seconds.unwrap_or(0));
        }
        for model in &summary.models {
            if !person.models.contains(model) {
                person.models.push(model.clone());
            }
        }
        if index < LATEST {
            let share = summary
                .share
                .map(|(known, total)| format!(", {known} of {total} commits"));
            writeln!(
                latest,
                "| [#{}]({}) {} | {} | {} | {} | {} | {}{} |",
                pull.number,
                pull.url,
                cell(&pull.title),
                login,
                pull.state.to_lowercase(),
                cell(&summary.models.join(" + ")),
                grouped(summary.tokens),
                summary.evidence.name(),
                share.unwrap_or_default(),
            )?;
        }
    }
    if people.is_empty() {
        return Ok("## Contributors\n\nNo recorded work yet.\n".into());
    }
    let mut people: Vec<_> = people.into_iter().collect();
    // Only merged work counts, so that spending tokens or starting runs leads nowhere.
    let worth = |person: &Person| (person.merged, person.proven);
    people.sort_by_key(|(_, person)| Reverse(worth(person)));
    let ranks: Vec<_> = people
        .iter()
        .map(|(_, person)| 1 + people.partition_point(|(_, other)| worth(other) > worth(person)))
        .collect();
    let mut text = String::from(
        "## Contributors\n\n| Rank | Contributor | Merged | Open | Signed runs | Models and jobs | Tokens | Answers to jobs |\n| --- | --- | --- | --- | --- | --- | --- | --- |\n",
    );
    for (rank, (login, person)) in ranks.into_iter().zip(people) {
        let mut runs = format!("{} of {}", person.signed, person.runs);
        if let Some(place) = person.place {
            runs = format!("[{runs}](https://github.com/{place}/actions/workflows/donagent.yml)");
        }
        let mut answers = person.answers.to_string();
        if person.seconds > 0 {
            let minutes = person.seconds.div_ceil(60);
            write!(answers, ", {} min on GitHub", grouped(minutes))?;
        }
        writeln!(
            text,
            "| {rank} | [{login}](https://github.com/{login}) | {} | {} | {runs} | {} | {} | {answers} |",
            person.merged,
            person.open,
            cell(&person.models.join(", ")),
            grouped(person.tokens),
        )?;
    }
    write!(
        text,
        "\nMerged pull requests decide the rank, and then those with a signed record for each commit. People with the same numbers share a rank. Tokens, computing time, and work that is not merged do not count. The signed runs lead to the page of all runs of a contributor, which also shows those at work now.\n\n## Latest work\n\n| Pull request | Contributor | State | Model or job | Tokens | Evidence |\n| --- | --- | --- | --- | --- | --- |\n{latest}"
    )?;
    Ok(text)
}

#[cfg(test)]
mod tests;
