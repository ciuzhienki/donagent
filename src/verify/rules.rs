//! What speaks against a change whose origin is proven.
use super::facts::Pull;
use crate::{
    job::{Machine, Signer},
    ledger::{ModelUse, Report},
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

/// Reasons against a change whose origin is proven.
pub fn objections(policy: &Policy, pull: &Pull, record: &Record) -> Vec<String> {
    let author = pull.author.as_ref().and_then(|author| author.database_id);
    let mut reasons = Vec::new();
    if author != Some(record.run.actor_id) {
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
        Means::Agent { usage, .. } => reasons.extend(models(policy, record.task.simple, usage)),
        Means::Job {
            rehearsal: true, ..
        } => reasons.push("the run was a rehearsal".into()),
        Means::Job {
            job,
            machine,
            signer,
            ..
        } => reasons.extend(source(
            policy,
            record.run.actor_id,
            job,
            *machine,
            signer.as_ref(),
        )),
    }
    reasons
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
    if usage.simulated {
        reasons.push("the run was a rehearsal without a real model".into());
    }
    if !policy.allows_provider(usage.provider) {
        let provider = usage.provider.name();
        reasons.push(format!("the provider {provider} is not accepted here"));
    }
    if usage.models.is_empty() {
        reasons.push("no answer of the provider named its model and its use".into());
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
