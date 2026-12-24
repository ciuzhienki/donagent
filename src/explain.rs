//! Says in plain words what a policy accepts, and names mistakes that the file alone does not show, such as a label that the project does not have.
use std::{collections::BTreeMap, path::PathBuf};

use anyhow::{Context as _, Result};

use crate::{
    paths::{open, powerful, reaches},
    policy::{Evidence, Policy},
    verify::quote,
};

/// How many names one line shows.
const SHOWN: usize = 5;

#[derive(clap::Args)]
pub struct Options {
    policy: PathBuf,
    /// All files of the project, each with a zero byte at its end, as `git ls-files -z` prints them
    #[arg(long)]
    files: Option<PathBuf>,
    /// The labels of the project, each on a line
    #[arg(long)]
    labels: Option<PathBuf>,
}

pub fn run(options: &Options) -> Result<()> {
    let policy = Policy::read(&options.policy)?;
    let names = |path: &Option<PathBuf>, end: char| {
        let Some(path) = path else {
            return Ok(None);
        };
        let text =
            std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
        let text = String::from_utf8_lossy(&text);
        let names = text.split(end).filter(|name| !name.is_empty());
        anyhow::Ok(Some(names.map(str::to_owned).collect::<Vec<_>>()))
    };
    let files = names(&options.files, '\0')?;
    let labels = names(&options.labels, '\n')?;
    print!("{}", accepted(&policy, files.as_deref()));
    let mut wrong = Vec::new();
    if let Some(files) = &files {
        wrong.extend(patterns(&policy, files));
        wrong.extend(workflows(&policy, files));
        wrong.extend(submodules(&policy, files));
    }
    if let Some(labels) = &labels {
        wrong.extend(missing(&policy, labels));
    }
    if !wrong.is_empty() {
        println!("\n## Look at this again\n\n- {}", wrong.join("\n- "));
    }
    Ok(())
}

/// Joins parts as in "a, b, and c".
fn join(mut parts: Vec<String>) -> String {
    let last = parts.pop().unwrap_or_default();
    match parts.len() {
        0 => last,
        1 => format!("{} and {last}", parts.concat()),
        _ => format!("{}, and {last}", parts.join(", ")),
    }
}

/// Lists names as code, as many as fit on a line.
fn list<T: AsRef<str>>(names: &[T]) -> String {
    let names = names.iter().map(AsRef::as_ref);
    let more = names.len().saturating_sub(SHOWN);
    let mut shown: Vec<_> = names.take(SHOWN).map(quote).collect();
    if more > 0 {
        shown.push(format!("{more} more"));
    }
    join(shown)
}

fn accepted(policy: &Policy, files: Option<&[String]>) -> String {
    let mut work = if policy.require_label {
        format!("issues with the label {}", quote(&policy.label))
    } else {
        "open issues without a required label, except the board and compute jobs".into()
    };
    if let Some(hours) = policy.claim {
        work += &format!(". Whoever claims one has it for {hours} hours");
    }
    if !policy.jobs.is_empty() {
        let labels: Vec<_> = policy.jobs.values().map(|job| &job.label).collect();
        work += &format!(". Machines can answer those with {}", list(&labels));
    }
    if !policy.open {
        work = "none, since `open` is `false`".into();
    }
    let mut models = list(&policy.models);
    if models.is_empty() {
        models = "any".into();
    }
    if let Some(simple) = &policy.simple {
        let (label, weaker) = (quote(&simple.label), list(&simple.models));
        models += &format!(". With the label {label}, also {weaker}");
    }
    let limits = policy.limits;
    let evidence = match policy.evidence {
        Evidence::Attested => "a signature of GitHub",
        Evidence::Recorded => {
            "a run in this project, whose record anyone who can write here could forge"
        }
        Evidence::Reported => "none, so the word of the author is enough",
    };
    let others = if policy.ordinary {
        "A pull request that shows no sign of an agent passes without any"
    } else {
        "No pull request passes without a record, not even yours"
    };
    format!(
        "## What this policy accepts\n\n- **Work:** {work}.\n- **Models:** {models}.\n- **Allowed effort:** {}.\n- **Files:** {}.\n- **Size:** up to {} files and {} lines, in {} minutes. Each person can have {} open pull requests from agents.\n- **Evidence:** {evidence}. {others}.\n",
        policy.effort_names(),
        opened(policy, files),
        limits.files,
        limits.lines,
        limits.minutes,
        limits.pulls,
    )
}

