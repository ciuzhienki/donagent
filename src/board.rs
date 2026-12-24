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
    verify::cell,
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

/// Reads the comment that a workflow of the repository left, unless a person wrote or changed it.
fn evidence(pull: &Pull) -> Option<(Summary, Vec<Source>)> {
    let program = |actor: &Actor| actor.kind == "Bot" && actor.login == "github-actions";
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
        let models: Vec<_> = models.iter().map(|model| cell(model)).collect();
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
            cell(&simple.label)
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
        places.extend(job.machines.iter().map(|machine| cell(machine)));
        if job.elsewhere {
            places.push("any other machine".into());
        }
        let place = places.join(", ");
        let link = find(&job.label)?;
        writeln!(
            jobs,
            "- Job {}: [the open issues for it]({link}), on {place}",
            cell(name)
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
        let person = people.entry(author.login.clone()).or_default();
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
                author.login,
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
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::{
        job::tests::offering,
        policy::tests::{policy, simple},
        record::RUNS,
    };

    /// A pull request with one comment, whose author and editor are programs or people.
    fn pull(number: u64, author: &str, state: &str, comment: Value) -> Value {
        json!({
            "baseRefName": "main", "number": number, "title": "Fix | it `now`", "url": format!("https://github.com/e/s/pull/{number}"), "state": state,
            "author": {"login": author}, "headRepository": {"nameWithOwner": format!("{author}/s")}, "comments": {"nodes": [
                {"body": "Hello", "author": null, "editor": null}, comment,
            ]},
        })
    }

    /// The comment about runs, each with its number and attempt, its evidence, and its tokens.
    fn comment(text: &str, runs: &[([u64; 2], Evidence, u64)]) -> Value {
        let program = json!({"__typename": "Bot", "login": "github-actions"});
        let runs: Vec<_> = runs
            .iter()
            .map(|&([run, attempt], evidence, tokens)| Source {
                run,
                attempt,
                evidence,
                tokens,
                place: (run == 50).then(|| "spender/runs".into()),
                job: (run == 50).then(|| "search".into()),
                seconds: (run == 50).then_some(61),
            })
            .collect();
        let body = format!("{MARK}{text}\n{RUNS}{} -->\n\n| Commit |", json!(runs));
        json!({"body": body, "author": program, "editor": null})
    }

    fn page(nodes: &[Value]) -> Page {
        let page = json!({"data": {"repository": {
            "nameWithOwner": "e/s", "defaultBranchRef": {"name": "main"}, "pullRequests": {"nodes": nodes},
        }}});
        serde_json::from_value(page).unwrap()
    }

    #[test]
    fn people_see_what_can_help() {
        let repository = page(&[]).data.repository;
        let mut policy = policy();
        policy.label = "for agents".into();
        let text = offer(&repository, &policy).unwrap();
        for part in [
            "Claude 2.",
            "`gemini-4-*`, `gpt-5.5-codex`",
            "](https://github.com/e/s/issues?q=is%3Aissue+is%3Aopen+label%3A%22for+agents%22)",
        ] {
            assert!(text.contains(part), "{text}");
        }
        policy.simple = Some(simple("easy"));
        let text = offer(&repository, &policy).unwrap();
        assert!(text.contains("`gpt-5.5-codex`; with the label `easy` also `z-ai/glm-5.3`\n"));
        (policy.open, policy.models, policy.simple) = (false, Vec::new(), None);
        let text = offer(&repository, &policy).unwrap();
        assert!(text.contains("Models: any\n") && text.contains("Work: none"));

        let mut policy = offering();
        let text = offer(&repository, &policy).unwrap();
        assert!(text.contains("label%3A%22compute%22), on GitHub, `lab`, any other machine\n"));
        policy.jobs.get_mut("search").unwrap().run.clear();
        let text = offer(&repository, &policy).unwrap();
        assert!(text.contains("- Job `search`: ") && text.contains("), on `lab`, any"));
        assert!(text.contains("| `lab` | `someone` | `aarch64` | A maintainer"));
        policy.providers = vec![Provider::OpenRouter];
        let text = offer(&repository, &policy).unwrap();
        assert!(text.contains("- Providers: openrouter\n"));
        policy.open = false;
        assert!(!offer(&repository, &policy).unwrap().contains("Job"));
    }

    #[test]
    fn digits_are_grouped_in_threes() {
        for (number, text) in [
            (0, "0"),
            (999, "999"),
            (1000, "1,000"),
            (9_000_000, "9,000,000"),
        ] {
            assert_eq!(grouped(number), text);
        }
    }

    #[test]
    fn people_with_equal_work_share_a_rank() {
        let text = "attested: m-1, 5 tokens, tests passed";
        let work = |run| comment(text, &[([run, 1], Evidence::Attested, 5)]);
        let recorded = comment(
            "recorded: m-1, 5 tokens, tests passed",
            &[([4, 1], Evidence::Recorded, 5)],
        );
        let pages = [page(&[
            pull(1, "ann", "MERGED", work(1)),
            pull(2, "bob", "MERGED", work(2)),
            pull(3, "cat", "MERGED", recorded),
            // More signed runs without a merge do not help.
            pull(5, "cat", "CLOSED", work(5)),
            pull(6, "dan", "OPEN", work(6)),
        ])];
        let text = board(&pages).unwrap();
        for row in ["| 1 | [ann]", "| 1 | [bob]", "| 3 | [cat]", "| 4 | [dan]"] {
            assert!(text.contains(row), "{text}");
        }
    }

    #[test]
    fn merged_work_ranks_above_spent_tokens() {
        let text = "attested: m-1, 100 tokens, tests passed";
        let signed = comment(text, &[([40, 1], Evidence::Attested, 100)]);
        let person = json!({"__typename": "User", "login": "github-actions"});
        let (mut forged, mut edited, mut quoted) = (signed.clone(), signed.clone(), signed.clone());
        forged["author"] = person.clone();
        edited["editor"] = person;
        quoted["body"] = json!(format!("> {MARK}{text}"));
        let mut updated = signed.clone();
        updated["editor"] = signed["author"].clone();
        let large = comment(
            "attested: m-1, 9000000 tokens, tests passed",
            &[([50, 1], Evidence::Attested, 9_000_000)],
        );
        let part = comment(
            "recorded for 1 of 2 commits: m-2, 50 tokens, tests passed",
            &[([30, 1], Evidence::Recorded, 50)],
        );
        // This one goes on with the run of another, which was closed, in a second attempt.
        let again = comment(
            "attested: m-1, 107 tokens, tests passed",
            &[
                ([40, 1], Evidence::Attested, 100),
                ([40, 2], Evidence::Attested, 7),
            ],
        );
        let failed = comment(
            "Not accepted: the tests failed",
            &[([70, 1], Evidence::Attested, 9)],
        );
        let mut inner = pull(8, "helper", "MERGED", again.clone());
        inner["baseRefName"] = json!("topic");
        let mut alone = pull(5, "spender", "OPEN", large);
        alone["headRepository"] = Value::Null;
        let pages = [
            page(&[
                pull(9, "helper", "MERGED", again),
                inner,
                alone,
                pull(4, "helper", "CLOSED", updated),
                pull(3, "helper", "CLOSED", part),
            ]),
            page(&[
                pull(2, "forger", "MERGED", forged),
                pull(1, "editor", "MERGED", edited),
                pull(6, "quoter", "MERGED", quoted),
                pull(7, "failed", "OPEN", failed),
            ]),
        ];
        let text = board(&pages).unwrap();
        let rows: Vec<_> = text
            .lines()
            .filter(|line| line.starts_with("| ") && line.contains("](https://"))
            .collect();
        assert_eq!(
            rows,
            [
                "| 1 | [helper](https://github.com/helper) | 1 | 0 | [2 of 3](https://github.com/helper/s/actions/workflows/donagent.yml) | `m-1, m-2` | 157 | 0 |",
                "| 2 | [spender](https://github.com/spender) | 0 | 1 | [1 of 1](https://github.com/spender/runs/actions/workflows/donagent.yml) | `m-1` | 9,000,000 | 1, 2 min on GitHub |",
                "| [#9](https://github.com/e/s/pull/9) `Fix \\| it  now ` | helper | merged | `m-1` | 107 | attested |",
                "| [#5](https://github.com/e/s/pull/5) `Fix \\| it  now ` | spender | open | `m-1` | 9,000,000 | attested |",
                "| [#4](https://github.com/e/s/pull/4) `Fix \\| it  now ` | helper | closed | `m-1` | 100 | attested |",
                "| [#3](https://github.com/e/s/pull/3) `Fix \\| it  now ` | helper | closed | `m-2` | 50 | recorded, 1 of 2 commits |",
            ]
        );
        assert!(board(&[]).unwrap().contains("No recorded work yet"));
    }
}
