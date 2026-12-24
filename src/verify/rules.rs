//! What speaks against a change that has a proof: its origin, which never changes, and the policy, which may be another one than at the time of the run.
use crate::{
    gate::Kind,
    job::{self, Source},
    ledger::{ModelUse, Report},
    paths::refusal,
    policy::{Policy, hex},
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
    let mut origin = origin(person, record);
    let mut against: Vec<_> = size(policy, record).into_iter().collect();
    against.extend(closed(policy, record, paths));
    let mut stale = stale(policy, record);
    match &record.means {
        Means::Agent { effort, usage, .. } => {
            if let Err(reason) = policy.check_effort(*effort) {
                against.push(reason.to_string());
            }
            against.extend(models(policy, record.task.simple, usage));
        }
        Means::Job {
            job,
            machine,
            spent,
            cloud,
            ..
        } => {
            let source = spent.source(*machine);
            let offered = match &source {
                Ok(place) => match place.allowed(policy, record.run.actor_id, job) {
                    Ok(job) => Some(job),
                    Err(error) => {
                        against.push(error.to_string());
                        None
                    }
                },
                Err(error) => {
                    origin.push(error.to_string());
                    None
                }
            };
            if let Ok(Source::Tdx(proof)) = source {
                if !proof.valid(record.run.run_id, record.run.attempt) {
                    origin.push("the TDX proof is incomplete or belongs to another run".into());
                }
                if record.change.files != 1
                    || paths.is_some_and(|paths| !matches!(paths, [name] if *name == proof.output))
                {
                    origin.push("the change must contain only the verified TDX answer file".into());
                }
                if let (Some(facts), Some(job)) = (cloud, offered)
                    && !proof.fits(job, &facts.requested_sha256)
                {
                    against.push(
                        "the TDX platform, measurements, command, or output differ from policy"
                            .into(),
                    );
                }
            }
            // A passing test on the merge cannot tell what the check did without the answer.
            if record.in_cloud() && stale.take().is_some() {
                against.push(
                    "run the TDX job again for both checks in the current environment".into(),
                );
            }
        }
    }
    Verdict {
        origin,
        policy: against,
        stale,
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
        Means::Agent { usage, effort, .. } => {
            if usage.sent_effort.is_some_and(|sent| sent != *effort) {
                reasons.push("the effort of the proxy differs from the plan".into());
            }
            if usage.simulated {
                reasons.push("the run was a rehearsal without a real model".into());
            }
            if usage.models.is_empty() {
                reasons.push("no answer of the provider named its model and its use".into());
            }
        }
        Means::Job {
            rehearsal, cloud, ..
        } => {
            if record.task.kind != Kind::Issue {
                reasons.push("a job must answer an issue".into());
            }
            if record.in_cloud() {
                match cloud {
                    Some(facts) if facts.base_exit == 1 => {
                        if !hex(&facts.requested_sha256, 64) {
                            reasons.push("the TDX record lacks a valid command digest".into());
                        }
                    }
                    _ => reasons
                        .push("the check did not reject the base without the TDX answer".into()),
                }
            } else if cloud.is_some() {
                reasons.push("only a TDX answer can have a cloud record".into());
            }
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
    let mut reasons = paths
        .iter()
        .filter_map(|path| refusal(policy, path, job.is_some()));
    if let Some(reason) = reasons.next() {
        return Some(reason);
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
    let same = record.tests.environment.as_ref() == Some(&digest)
        && (!record.in_cloud()
            || (environment.test == record.tests.command
                && environment.image == record.tests.image));
    (!same).then_some(digest)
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
