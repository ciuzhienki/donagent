//! What speaks against a change that has a proof: its origin, which never changes, and the policy, which may be another one than at the time of the run.
use crate::{
    job::{self, Machine, Signer},
    ledger::{ModelUse, Report},
    paths::{denied, open},
    policy::Policy,
    record::{Means, Record},
};

/// Whether the model that answered is the one that was asked for. Providers may add a date or a version, as in `-2026-04-23`, `-001`, or `-preview`, while `-mini` or `-5` is another model.
pub fn same(requested: &str, served: &str) -> bool {
    // OpenRouter adds how it serves a model, as in `:free`, but does not always repeat it.
    let name = |model: &'_ str| model.split(':').next().unwrap_or_default().to_owned();
    let (requested, served) = (name(requested), name(served));
    let number = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    let mut parts = served.strip_prefix(&requested).unwrap_or(" ").split('-');
    parts.next() == Some("")
        && parts
            .next()
            .is_none_or(|part| part == "preview" || (part.len() > 2 && number(part)))
        && parts.all(|part| part == "preview" || number(part))
}

/// The reasons against a change.
#[derive(Default)]
pub struct Verdict {
    /// Why its origin is not to be trusted.
    pub origin: Vec<String>,
    /// Why it does not fit the policy of today.
    pub policy: Vec<String>,
    /// Whether the tests passed in another environment than that of today, and the hash of the latter. Tests can run again without a model.
    pub stale: Option<String>,
}

impl Verdict {
    pub fn count(&self) -> usize {
        self.origin.len() + self.policy.len() + usize::from(self.stale.is_some())
    }
}

/// Judges a change in the pull request of a person. The paths are those that it changes, as GitHub or Git says.
pub fn judge(
    policy: &Policy,
    person: Option<u64>,
    record: &Record,
    paths: Option<&[String]>,
) -> Verdict {
    let mut against: Vec<_> = size(policy, record).into_iter().collect();
    against.extend(closed(policy, record, paths));
    match &record.means {
        Means::Agent { usage, .. } => against.extend(models(policy, record.task.simple, usage)),
        Means::Job {
            job,
            machine,
            signer,
            ..
        } => against.extend(source(
            policy,
            record.run.actor_id,
            job,
            *machine,
            signer.as_ref(),
        )),
    }
    Verdict {
        origin: origin(person, record),
        policy: against,
        stale: stale(policy, record),
    }
}

/// The name of the job that a record is for, if it is for one.
fn job(record: &Record) -> Option<&str> {
    match &record.means {
        Means::Agent { .. } => None,
        Means::Job { job, .. } => Some(job),
    }
}

fn origin(person: Option<u64>, record: &Record) -> Vec<String> {
    let mut reasons = Vec::new();
    if person != Some(record.run.actor_id) {
        reasons.push(format!(
            "the work is from {}, who did not open this pull request",
            record.run.actor
        ));
    }
    if !record.tests.passed {
        reasons.push("the tests failed".into());
    }
    if record.guest {
        reasons.push("the run followed rules of the contributor, not those of this project".into());
    }
    match &record.means {
        Means::Agent { usage, .. } => {
            if usage.simulated {
                reasons.push("the run was a rehearsal without a real model".into());
            }
            if usage.models.is_empty() {
                reasons.push("no answer of the provider named its model and its use".into());
            }
        }
        Means::Job { rehearsal, .. } => {
            if *rehearsal {
                reasons.push("the run was a rehearsal".into());
            }
        }
    }
    reasons
}

/// The reason against the size of a change, if any.
fn size(policy: &Policy, record: &Record) -> Option<String> {
    let (change, limits) = (&record.change, policy.limits);
    (change.files > limits.files || change.lines > limits.lines).then(|| {
        format!(
            "the change has {} files and {} lines, more than the limit of {} files and {} lines",
            change.files, change.lines, limits.files, limits.lines
        )
    })
}

/// The reason against the paths of a change, if any.
fn closed(policy: &Policy, record: &Record, paths: Option<&[String]>) -> Option<String> {
    // The run counted a new name as two files.
    let Some(paths) = paths.filter(|paths| paths.len() >= record.change.files) else {
        return Some("nobody could tell which files the change has".into());
    };
    let job = job(record);
    let free = |path: &str| match job {
        Some(_) => !denied(&policy.deny, path),
        None => open(policy, path),
    };
    if let Some(path) = paths.iter().find(|path| !free(path)) {
        return Some(format!("agents may not change {path}"));
    }
    let job = policy.jobs.get(job?)?;
    let other = paths.iter().find(|path| !job::holds(&job.paths, path))?;
    Some(format!("{other} is not among the paths of the job"))
}

/// The hash of the environment of today, if the tests ran in another one.
fn stale(policy: &Policy, record: &Record) -> Option<String> {
    // Without the job, there is a stronger reason against the change.
    let environment = policy.environment(job(record))?;
    let digest = environment.digest().ok()?;
    // An older record does not say how the setup and the variables were, so the tests have to run again.
    let same = record.tests.environment.as_ref() == Some(&digest);
    (!same).then_some(digest)
}

/// The reason against the machine that answered a job, if any. The policy may have dropped the machine since.
fn source(
    policy: &Policy,
    actor: u64,
    name: &str,
    machine: Machine,
    signer: Option<&Signer>,
) -> Option<String> {
    let Some(job) = policy.jobs.get(name) else {
        return Some(format!("this repository has no job {name}"));
    };
    if let Some(Signer { name: signer, key }) = signer {
        let known = policy.machines.get(signer);
        let good = known.is_some_and(|known| known.key == *key && known.id == actor);
        return (!good || !job.machines.contains(signer))
            .then(|| format!("the job {name} takes no answers from the machine {signer}"));
    }
    (machine == Machine::Elsewhere && !job.elsewhere)
        .then(|| format!("the job {name} takes no answers from unknown machines"))
}

/// Reasons against the models of an agent.
fn models(policy: &Policy, simple: bool, usage: &Report) -> Vec<String> {
    let mut reasons = Vec::new();
    if !policy.allows_provider(usage.provider) {
        let provider = usage.provider.name();
        reasons.push(format!("the provider {provider} is not accepted here"));
    }
    for ModelUse {
        requested, served, ..
    } in &usage.models
    {
        if !policy.allows_model(requested, simple) {
            reasons.push(format!("{requested} is not accepted here"));
        } else if !policy.allows_model(served, simple) && !same(requested, served) {
            reasons.push(format!("{served} answered instead of {requested}"));
        }
    }
    reasons
}
