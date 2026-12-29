//! Grades the evidence behind a pull request, commit by commit, from what GitHub signed or kept.
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fmt::Write as _,
    path::{Path, PathBuf},
};

use anyhow::Result;
use serde_json::json;

use crate::{
    change::{Merge, sha256, subject},
    job,
    policy::{Evidence, Policy},
    record::{MARK, Means, RUNS, Record, Source, Summary, read},
    text, versions,
};

mod changes;
mod comment;
mod facts;
mod letters;
mod proof;
mod rules;

use comment::{END, fold, judged, vouched};
pub use facts::Project;
use facts::{Answer, Commit, Node, Parent, Pull, Repeated, Target};
pub use proof::Search;
pub(crate) use rules::same;

#[derive(clap::Args)]
pub struct Subjects {
    /// The answer of GitHub to queries/pull.graphql
    #[arg(long)]
    pull: PathBuf,
    /// The directory for the subject of each commit
    #[arg(long)]
    output: PathBuf,
}

#[derive(clap::Args)]
pub struct Options {
    #[arg(long)]
    policy: PathBuf,
    /// The answer of GitHub to queries/pull.graphql
    #[arg(long)]
    pull: PathBuf,
    /// The directory with what scripts/proof saves for each commit, with `COMMIT.paths`, the files that a commit changes, with `files.json`, the files of the whole pull request, with `folded.json`, the names of those that GitHub takes for generated ones, and with `tests.json`, the last status about repeated tests, and `merge.json`, the merge with the branch below as it is now, if any
    #[arg(long)]
    proofs: PathBuf,
    /// A commit of the workflow to accept besides those of the policy: the one that the owner lets grade the work
    #[arg(long)]
    workflow: Option<String>,
    /// The versions of Donagent that nobody should use any more, as scripts/contribute/withdrawn prints them
    #[arg(long)]
    withdrawn: PathBuf,
    /// The directory for status.json and comment.md
    #[arg(long)]
    output: PathBuf,
}

#[derive(clap::Args)]
pub struct Subject {
    /// The record of a run
    record: PathBuf,
}

/// Prints the text that GitHub signed for the change of a record.
pub fn subject_of(options: &Subject) -> Result<()> {
    let record: Record = read(&options.record)?;
    let (project, tree) = (record.repository.id, &record.change.tree);
    print!("{}", subject(project, &record.base, tree));
    Ok(())
}

/// A commit with one parent has a subject. A merge has none, as it mixes the work of others.
fn change(target: &Target, commit: &Commit) -> Option<String> {
    match commit.parents.nodes.as_slice() {
        [parent] => Some(subject(target.database_id, &parent.oid, &commit.tree.oid)),
        _ => None,
    }
}

/// Whether a commit only joins two others. It has the files of one that is in the pull request, and so needs its own proof, and that one builds on the other. Without this, a merge could undo what the project or an earlier run did.
fn joins(pull: &Pull, commit: &Commit) -> bool {
    let commits = pull.commits.nodes.iter().map(|node| &node.commit);
    let commits: HashMap<_, _> = commits.map(|commit| (&commit.oid, commit)).collect();
    let keeps = |kept: &Parent, other: &Parent| {
        let (mut found, mut next) = (HashSet::new(), vec![&kept.oid]);
        while let Some(oid) = next.pop() {
            if found.insert(oid)
                && let Some(commit) = commits.get(oid)
            {
                next.extend(commit.parents.nodes.iter().map(|parent| &parent.oid));
            }
        }
        kept.tree.oid == commit.tree.oid
            && commits.contains_key(&kept.oid)
            && found.contains(&other.oid)
    };
    match commit.parents.nodes.as_slice() {
        [first, second] => keeps(first, second) || keeps(second, first),
        _ => false,
    }
}

pub fn subjects(options: &Subjects) -> Result<()> {
    let target = read::<Answer>(&options.pull)?.data.repository;
    for Node { commit } in &target.pull_request.commits.nodes {
        if let Some(text) = change(&target, commit) {
            println!("{} {}", commit.oid, sha256(&text));
            std::fs::write(options.output.join(format!("{}.txt", commit.oid)), text)?;
        }
    }
    Ok(())
}

/// The words of others as code, so that nothing in them is markup, and nothing is hidden.
pub fn quote(text: &str) -> String {
    let clean = |c: char| match c {
        '`' => ' ',
        c if c.is_control() => ' ',
        c if text::hidden(c) => char::REPLACEMENT_CHARACTER,
        c => c,
    };
    let text: String = text.chars().map(clean).take(100).collect();
    format!("`{text}`")
}

/// The same for a cell of a table, where a bar would end the cell.
pub fn cell(text: &str) -> String {
    quote(text).replace('|', "\\|")
}

/// What Preflight told last about the last commit.
struct Retest {
    status: Repeated,
    merge: Option<Merge>,
    /// The commit of the workflow that may test here, which is that of Intake.
    workflow: Option<String>,
}

impl Retest {
    fn read(proofs: &Path, workflow: Option<String>) -> Option<Self> {
        Some(Self {
            status: read(&proofs.join("tests.json")).ok()?,
            merge: read(&proofs.join("merge.json")).ok(),
            workflow,
        })
    }

