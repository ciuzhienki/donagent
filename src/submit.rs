//! Lets the project open the pull request for a run, so that contributors need no fork.
use std::path::PathBuf;

use anyhow::{Result, bail, ensure};
use serde::Serialize;

use crate::{
    gate::{Contributor, Item, Kind, Way},
    pack,
    policy::{Evidence, Policy, hex, object},
    record::{Means, read},
    verify::{Project, Search},
    versions,
};

/// Words with which GitHub skips the checks of a commit.
const SKIPS: [&str; 5] = [
    "[skip ci]",
    "[ci skip]",
    "[no ci]",
    "[skip actions]",
    "[actions skip]",
];

/// Whether an account is the one of the workflows of a repository.
pub fn program(kind: &str, login: &str) -> bool {
    kind == "Bot" && login == "github-actions"
}

/// The branch for a run of a person. Only people who can write to the project can create one, so its name tells whose work it has.
fn branch(person: u64, kind: Kind, number: u64, run: u64) -> String {
    format!("donagent/{person}/{}-{number}-{run}", kind.name())
}

/// The person whose work a branch of the project has.
pub fn person(branch: &str) -> Option<u64> {
    let (person, _) = branch.strip_prefix("donagent/")?.split_once('/')?;
    person.parse().ok()
}

/// Neither an issue nor an agent may turn off the checks of the project, here or in the message of a merge, which can repeat the title and the text of the pull request.
fn harmless(text: &str) -> String {
    let mut text = text.to_owned();
    for skip in SKIPS {
        while let Some(start) = text.to_ascii_lowercase().find(skip) {
            let inner = skip.trim_matches(['[', ']']);
            text.replace_range(start..start + skip.len(), &format!("({inner})"));
        }
    }
    text
}

#[derive(clap::Args)]
pub struct Options {
    #[arg(long)]
    policy: PathBuf,
    /// A commit of the workflow to accept besides those of the policy
    #[arg(long)]
    workflow: String,
    /// The versions of Donagent that nobody should use any more, as scripts/contribute/withdrawn prints them
    #[arg(long)]
    withdrawn: PathBuf,
    /// The directory with change.txt, the subject of the change, and with its proofs under the name `change`
    #[arg(long)]
    proofs: PathBuf,
    /// The number of the project on GitHub
    #[arg(long)]
    repository_id: u64,
    /// The default branch of the project
    #[arg(long)]
    default_branch: String,
    /// A list with the issue or the pull request that has the comment, as queries/work.graphql asks for it
    #[arg(long)]
    work: PathBuf,
    #[command(flatten)]
    contributor: Contributor,
    /// What the agent wrote at the end, as the contributor sent it
    #[arg(long)]
    answer: PathBuf,
    /// The directory for submission.json and body.md
    #[arg(long)]
    output: PathBuf,
}

/// What the job with write access needs to know. All of it is checked.
#[derive(Serialize)]
struct Submission {
    kind: Kind,
    number: u64,
    base: String,
    tree: String,
    patch: String,
    branch: String,
    title: String,
    message: String,
    /// The most open pull requests of the person, counted again once this one is open.
    pulls: usize,
    /// Whether the person may have only one for the issue. A job can have many answers.
    single: bool,
}

