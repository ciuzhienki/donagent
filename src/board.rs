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
    text::grouped,
    verify::{cell, quote},
};

/// The most pull requests in the second table.
const LATEST: usize = 30;

#[derive(clap::Args)]
pub struct Options {
    #[arg(long)]
    policy: PathBuf,
    /// Account numbers to omit, or "all" for an aggregate board
    #[arg(long)]
    hidden: Option<PathBuf>,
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
    visibility: Option<String>,
    default_branch_ref: Branch,
    pull_requests: Nodes<Pull>,
}

impl Repository {
    fn public(&self) -> bool {
        self.visibility.as_deref() == Some("PUBLIC")
    }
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
    #[serde(default)]
    head_ref_name: String,
    is_cross_repository: Option<bool>,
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
    #[serde(rename = "databaseId")]
    id: Option<u64>,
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

fn issues(repository: &Repository, label: Option<&str>) -> Result<Url> {
    let page = format!("https://github.com/{}/issues", repository.name_with_owner);
    let mut search = String::from("is:issue is:open");
    if let Some(label) = label {
        write!(search, " label:\"{label}\"")?;
    }
    Ok(Url::parse_with_params(&page, [("q", search)])?)
}

/// Give the first step before the rankings, even when nobody has contributed yet.
fn invitation(repository: &Repository, policy: &Policy) -> Result<String> {
    if !policy.open {
        return Ok(String::new());
    }
    let link = issues(repository, policy.require_label.then_some(&policy.label))?;
    let mut text = format!("**Lend a model**\n\n1. [Choose an issue for an agent]({link}).");
    if !policy.require_label {
        text.push_str(" Skip the board and compute jobs. No maintainer label is needed.");
    }
    if policy.claim.is_some() {
        text.push_str(" If it is unassigned, comment `/donagent take` and wait for the reply.");
    }
    // Only public projects can be named in a contributor's public repository for runs.
    if repository.public() {
        text.push_str("\n2. [Get `join`](https://github.com/ciuzhienki/donagent/blob/main/docs/contributors.md#setup) and replace `LINK` in `bash join --dry-run LINK` with the issue link. Omit `--dry-run` to request a plan.");
    } else {
        text.push_str(
            "\n2. In the Actions form of this repository, enter the issue number under `work`.",
        );
    }
    text.push_str("\n3. Check the plan before approval. If the tests pass, review the change and ");
    if repository.public() && policy.submit {
        text.push_str("copy the `/donagent submit` comment from the run summary to the issue.\n\n");
    } else {
        text.push_str("follow the run summary to publish it.\n\n");
    }
    let jobs = jobs(repository, policy)?;
    if !jobs.is_empty() {
        writeln!(
            text,
            "**Lend computing time**\n\nChoose a job below. Jobs need no claim or model key.\n\n{jobs}"
        )?;
    }
    Ok(text)
}

fn jobs(repository: &Repository, policy: &Policy) -> Result<String> {
    let mut jobs = String::new();
    for (name, job) in &policy.jobs {
        if job.tee.is_some() && !repository.public() {
            continue;
        }
        let mut places = Vec::new();
        if job.on_github() {
            places.push("GitHub".to_owned());
        }
        if let Some(tee) = &job.tee {
            for platform in [
                crate::job::tee::Platform::Phala,
                crate::job::tee::Platform::Gcp,
            ] {
                if tee.pins(platform).is_some() {
                    places.push(format!("{} TDX", platform.name()));
                }
            }
        }
        for machine in &job.machines {
            if policy.machines.contains_key(machine) {
                places.push(quote(machine));
            } else if !places.iter().any(|place| place == "a registered machine") {
                places.push("a registered machine".to_owned());
            }
        }
        if job.elsewhere {
            places.push("any other machine".into());
        }
        let place = places.join(", ");
        let link = issues(repository, Some(&job.label))?;
        let signed = if !job.on_github() && job.tee.is_none() && !job.elsewhere {
            " Only a listed owner can bring a signed answer."
        } else {
            ""
        };
        let how = if !repository.public() {
            "Choose `compute` in Actions."
        } else if job.tee.is_some() {
            "[Check the cost and setup](https://github.com/ciuzhienki/donagent/blob/main/docs/tdx.md)"
        } else {
            "[Choose `6` in `join`](https://github.com/ciuzhienki/donagent/blob/main/docs/compute.md#compute-an-answer)."
        };
        writeln!(
            jobs,
            "- Job {} accepts answers from {place}. [Choose an issue]({link}).{signed} {how}",
            quote(name)
        )?;
    }
    Ok(jobs)
}

/// The choices and limits behind the invitation.
fn offer(policy: &Policy) -> Result<String> {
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
    let work = if policy.open && !policy.require_label {
        "ordinary issues without a required label and your own pull requests".into()
    } else if policy.open {
        format!(
            "issues with {} and your own pull requests",
            quote(&policy.label)
        )
    } else {
        "none for now".into()
    };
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
        "\n## What can help here\n\n- Agents: {}, each with a key or a subscription of the contributor\n- Providers: {}\n- Models: {}\n- Machines for agents: those of GitHub, in the account of the contributor\n- Work: {work}\n{machines}",
        agents.collect::<Vec<_>>().join(", "),
        providers.join(", "),
        models,
    ))
}