/// What agents may change: the patterns, or if the files are known, what these patterns mean for them.
fn opened(policy: &Policy, files: Option<&[String]>) -> String {
    let Some(files) = files else {
        let mut text = format!("those that fit {}", list(&policy.allow));
        if !policy.deny.is_empty() {
            text += &format!(", but not {}", list(&policy.deny));
        }
        return text;
    };
    let mut places = BTreeMap::<&str, (usize, usize)>::new();
    let mut strong = Vec::new();
    for file in files {
        // A directory keeps its slash.
        let place = file.split_inclusive('/').next().unwrap_or_default();
        let (known, all) = places.entry(place).or_default();
        *all += 1;
        if open(policy, file) {
            *known += 1;
            if powerful(file) {
                strong.push(file.as_str());
            }
        }
    }
    let count: usize = places.values().map(|(known, _)| known).sum();
    let some = |whole: bool| -> Vec<_> {
        let places = places.iter().filter(|(_, (known, _))| *known > 0);
        let places = places.filter(|(_, (known, all))| (known == all) == whole);
        places.map(|(place, _)| *place).collect()
    };
    let mut text = format!("{count} of {}", files.len());
    for (start, names) in [
        ("Open as a whole", some(true)),
        ("Open in part", some(false)),
        // The policy has the names of these.
        ("They decide what others run, or what agents do", strong),
    ] {
        if !names.is_empty() {
            text += &format!(". {start}: {}", list(&names));
        }
    }
    text
}

/// Names patterns that do not do what someone may think.
fn patterns(policy: &Policy, files: &[String]) -> Vec<String> {
    let useless = |pattern: &&String| {
        let allow = vec![(*pattern).clone()];
        let policy = Policy {
            allow,
            ..policy.clone()
        };
        !files.iter().any(|file| open(&policy, file))
    };
    let unknown = |pattern: &&String| !files.iter().any(|file| reaches(pattern, file));
    let mut wrong = Vec::new();
    let allow: Vec<_> = policy.allow.iter().filter(useless).collect();
    if !allow.is_empty() {
        wrong.push(format!(
            "`allow` opens no file with {}. Look for a mistake in a name. Hidden files and those that others build with need their own name there.",
            list(&allow)
        ));
    }
    // What is closed anyway may well be there only to say so.
    let deny = policy
        .deny
        .iter()
        .filter(|pattern| !powerful(pattern.trim_matches('/')));
    let tests = policy.tests.iter();
    for (setting, unknown) in [
        ("deny", deny.filter(unknown).collect::<Vec<_>>()),
        ("tests", tests.filter(unknown).collect()),
    ] {
        if !unknown.is_empty() {
            wrong.push(format!(
                "`{setting}` has no file for {}. Look for a mistake in a name, unless such files may come later.",
                list(&unknown)
            ));
        }
    }
    wrong
}

/// Names settings that do nothing without a workflow that the project does not have.
fn workflows(policy: &Policy, files: &[String]) -> Vec<String> {
    let there = |name: &str| {
        let path = format!(".github/workflows/{name}.yml");
        files.contains(&path)
    };
    let mut wrong = Vec::new();
    if !there("intake") {
        if policy.claim.is_some() {
            wrong.push("`claim` needs `intake.yml`. Without it, nobody can claim an issue, so no run can start on one.".into());
        }
        let others = [("board", policy.board.is_some()), ("text", policy.text)];
        let others = others.into_iter().filter(|(_, set)| *set);
        let others: Vec<_> = others.map(|(name, _)| name).collect();
        if !others.is_empty() {
            let others = list(&others);
            wrong.push(format!(
                "Only `intake.yml` uses {others}, and the project does not have it."
            ));
        }
        if !there("evidence") {
            wrong.push("Nothing compares pull requests with this policy, since the project has neither `evidence.yml` nor `intake.yml`.".into());
        }
    }
    if policy.submit && !there("submit") {
        wrong.push("`submit` needs `submit.yml`. Without it, nobody answers a contributor who asks for a pull request.".into());
    }
    wrong
}

/// Tells that a run has none of the files of the submodules.
fn submodules(policy: &Policy, files: &[String]) -> Option<String> {
    let some = files.iter().any(|file| file == ".gitmodules");
    (some && !policy.environment.submodules).then(|| "The places of the submodules are empty in a run. If the tests need their files, set `submodules = true` under `[environment]`.".into())
}

/// Names labels that the project does not have, so that nobody can offer such work.
fn missing(policy: &Policy, labels: &[String]) -> Option<String> {
    let mut wanted = vec![&policy.label];
    wanted.extend(policy.simple.iter().map(|simple| &simple.label));
    wanted.extend(policy.jobs.values().map(|job| &job.label));
    wanted.retain(|label| !labels.contains(label));
    (!wanted.is_empty()).then(|| {
        format!(
            "The project has no label {}, in exactly this spelling. Create it under Issues → Labels to mark the relevant issues or pull requests.",
            list(&wanted)
        )
    })
}

#[cfg(test)]
mod tests;
