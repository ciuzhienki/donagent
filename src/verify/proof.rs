//! Reads what GitHub signed or kept about a change, and tells how much that proves.
use std::{cmp::Reverse, collections::HashSet, path::Path};

use anyhow::{Context as _, Result, anyhow, bail, ensure};

use super::{
    facts::{Attestation, Certificate, Job, Jobs, Project, Run, Statement, Verification},
    rules::{Verdict, judge},
};
use crate::{
    change::subject,
    policy::{Evidence, Policy},
    record::{KIND, Record, read},
};

/// The workflow whose runs count, in any repository that calls it.
const WORKFLOW: &str = "ciuzhienki/donagent/.github/workflows/contribute.yml";

pub struct Proof {
    pub evidence: Evidence,
    pub record: Record,
    pub link: String,
}

/// Where the proofs are, and what they have to fit.
pub struct Search<'a> {
    /// The directory with what scripts/proof saves, and with `NAME.paths`, the files that the change has: `NAME.attested.json` from `gh attestation verify`, or `NAME.refused` if that finds no good signature, or `NAME.RUN.ARTIFACT.record.json` and `RUN.run.json`, each with `RUN.jobs.json`
    pub proofs: &'a Path,
    pub policy: &'a Policy,
    pub project: &'a Project,
    /// Whose work it has to be.
    pub person: Option<u64>,
}

/// Checks that every job of a run had a machine of GitHub. The signature speaks only for the job that asked for it, and a machine of the contributor could have made up what the others found.
fn hosted(proofs: &Path, run: u64) -> Result<()> {
    let jobs: Jobs = read(&proofs.join(format!("{run}.jobs.json")))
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
        jobs.jobs.iter().any(|job| job.runner_group_id == Some(0)) && jobs.jobs.iter().all(known),
        "a job of the run used a machine that GitHub does not control"
    );
    Ok(())
}

/// Checks that the records of this commit of the workflow count.
fn approved(policy: &Policy, commit: &str) -> Result<()> {
    if let Some(reason) = policy.withdrawn.get(commit) {
        bail!("the workflow commit {commit:.10} was withdrawn: {reason}");
    }
    ensure!(
        policy.workflows.is_empty() || policy.workflows.iter().any(|good| good == commit),
        "the workflow commit {commit} is not approved here"
    );
    Ok(())
}

/// Checks a signature, and tells how much it proves.
fn signed(proofs: &Path, attestation: &Attestation, policy: &Policy) -> Result<Evidence> {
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
    approved(policy, build_signer_digest)?;
    ensure!(
        runner_environment == "github-hosted",
        "the run used a machine that GitHub does not control"
    );
    let run = &predicate.run;
    ensure!(
        run.workflow == *build_signer_digest,
        "the record names a different workflow commit than the signature"
    );
    let end = format!("/actions/runs/{}/attempts/{}", run.run_id, run.attempt);
    ensure!(
        *source_repository_identifier == run.repository_id.to_string()
            && run_invocation_uri.ends_with(&end),
        "the record names another repository or run than the signature"
    );
    hosted(proofs, run.run_id)?;
    Ok(evidence)
}

fn kept(run: &Run, record: &Record, project: &Project, policy: &Policy) -> Result<()> {
    let own = project.id;
    ensure!(
        run.repository.id == own
            && run.head_repository.id == own
            && record.run.repository_id == own,
        "the run is not from this repository"
    );
    ensure!(
        run.event == "workflow_dispatch" && run.head_branch.as_deref() == Some(&project.branch),
        "nobody started the run by hand from the default branch"
    );
    let used = run
        .referenced_workflows
        .iter()
        .find(|used| used.path.split('@').next() == Some(WORKFLOW))
        .context("the run did not use the workflow for contributions")?;
    approved(policy, &used.sha)?;
    ensure!(
        record.run.workflow == used.sha,
        "the record names a different workflow commit than the run"
    );
    ensure!(
        run.id == record.run.run_id && run.actor.id == record.run.actor_id,
        "the record names another run or person than GitHub"
    );
    Ok(())
}

impl Search<'_> {
    fn attested(&self, path: &Path) -> Result<Vec<Result<Proof>>> {
        // A record in another format cannot speak for the change, or prevent a second one from doing so.
        #[derive(serde::Deserialize)]
        #[serde(untagged)]
        enum Candidate {
            Known(Box<Attestation>),
            Other(serde::de::IgnoredAny),
        }
        let attestations: Vec<Candidate> = read(path)?;
        ensure!(!attestations.is_empty(), "the list of signatures is empty");
        let check = |candidate| {
            let Candidate::Known(attestation) = candidate else {
                bail!("the signature has no readable record of a single agent or job");
            };
            let evidence = signed(self.proofs, &attestation, self.policy)?;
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

    fn recorded(&self, path: &Path, run: &str) -> Result<Proof> {
        let record: Record = read(path)?;
        let run: Run = read(&self.proofs.join(format!("{run}.run.json")))?;
        kept(&run, &record, self.project, self.policy)?;
        hosted(self.proofs, run.id)?;
        Ok(Proof {
            evidence: Evidence::Recorded,
            link: run.html_url,
            record,
        })
    }

    /// Reads every proof with a name.
    fn all(&self, wanted: &str) -> Result<Vec<Result<Proof>>> {
        let mut proofs = Vec::new();
        for entry in std::fs::read_dir(self.proofs)? {
            let path = entry?.path();
            let name = path.file_name().and_then(|name| name.to_str());
            let Some((of, kind)) = name.and_then(|name| name.split_once('.')) else {
                continue;
            };
            if of != wanted {
                continue;
            }
            if kind == "attested.json" {
                proofs.extend(self.attested(&path)?);
            } else if kind == "refused" {
                proofs.push(Err(anyhow!(
                    "GitHub has a signature for this change, but not from the workflow of Donagent on a machine of GitHub"
                )));
            } else if let Some((run, _)) = kind
                .strip_suffix(".record.json")
                .and_then(|kind| kind.split_once('.'))
            {
                proofs.push(self.recorded(&path, run));
            }
        }
        Ok(proofs)
    }

    /// Finds the best proof with a name for the subject of a change and what speaks against it, or the reasons why each one fails.
    pub fn best(&self, name: &str, text: &str) -> Result<(Proof, Verdict), Vec<String>> {
        let paths = std::fs::read_to_string(self.proofs.join(format!("{name}.paths"))).ok();
        let paths: Option<Vec<_>> = paths.map(|text| text.lines().map(str::to_owned).collect());
        let known = |proof: &Proof| {
            let record = &proof.record;
            text == subject(record.repository.id, &record.base, &record.change.tree)
        };
        let mut good = Vec::new();
        let mut reasons = Vec::new();
        for proof in self.all(name).unwrap_or_else(|error| vec![Err(error)]) {
            match proof {
                Ok(proof) if !known(&proof) => {
                    reasons.push("the record is for another change".to_owned())
                }
                Ok(proof) if proof.record.in_cloud() && proof.evidence != Evidence::Attested => {
                    reasons.push(
                        "a TDX answer needs a GitHub signature from an approved workflow".into(),
                    );
                }
                Ok(proof) => good.push(proof),
                Err(error) => reasons.push(format!("{error:#}")),
            }
        }
        // A run that failed can leave a record of the same change as one that passed.
        good.into_iter()
            .map(|proof| {
                let verdict = judge(self.policy, self.person, &proof.record, paths.as_deref());
                (proof, verdict)
            })
            .min_by_key(|(proof, verdict)| (verdict.count(), Reverse(proof.evidence)))
            .ok_or(reasons)
    }
}