pub fn run(options: &Options) -> Result<()> {
    let policy = Policy::read(&options.policy)?;
    let pages: Vec<Page> = read(&options.pages)?;
    let first = pages.first().context("GitHub did not answer")?;
    let privacy: Option<Privacy> = options.hidden.as_ref().map(|path| read(path)).transpose()?;
    let mut public = policy;
    if let Some(privacy) = &privacy {
        public
            .machines
            .retain(|_, machine| !privacy.hides(Some(machine.id)));
    }
    let start = invitation(&first.data.repository, &public)?;
    let offer = offer(&public)?;
    let notice = match &privacy {
        Some(privacy) if privacy.all => {
            "This board shows totals only. GitHub activity remains public.\n\n"
        }
        Some(_) => {
            "To hide your contributions here, comment `/donagent hide` on this board. Use `/donagent show` to return. Comments, earlier versions, and GitHub activity remain public.\n\n"
        }
        None => "",
    };
    print!("{start}{notice}{}{offer}", board(&pages, privacy.as_ref())?);
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Privacy {
    all: bool,
    hidden: HashSet<u64>,
}

impl Privacy {
    fn hides(&self, id: Option<u64>) -> bool {
        self.all || id.is_none_or(|id| self.hidden.contains(&id))
    }
}

fn board(pages: &[Page], privacy: Option<&Privacy>) -> Result<String> {
    let mut anonymous = Person::default();
    let mut hidden = 0;
    let mut shown = 0;
    let mut people = BTreeMap::new();
    let mut counted = HashSet::new();
    let mut latest = String::new();
    let pulls = pages.iter().flat_map(|page| {
        let repository = &page.data.repository;
        // Work for another branch counts once a pull request brings it to this one.
        let main = |pull: &&Pull| pull.base_ref_name == repository.default_branch_ref.name;
        repository.pull_requests.nodes.iter().filter(main)
    });
    // GitHub returns the current login on direct work. Older Submit records keep the name at submission.
    let mut names = BTreeMap::new();
    for pull in pulls.clone() {
        if let Some(author) = &pull.author
            && !submit::program(&author.kind, &author.login)
            && let Some(id) = author.id
        {
            names.insert(id, author.login.clone());
        }
    }
    let known = pulls.filter_map(|pull| Some((pull, evidence(pull)?, pull.author.as_ref()?)));
    for (pull, (summary, sources), author) in known {
        let Some(login) = person(author, &sources) else {
            continue;
        };
        let id = if submit::program(&author.kind, &author.login) {
            pull.is_cross_repository
                .filter(|cross| !cross)
                .and_then(|_| submit::person(&pull.head_ref_name))
        } else {
            author.id
        };
        let login = match id {
            Some(id) => names.entry(id).or_insert(login).clone(),
            None => login,
        };
        let hide = privacy.is_some_and(|settings| settings.hides(id));
        let person = if hide {
            hidden += 1;
            &mut anonymous
        } else {
            people
                .entry((login.clone(), id))
                .or_insert_with(Person::default)
        };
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
        if !hide && shown < LATEST {
            shown += 1;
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
    let mut text = String::from("## Contributors\n\n");
    if hidden > 0 {
        writeln!(
            text,
            "Anonymous contributions across {hidden} pull requests ({} merged, {} open).\n",
            anonymous.merged, anonymous.open
        )?;
    }
    if people.is_empty() {
        if hidden == 0 {
            text += "No recorded work yet.\n";
        }
        return Ok(text);
    }
    let mut people: Vec<_> = people
        .into_iter()
        .map(|((login, _), person)| (login, person))
        .collect();
    // Only merged work counts, so that spending tokens or starting runs leads nowhere.
    let worth = |person: &Person| (person.merged, person.proven);
    people.sort_by_key(|(_, person)| Reverse(worth(person)));
    let ranks: Vec<_> = people
        .iter()
        .map(|(_, person)| 1 + people.partition_point(|(_, other)| worth(other) > worth(person)))
        .collect();
    text.push_str(
        "| Rank | Contributor | Merged | Open | Signed runs | Models and jobs | Tokens | Answers to jobs |\n| --- | --- | --- | --- | --- | --- | --- | --- |\n",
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