    /// A failure stands until the tests pass again, whatever has changed since.
    fn failed(&self) -> bool {
        matches!(self.status.state.as_str(), "failure" | "error")
    }

    /// Whether the tests passed on the merge with the branch below as it is now, in the environment with this hash. An older version of the workflow may have had a flaw.
    fn passed(&self, environment: &str) -> bool {
        let parts = self.merge.as_ref().zip(self.workflow.as_ref());
        let snapshot = parts.map(|(merge, workflow)| merge.snapshot(environment, workflow));
        let told = self.status.word("snapshot:");
        self.status.state == "success" && told.is_some() && told == snapshot.as_deref()
    }
}

pub fn run(options: &Options) -> Result<()> {
    let mut policy = Policy::read(&options.policy)?;
    if let Some(workflow) = &options.workflow {
        versions::accept(&mut policy, workflow)?;
    }
    versions::withdraw(&mut policy, &options.withdrawn)?;
    let target = read::<Answer>(&options.pull)?.data.repository;
    let pull = &target.pull_request;
    let (project, person) = (target.project(), pull.person());
    let search = Search {
        proofs: &options.proofs,
        policy: &policy,
        project: &project,
        person,
    };
    let mut table = String::from(
        "| Commit | Evidence | Agent or machine | Model or job | Input | Cached | Output | Tests |\n| --- | --- | --- | --- | --- | --- | --- | --- |\n",
    );
    let (mut runs, mut places) = (BTreeMap::new(), HashMap::new());
    let (mut known, mut total) = (0, 0);
    let mut evidence = Evidence::Attested;
    let (mut origin, mut against) = (Vec::new(), Vec::new());
    let retest = Retest::read(&options.proofs, options.workflow.clone());
    // The record can be good all the same, but the merge is not.
    if retest.as_ref().is_some_and(Retest::failed) {
        against.push("the tests failed when Preflight ran them again".into());
    }
    let commits = pull.commits.nodes.iter().map(|node| &node.commit);
    for commit in commits.filter(|commit| !joins(pull, commit)) {
        total += 1;
        let short: String = commit.oid.chars().take(10).collect();
        // A merge has no subject, and so nothing to prove.
        let found = change(&target, commit)
            .ok_or_else(Vec::new)
            .and_then(|text| search.best(&commit.oid, &text));
        let (proof, verdict) = match found {
            Ok(found) => found,
            Err(failed) => {
                writeln!(table, "| `{short}` | none | | | | | | |")?;
                origin.extend(failed);
                continue;
            }
        };
        known += 1;
        evidence = evidence.min(proof.evidence);
        let record = proof.record;
        let tests = if record.tests.passed {
            "passed"
        } else {
            "failed"
        };
        let start = format!("| `{short}` | [{}]({})", proof.evidence.name(), proof.link);
        match &record.means {
            Means::Agent {
                agent,
                version,
                usage,
                effort,
            } => {
                let effort = effort.name();
                let source = if usage.sent_effort.is_some() {
                    "requested"
                } else {
                    "planned only"
                };
                for model in &usage.models {
                    let (served, used) = (cell(&model.served), &model.usage);
                    writeln!(
                        table,
                        "{start} | {agent:?} {version} ({effort} {source}) | {served} | {} | {} | {} | {tests} |",
                        used.input, used.cached, used.output,
                    )?;
                }
            }
            Means::Job {
                job,
                machine,
                spent,
                ..
            } => {
                let machine = match spent.source(*machine) {
                    Ok(job::Source::Tdx(tee)) => format!("{} TDX", tee.platform.name()),
                    Ok(job::Source::Github(Some(time))) => format!("{}, {time} s", machine.name()),
                    Ok(job::Source::Github(None) | job::Source::Other) => machine.name().to_owned(),
                    Ok(job::Source::Known(signer)) => {
                        format!("signed by the key of {}", cell(&signer.name))
                    }
                    Err(_) => "unknown".to_owned(),
                };
                let job = cell(job);
                writeln!(table, "{start} | {machine} | job {job} | | | | {tests} |")?;
            }
        }
        origin.extend(verdict.origin);
        against.extend(verdict.policy);
        if let Some(digest) = verdict.stale {
            let retest = retest.as_ref();
            if !retest.is_some_and(|retest| retest.failed() || retest.passed(&digest)) {
                against.push("the environment has changed or is unknown, so a maintainer has to repeat the tests with Preflight".into());
            }
        }
        let run = (record.run.run_id, record.run.attempt);
        let place = proof.link.strip_prefix("https://github.com/");
        if let Some((place, _)) = place.and_then(|place| place.split_once("/actions/")) {
            places.insert(run, place.to_owned());
        }
        runs.insert(run, (proof.evidence, record));
    }

    let mut names = Vec::new();
    for (_, record) in runs.values() {
        match &record.means {
            Means::Agent { usage, .. } => {
                names.extend(usage.models.iter().map(|model| model.served.clone()));
            }
            Means::Job { job, .. } => names.push(format!("job {job}")),
        }
    }
    names.sort_unstable();
    names.dedup();
    // Nothing is known about a pull request without any record.
    let evidence = if known == 0 && total > 0 {
        Evidence::Reported
    } else {
        evidence
    };
    let sources: Vec<_> = runs
        .iter()
        .map(|(&(run, attempt), (evidence, record))| {
            let (tokens, job, seconds) = match &record.means {
                Means::Agent { usage, .. } => (usage.tokens, None, None),
                Means::Job {
                    job,
                    machine,
                    spent,
                    ..
                } => {
                    let seconds = match spent.source(*machine) {
                        Ok(job::Source::Github(time)) => time,
                        _ => None,
                    };
                    (0, Some(job.clone()), seconds)
                }
            };
            Source {
                run,
                attempt,
                evidence: *evidence,
                tokens,
                place: places.remove(&(run, attempt)),
                job,
                seconds,
                by: pull.submitted().map(|_| record.run.actor.clone()),
            }
        })
        .collect();
    let tokens = sources.iter().map(|source| source.tokens);
    let summary = Summary {
        evidence,
        share: (known < total).then_some((known, total)),
        models: names,
        tokens: tokens.fold(0, u64::saturating_add),
        passed: runs.values().all(|(_, record)| record.tests.passed),
    };
    let claimed = known > 0 || !origin.is_empty();
    // Runs name their branches, and maintainers and Intake give the label.
    let agents = claimed
        || pull.head_ref_name.starts_with("donagent/")
        || pull
            .labels
            .nodes
            .iter()
            .any(|label| label.name == policy.label);
    if agents && pull.commits.total_count != pull.commits.nodes.len() {
        origin.push("the pull request has too many commits to check".into());
    }
    if known < total && claimed && policy.evidence > Evidence::Reported {
        against.push("not every commit has a record".into());
    } else if agents && evidence < policy.evidence {
        against.push(format!(
            "this repository asks for {} evidence",
            policy.evidence.name()
        ));
    }
    if known == 0 && !policy.ordinary {
        against.push("this repository only takes work with a record of Donagent".into());
    }
    origin.dedup();
    against.dedup();
    let describe = |show: fn(&str) -> String| match origin.first().or(against.first()) {
        Some(reason) => format!("Not accepted: {}", show(reason)),
        None if claimed => summary.to_string(),
        None => "No agent record, so review it like any other pull request".into(),
    };
    let description: String = describe(str::to_owned).chars().take(140).collect();
    let good = origin.is_empty() && against.is_empty();
    let state = if good { "success" } else { "failure" };
    let status =
        json!({"state": state, "context": "donagent/evidence", "description": description});
    // An ordinary pull request that passes tells nobody anything, so it can go without a status.
    let news = agents || !good;
    // Opening the pull request and proving its contents are separate facts.
    let submitted = pull.submitted().is_some();
    let attested = good
        && known > 0
        && known == total
        && evidence == Evidence::Attested
        && summary.passed
        && known == pull.commits.total_count;
    let eligible = good
        && match policy.duty.merge {
            crate::policy::Merge::Never => false,
            crate::policy::Merge::Donagent => submitted && attested,
            crate::policy::Merge::Always => attested || (!submitted && !agents),
        };
    let status = json!({
        "sha": pull.head_ref_oid, "claimed": claimed, "news": news, "status": status,
        "submitted": submitted, "attested": attested, "eligible": eligible
    });
    // What a run did stays true under any later policy, so the board can still read it.
    let first = if known > 0 && origin.is_empty() {
        summary.to_string()
    } else {
        describe(quote)
    };
    let proven = if known > 0 {
        vouched(evidence)
    } else {
        "nothing proves it"
    };
    let mut text = format!(
        "{MARK}{first}\n{RUNS}{} -->\n\n{}{}",
        json!(sources),
        judged("Origin", proven, "not to be trusted", &origin),
        judged(
            "Policy",
            "the change fits the rules of today",
            "the change does not fit the rules of today",
            &against
        ),
    );
    let route = if submitted {
        "Donagent Submit"
    } else {
        "Direct pull request"
    };
    writeln!(text, "\n\n**Opened via** {route}.")?;
    if known > 0 {
        for ((run, attempt), (_, record)) in &runs {
            if let Means::Agent { usage, .. } = &record.means {
                writeln!(
                    table,
                    "\nRun {run}, attempt {attempt} via `{}` used {} of {} tokens and {} of {} requests. Refused {}, failed {}, without usage totals {}.",
                    usage.provider.name(),
                    usage.tokens,
                    usage.limits.tokens,
                    usage.requests,
                    usage.limits.requests,
                    usage.refused,
                    usage.failed,
                    usage.unmetered
                )?;
            }
        }
        text += &fold("Record of each commit", &table);
    }
    text += &changes::sections(&policy, &options.proofs, retest.as_ref())?;
    text += END;
    std::fs::write(options.output.join("status.json"), status.to_string())?;
    std::fs::write(options.output.join("comment.md"), text)?;
    Ok(())
}

#[cfg(test)]
pub mod tests;