pub fn run(options: &Options) -> Result<()> {
    let mut policy = Policy::read(&options.policy)?;
    ensure!(
        options.contributor.way == Way::Submit && !options.contributor.rehearse,
        "this command needs `--way submit`"
    );
    ensure!(
        policy.submit,
        "this repository opens no pull requests for others, so open yours from a fork"
    );
    ensure!(policy.open, "this repository takes no work from agents now");
    versions::accept(&mut policy, &options.workflow)?;
    versions::withdraw(&mut policy, &options.withdrawn)?;
    let project = Project {
        id: options.repository_id,
        branch: options.default_branch.clone(),
    };
    let person = options.contributor.actor_id;
    let search = Search {
        proofs: &options.proofs,
        policy: &policy,
        project: &project,
        person: Some(person),
    };
    let text = std::fs::read_to_string(options.proofs.join("change.txt"))?;
    let (proof, verdict) = match search.best("change", &text) {
        Ok(proof) => proof,
        Err(reasons) if reasons.is_empty() => {
            bail!("GitHub has no signature or record for the change of this run")
        }
        Err(reasons) => bail!("{}", reasons.join("; ")),
    };
    let (evidence, record, link) = (proof.evidence, proof.record, proof.link);
    if record.run.actor_id != person {
        bail!("only the person who started the run can submit it");
    }
    ensure!(
        record.repository.id == project.id,
        "the run was for another project"
    );
    // Old tests are no reason to lose the work, since maintainers can repeat them on the pull request, and until then it does not pass.
    let against = [verdict.origin, verdict.policy].concat();
    ensure!(against.is_empty(), "{}", against.join("; "));
    ensure!(
        evidence >= policy.evidence.max(Evidence::Recorded),
        "this repository asks for {} evidence",
        policy.evidence.name()
    );
    // These go into a command and into names of files.
    let change = &record.change;
    ensure!(
        object(&record.base) && object(&change.tree) && hex(&change.patch, 64),
        "the record names no commit or no change"
    );

    let what = match &record.means {
        Means::Agent {
            agent,
            version,
            usage,
            ..
        } => {
            let models = usage.models.iter().map(|model| model.requested.as_str());
            let models: Vec<_> = models.collect();
            format!("{agent:?} {version} with {}", models.join(" and "))
        }
        Means::Job { job, .. } => {
            // Many people can answer one job, which has a label of its own.
            policy.claim = None;
            policy.require_label = true;
            if let Some(job) = policy.jobs.get(job) {
                policy.label.clone_from(&job.label);
            }
            format!("the job {job}")
        }
    };
    let items: Vec<Item> = read::<Vec<Option<Item>>>(&options.work)?
        .into_iter()
        .flatten()
        .collect();
    let task = &record.task;
    let work = options
        .contributor
        .submit(&items, &policy, task, &record.base)?;

    let (kind, number) = (work.kind, work.number);
    let work_name = format!("{} {number}", kind.words());
    let changed = kind == Kind::Issue && work.sha256() != task.sha256;
    // Without a fresh maintainer label nobody has confirmed the new task.
    ensure!(
        !changed || policy.require_label,
        "the issue changed since the run started, so read it and start a new run"
    );
    let answer = std::fs::read(&options.answer)?;
    let answer = harmless(&pack::answer(&String::from_utf8_lossy(&answer), &[]));
    let (name, answer) = pack::named(&answer);
    let (title, branch) = match work.head {
        Some((_, branch)) => (format!("Answer the feedback on {work_name}"), branch),
        None => (
            harmless(&work.title),
            branch(person, kind, number, record.run.run_id),
        ),
    };
    let title = name.unwrap_or(title);
    let changed = if changed {
        "\n\nThe issue has changed since the run started, so check whether this still fits."
    } else {
        ""
    };
    let signed = if evidence == Evidence::Attested {
        " GitHub signed the record."
    } else {
        ""
    };
    let (tests, actor) = (&record.tests.command, &record.run.actor);
    let head = format!(
        "## Summary\n\n{answer}{changed}\n\n## Tests\n\n`{tests}` passed in [the run]({link})"
    );
    let body = match &record.means {
        Means::Agent { .. } => format!(
            "{head}.{signed}\n\n## Use of AI\n\n{what} wrote this change and its summary. @{actor} lent the quota, and asked for this pull request.\n\nCloses #{number}\n"
        ),
        // A maintainer decides when there are enough answers.
        Means::Job { .. } => format!(
            "{head} of {what}.{signed} @{actor} lent the machine, and asked for this pull request.\n\nThis is an answer for #{number}.\n"
        ),
    };
    let submission = Submission {
        kind,
        number,
        base: record.base,
        tree: record.change.tree,
        patch: record.change.patch,
        branch,
        title,
        pulls: policy.limits.pulls,
        single: matches!(record.means, Means::Agent { .. }),
        message: format!("{what} worked on {work_name} in {link}"),
    };
    std::fs::write(options.output.join("body.md"), body)?;
    let submission = serde_json::to_string(&submission)?;
    std::fs::write(options.output.join("submission.json"), submission)?;
    Ok(())
}

#[cfg(test)]
mod tests;
