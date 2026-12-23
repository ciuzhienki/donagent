//! Grades the evidence behind a pull request, commit by commit, from what GitHub signed or kept.
use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap, HashSet},
    fmt::Write as _,
    path::{Path, PathBuf},
};

use anyhow::{Context as _, Result, ensure};
use serde_json::json;

use crate::{
    change::{sha256, subject},
    ledger::ModelUse,
    policy::{Evidence, Policy, hex},
    record::{KIND, MARK, RUNS, Record, Source, Summary, read},
};

mod facts;

use facts::{
    Answer, Attestation, Certificate, Commit, Job, Jobs, Node, Parent, Pull, Run, Statement,
    Target, Verification,
};

/// The workflow whose runs count, in any repository that calls it.
const WORKFLOW: &str = "ciuzhienki/donagent/.github/workflows/contribute.yml";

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
    /// The directory with `COMMIT.attested.json` from `gh attestation verify`, or `COMMIT.RUN.ARTIFACT.record.json` and `RUN.run.json`, and with `RUN.jobs.json`
    #[arg(long)]
    proofs: PathBuf,
    /// A commit of the workflow to accept besides those of the policy: the one that the owner lets grade the work
    #[arg(long)]
    workflow: Option<String>,
    /// The directory for status.json and comment.md
    #[arg(long)]
    output: PathBuf,
}

struct Proof {
    evidence: Evidence,
    record: Record,
    link: String,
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

/// Checks that every job of a run had a machine of GitHub. The signature speaks only for the job that asked for it, and a machine of the contributor could have made up what the others found.
fn hosted(options: &Options, run: u64) -> Result<()> {
    let jobs: Jobs = read(&options.proofs.join(format!("{run}.jobs.json")))
        .with_context(|| format!("GitHub does not list the jobs of run {run}"))?;
    ensure!(
        jobs.total_count == jobs.jobs.len(),
        "the run has too many jobs to check"
    );
    // The machines of GitHub are group 0, a number that no one else can have.
    let own = jobs
        .jobs
        .iter()
        .filter(|job| job.runner_group_id == Some(0));
    let own: HashSet<_> = own.filter_map(|job| job.runner_id).collect();
    let known = |job: &Job| match (job.runner_group_id, job.runner_id) {
        (Some(group), _) => group == 0,
        // An attempt also lists the jobs that it took over from an earlier one, with their machine but without its group.
        (None, Some(machine)) => own.contains(&machine),
        // The job never started.
        (None, None) => job.conclusion.as_deref() != Some("success"),
    };
    ensure!(
        jobs.jobs.iter().all(known),
        "a job of the run used a machine that GitHub does not control"
    );
    Ok(())
}

/// Checks a signature, and tells how much it proves.
fn signed(options: &Options, attestation: &Attestation, policy: &Policy) -> Result<Evidence> {
    let Certificate {
        build_signer_digest,
        runner_environment,
        source_repository_identifier,
        run_invocation_uri,
    } = &attestation.verification_result.signature.certificate;
    let Statement {
        predicate_type,
        predicate,
    } = &attestation.verification_result.statement;
    ensure!(
        predicate_type == KIND,
        "the signature is for something else"
    );
    // GitHub also finds commits of forks by the name of this repository, so anyone can change the workflow and have that one sign.
    let evidence = if policy.workflows.is_empty() {
        Evidence::Reported
    } else {
        Evidence::Attested
    };
    ensure!(
        policy.workflows.is_empty() || policy.workflows.contains(build_signer_digest),
        "the workflow commit {build_signer_digest} is not approved here"
    );
    ensure!(
        runner_environment == "github-hosted",
        "the run used a machine that GitHub does not control"
    );
    let run = &predicate.run;
    let end = format!("/actions/runs/{}/attempts/{}", run.run_id, run.attempt);
    ensure!(
        *source_repository_identifier == run.repository_id.to_string()
            && run_invocation_uri.ends_with(&end),
        "the record names another repository or run than the signature"
    );
    hosted(options, run.run_id)?;
    Ok(evidence)
}

fn kept(run: &Run, record: &Record, target: &Target, policy: &Policy) -> Result<()> {
    let own = target.database_id;
    ensure!(
        run.repository.id == own
            && run.head_repository.id == own
            && record.run.repository_id == own,
        "the run is not from this repository"
    );
    ensure!(
        run.event == "workflow_dispatch"
            && run.head_branch.as_deref() == Some(&target.default_branch_ref.name),
        "nobody started the run by hand from the default branch"
    );
    let used = run
        .referenced_workflows
        .iter()
        .find(|used| used.path.split('@').next() == Some(WORKFLOW))
        .context("the run did not use the workflow for contributions")?;
    ensure!(
        policy.workflows.is_empty() || policy.workflows.contains(&used.sha),
        "the workflow commit {} is not approved here",
        used.sha
    );
    ensure!(
        run.id == record.run.run_id && run.actor.id == record.run.actor_id,
        "the record names another run or person than GitHub"
    );
    Ok(())
}

fn attested(options: &Options, policy: &Policy, path: &Path) -> Result<Vec<Result<Proof>>> {
    let attestations: Vec<Attestation> = read(path)?;
    let check = |attestation: Attestation| {
        let evidence = signed(options, &attestation, policy)?;
        let Verification {
            signature,
            statement,
        } = attestation.verification_result;
        Ok(Proof {
            evidence,
            record: statement.predicate,
            link: signature.certificate.run_invocation_uri,
        })
    };
    Ok(attestations.into_iter().map(check).collect())
}

fn recorded(
    options: &Options,
    policy: &Policy,
    target: &Target,
    path: &Path,
    run: &str,
) -> Result<Proof> {
    let record: Record = read(path)?;
    let run: Run = read(&options.proofs.join(format!("{run}.run.json")))?;
    kept(&run, &record, target, policy)?;
    hosted(options, run.id)?;
    Ok(Proof {
        evidence: Evidence::Recorded,
        link: run.html_url,
        record,
    })
}

/// Reads every proof that there is for a commit.
fn proofs(
    options: &Options,
    policy: &Policy,
    target: &Target,
    commit: &Commit,
) -> Result<Vec<Result<Proof>>> {
    let mut proofs = Vec::new();
    for entry in std::fs::read_dir(&options.proofs)? {
        let path = entry?.path();
        let name = path.file_name().and_then(|name| name.to_str());
        let Some((of, kind)) = name.and_then(|name| name.split_once('.')) else {
            continue;
        };
        if of != commit.oid {
            continue;
        }
        if kind == "attested.json" {
            proofs.extend(attested(options, policy, &path)?);
        } else if let Some((run, _)) = kind
            .strip_suffix(".record.json")
            .and_then(|kind| kind.split_once('.'))
        {
            proofs.push(recorded(options, policy, target, &path, run));
        }
    }
    Ok(proofs)
}

/// Finds the best proof of a commit, or the reasons why each one fails.
fn prove(
    options: &Options,
    policy: &Policy,
    target: &Target,
    commit: &Commit,
) -> Result<Proof, Vec<String>> {
    let Some(text) = change(target, commit) else {
        return Err(Vec::new());
    };
    let known = |proof: &Proof| {
        let record = &proof.record;
        text == subject(record.repository.id, &record.base, &record.change.tree)
    };
    let mut good = Vec::new();
    let mut reasons = Vec::new();
    for proof in proofs(options, policy, target, commit).unwrap_or_else(|error| vec![Err(error)]) {
        match proof {
            Ok(proof) if known(&proof) => good.push(proof),
            Ok(_) => reasons.push("the record is for another change".to_owned()),
            Err(error) => reasons.push(format!("{error:#}")),
        }
    }
    // A run that failed can leave a record of the same change as one that passed.
    good.into_iter()
        .min_by_key(|proof| {
            let against = objections(policy, &target.pull_request, &proof.record);
            (against.len(), Reverse(proof.evidence))
        })
        .ok_or(reasons)
}

/// Whether the model that answered is the one that was asked for. Providers may add a date or a version, as in `-2026-04-23`, `-001`, or `-preview`, while `-mini` or `-5` is another model.
fn same(requested: &str, served: &str) -> bool {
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
fn objections(policy: &Policy, pull: &Pull, record: &Record) -> Vec<String> {
    let author = pull.author.as_ref().and_then(|author| author.database_id);
    let mut reasons = Vec::new();
    if record.usage.simulated {
        reasons.push("the run was a rehearsal without a real model".into());
    }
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
    if record.usage.models.is_empty() {
        reasons.push("no answer of the provider named its model and its use".into());
    }
    for ModelUse {
        requested, served, ..
    } in &record.usage.models
    {
        let simple = record.task.simple;
        if !policy.allows_model(requested, simple) {
            reasons.push(format!("{requested} is not accepted here"));
        } else if !policy.allows_model(served, simple) && !same(requested, served) {
            reasons.push(format!("{served} answered instead of {requested}"));
        }
    }
    reasons
}

/// Text for a cell of a table, in a code span so that nothing in it is markup.
pub fn cell(text: &str) -> String {
    let clean = |c: char| if c.is_control() || c == '`' { ' ' } else { c };
    let text: String = text.chars().map(clean).take(100).collect();
    format!("`{}`", text.replace('|', "\\|"))
}

pub fn run(options: &Options) -> Result<()> {
    let mut policy = Policy::read(&options.policy)?;
    if let Some(workflow) = &options.workflow {
        ensure!(hex(workflow, 40), "`--workflow` takes a full commit hash");
        policy.workflows.push(workflow.clone());
    }
    let target = read::<Answer>(&options.pull)?.data.repository;
    let pull = &target.pull_request;
    let mut table = String::from(
        "| Commit | Evidence | Agent | Model | Input | Cached | Output | Tests |\n| --- | --- | --- | --- | --- | --- | --- | --- |\n",
    );
    let (mut runs, mut places) = (BTreeMap::new(), HashMap::new());
    let (mut known, mut total) = (0, 0);
    let mut evidence = Evidence::Attested;
    let mut reasons = Vec::new();
    let commits = pull.commits.nodes.iter().map(|node| &node.commit);
    for commit in commits.filter(|commit| !joins(pull, commit)) {
        total += 1;
        let short: String = commit.oid.chars().take(10).collect();
        let proof = match prove(options, &policy, &target, commit) {
            Ok(proof) => proof,
            Err(failed) => {
                writeln!(table, "| `{short}` | none | | | | | | |")?;
                reasons.extend(failed);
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
        for model in &record.usage.models {
            writeln!(
                table,
                "| `{short}` | [{}]({}) | {:?} {} | {} | {} | {} | {} | {tests} |",
                proof.evidence.name(),
                proof.link,
                record.agent,
                record.version,
                cell(&model.served),
                model.usage.input,
                model.usage.cached,
                model.usage.output,
            )?;
        }
        reasons.extend(objections(&policy, pull, &record));
        let run = (record.run.run_id, record.run.attempt);
        let place = proof.link.strip_prefix("https://github.com/");
        if let Some((place, _)) = place.and_then(|place| place.split_once("/actions/")) {
            places.insert(run, place.to_owned());
        }
        runs.insert(run, (proof.evidence, record));
    }

    let models: Vec<_> = runs
        .values()
        .flat_map(|(_, record)| &record.usage.models)
        .collect();
    let mut names: Vec<_> = models.iter().map(|model| model.served.clone()).collect();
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
        .map(|(&(run, attempt), (evidence, record))| Source {
            run,
            attempt,
            evidence: *evidence,
            tokens: record.usage.tokens,
            place: places.remove(&(run, attempt)),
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
    let claimed = known > 0 || !reasons.is_empty();
    // Runs name their branches, and maintainers and Intake give the label.
    let agents = claimed
        || pull.head_ref_name.starts_with("donagent/")
        || pull
            .labels
            .nodes
            .iter()
            .any(|label| label.name == policy.label);
    if agents && pull.commits.total_count != pull.commits.nodes.len() {
        reasons.push("the pull request has too many commits to check".into());
    }
    if known < total && claimed && policy.evidence > Evidence::Reported {
        reasons.push("not every commit has a record".into());
    } else if agents && evidence < policy.evidence {
        reasons.push(format!(
            "this repository asks for {} evidence",
            policy.evidence.name()
        ));
    }
    if known == 0 && !policy.ordinary {
        reasons.push("this repository only takes work with a record of Donagent".into());
    }
    let description = match reasons.first() {
        Some(reason) => format!("Not accepted: {reason}"),
        None if claimed => summary.to_string(),
        None => "No agent record, so review it like any other pull request".into(),
    };
    let description: String = description.chars().take(140).collect();
    let state = if reasons.is_empty() {
        "success"
    } else {
        "failure"
    };
    let status =
        json!({"state": state, "context": "donagent/evidence", "description": description});
    let status = json!({"sha": pull.head_ref_oid, "claimed": claimed, "status": status});
    let mut text = format!(
        "{MARK}{description}\n{RUNS}{} -->\n\n{table}\n",
        json!(sources)
    );
    for reason in &reasons {
        writeln!(text, "- {}", cell(reason))?;
    }
    if known > 0 && evidence == Evidence::Reported {
        text += "- No commit of the workflow is approved, so a changed workflow could have signed this.\n";
    }
    text += "\nThis shows where the change comes from, not whether it is right.\n";
    std::fs::write(options.output.join("status.json"), status.to_string())?;
    std::fs::write(options.output.join("comment.md"), text)?;
    Ok(())
}

#[cfg(test)]
mod tests;
