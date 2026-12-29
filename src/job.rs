//! Work for a machine instead of an agent: the policy names a job, any machine may compute its answer, and a machine of GitHub checks that.
use std::collections::BTreeMap;

use anyhow::{Context as _, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::{paths::denied, policy::Policy, text};

pub mod tee;

/// A job that a maintainer offers, as the policy describes it.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Job {
    /// The label with which a maintainer offers an issue to machines. Agents leave such an issue alone.
    pub label: String,
    /// The files and directories that hold the answer, from the root. Nothing else may change.
    pub paths: Vec<String>,
    /// Computes the answer on a machine of GitHub without network access. Without it, only other machines can.
    #[serde(default)]
    pub run: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tee: Option<tee::Policy>,
    /// Machines of the policy whose answers count too.
    #[serde(default)]
    pub machines: Vec<String>,
    /// Whether answers from any other machine count too. Nobody can tell how those came about, so the project has to ask for them.
    #[serde(default)]
    pub elsewhere: bool,
    /// Passes only for a good answer. It runs on a clean machine without network access.
    pub check: String,
}

/// A machine that a maintainer vouches for. It signs its answers with a key that never leaves it.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Registered {
    /// The person who runs it, for readers.
    pub owner: String,
    /// The number of that person on GitHub, which a new name does not change. Only their runs can bring its answers.
    pub id: u64,
    /// The public half of its key, as in `ssh-ed25519 AAAA...`.
    pub key: String,
    /// What it is, for readers.
    #[serde(default)]
    pub about: String,
}

/// The machine whose key signed an answer.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Signer {
    pub name: String,
    pub key: String,
}

/// Where an answer comes from.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Machine {
    /// The run itself computed it, so GitHub vouches for the way and the time too.
    Github,
    /// A measured worker computed it, and GitHub checked its hardware evidence.
    Tdx,
    /// Someone brought it. Only the check says anything about it.
    Elsewhere,
}

impl Machine {
    pub fn name(self) -> &'static str {
        match self {
            Self::Github => "a machine of GitHub",
            Self::Tdx => "a measured TDX worker",
            Self::Elsewhere => "a machine of the contributor",
        }
    }
}

/// What a plan says about a job.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Planned {
    pub job: String,
    pub machine: Machine,
    pub run: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<tee::Platform>,
    pub paths: Vec<String>,
    /// The keys of the machines that this person may bring an answer from, by name.
    pub signers: BTreeMap<String, String>,
    /// Whether an answer without such a key counts too.
    pub elsewhere: bool,
    /// The branch of the fork with the answer, if another machine computed it.
    pub answer: Option<String>,
    /// A rehearsal skips some of the rules, so its record never counts.
    pub rehearsal: bool,
}

/// What a run used for a job.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Spent {
    /// Only GitHub can vouch for the time.
    seconds: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tee: Option<Box<tee::Verified>>,
    /// The machine whose signature the run checked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    signer: Option<Signer>,
}

/// What the run found out about the machine in the plan.
pub enum Source<'a> {
    Github(Option<u64>),
    Tdx(&'a tee::Verified),
    Known(&'a Signer),
    Other,
}

impl Source<'_> {
    /// Apply the same rules before signing an answer and when judging it under a later policy.
    pub fn allowed<'a>(&self, policy: &'a Policy, actor: u64, name: &str) -> Result<&'a Job> {
        let job = policy
            .jobs
            .get(name)
            .with_context(|| format!("this repository has no job {name}"))?;
        match self {
            Self::Github(_) => ensure!(
                job.on_github(),
                "the job {name} takes no answers from machines of GitHub"
            ),
            Self::Tdx(_) => ensure!(job.tee.is_some(), "the job {name} takes no TDX answers"),
            Self::Known(signer) => ensure!(
                job.signers(policy, actor)
                    .any(|(machine, key)| machine == signer.name && key == signer.key),
                "the job {name} takes no answers from the machine {}",
                signer.name
            ),
            Self::Other => ensure!(
                job.elsewhere,
                "the job {name} takes no answers from unknown machines"
            ),
        }
        Ok(job)
    }
}

impl Spent {
    pub fn source(&self, machine: Machine) -> Result<Source<'_>> {
        ensure!(
            machine == Machine::Github || self.seconds.is_none(),
            "the record counts time on a machine outside GitHub"
        );
        match (machine, self.tee.as_deref(), &self.signer) {
            (Machine::Tdx, Some(proof), None) => Ok(Source::Tdx(proof)),
            (Machine::Tdx, Some(_), Some(_)) => {
                anyhow::bail!("a TDX answer cannot name a known machine")
            }
            (Machine::Tdx, None, _) | (_, Some(_), _) => {
                anyhow::bail!("the machine and TDX evidence disagree")
            }
            (Machine::Github, None, None) => Ok(Source::Github(self.seconds)),
            (Machine::Elsewhere, None, Some(signer)) => Ok(Source::Known(signer)),
            (Machine::Elsewhere, None, None) => Ok(Source::Other),
            (Machine::Github, None, Some(_)) => {
                anyhow::bail!("the record names both GitHub and another machine")
            }
        }
    }
}

/// Whether one of the paths is this file or holds it.
pub fn holds(paths: &[String], file: &str) -> bool {
    paths.iter().any(|path| {
        let rest = file.strip_prefix(path.trim_end_matches('/'));
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    })
}

/// Checks a name that scripts and tables use.
fn named(name: &str) -> Result<()> {
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    ensure!(
        (1..=40).contains(&name.len()) && name.chars().all(plain) && !name.starts_with('-'),
        "the name of a job or a machine takes up to 40 lower-case letters, digits, and hyphens"
    );
    Ok(())
}

impl Registered {
    pub fn validate(&self, name: &str) -> Result<()> {
        named(name)?;
        let plain = |c: char| c.is_ascii_alphanumeric() || "+/=".contains(c);
        let key = self.key.strip_prefix("ssh-ed25519 ");
        ensure!(
            key.is_some_and(|key| key.len() == 68 && key.chars().all(plain)),
            "the machine {name} needs a `key` as in ssh-ed25519 AAAA..., without a comment"
        );
        Ok(())
    }
}

impl Job {
    /// Whether a machine of GitHub can answer this job.
    pub fn on_github(&self) -> bool {
        !self.run.trim().is_empty()
    }

    /// The same names and keys decide which signatures to try and which still count on a pull request.
    pub fn signers<'a>(
        &'a self,
        policy: &'a Policy,
        actor: u64,
    ) -> impl Iterator<Item = (&'a str, &'a str)> {
        self.machines.iter().filter_map(move |name| {
            let machine = policy.machines.get(name)?;
            (machine.id == actor).then_some((name.as_str(), machine.key.as_str()))
        })
    }

    pub fn validate(&self, name: &str, policy: &Policy) -> Result<()> {
        named(name)?;
        let label = self.label.trim();
        let simple = policy.simple.as_ref().map(|simple| simple.label.as_str());
        ensure!(
            !label.is_empty() && label != policy.label && Some(label) != simple,
            "the job {name} needs a label of its own"
        );
        ensure!(
            !self.check.trim().is_empty() && !self.check.contains('\0'),
            "the job {name} needs a `check`"
        );
        ensure!(
            !self.run.contains('\0'),
            "the job {name} has a NUL in `run`"
        );
        ensure!(
            self.elsewhere || !self.machines.is_empty() || self.on_github() || self.tee.is_some(),
            "the job {name} needs `run`, `tee`, `machines`, or `elsewhere = true`"
        );
        ensure!(
            self.machines
                .iter()
                .all(|name| policy.machines.contains_key(name)),
            "the job {name} names a machine that `machines` of the policy does not have"
        );
        if let Some(tee) = &self.tee {
            tee.validate(self)?;
        }
        let normal = |path: &str| {
            let mut parts = path.strip_suffix('/').unwrap_or(path).split('/');
            !path.starts_with('-')
                && !path.contains(char::is_control)
                && text::visible(path)
                && parts.all(|part| {
                    !part.is_empty()
                        && !part.ends_with(['.', ' '])
                        && !part.eq_ignore_ascii_case(".git")
                })
        };
        ensure!(
            !self.paths.is_empty() && self.paths.iter().all(|path| normal(path)),
            "the job {name} needs `paths` from the root, as in fuzz/corpus"
        );
        let closed = self.paths.iter().find(|path| denied(&policy.deny, path));
        ensure!(
            closed.is_none(),
            "the job {name} has a path that `deny` closes"
        );
        Ok(())
    }
}

/// Turns the policy into the rules for one job: its label offers the work, its check replaces the tests, and no model matters.
pub fn plan(
    policy: &mut Policy,
    name: &str,
    answer: Option<&str>,
    actor: u64,
    platform: Option<tee::Platform>,
) -> Result<Planned> {
    let job = policy
        .jobs
        .get(name)
        .with_context(|| format!("this repository has no job {name}"))?;
    let signers: BTreeMap<_, _> = job
        .signers(policy, actor)
        .map(|(name, key)| (name.to_owned(), key.to_owned()))
        .collect();
    let external = job.elsewhere || !signers.is_empty();
    let (machine, run) = if let Some(platform) = platform {
        ensure!(
            answer.is_none(),
            "choose either a TDX platform or an answer branch"
        );
        let tee = job
            .tee
            .as_ref()
            .filter(|t| t.pins(platform).is_some())
            .context("this job does not allow that TDX platform")?;
        (Machine::Tdx, &tee.command)
    } else if let Some(tee) = &job.tee {
        let platforms = tee.providers();
        anyhow::bail!(
            "the job {name} requires an explicit TDX platform. Read the guide at https://github.com/ciuzhienki/donagent/blob/main/docs/tdx.md before choosing {platforms} under provider in Actions. A worker can cost money"
        )
    } else if !job.on_github() && !external {
        anyhow::bail!("only owners of the machines listed for the job {name} can answer it")
    } else if let Some(branch) = answer {
        ensure!(
            external,
            "the job {name} takes no answers from machines of yours, so leave the answer empty"
        );
        let plain = |c: char| c.is_ascii_alphanumeric() || "-._/".contains(c);
        ensure!(
            branch.starts_with(|c: char| c.is_ascii_alphanumeric())
                && branch.chars().all(plain)
                && !branch.contains("..")
                && !branch.ends_with('.')
                && branch.split('/').all(|part| !part.is_empty()
                    && !part.starts_with('.')
                    && !part.ends_with(".lock")),
            "enter the branch of your fork with the answer, as in results/one"
        );
        (Machine::Elsewhere, &job.run)
    } else {
        ensure!(
            job.on_github(),
            "the job {name} only takes answers from other machines, so name the branch with yours"
        );
        (Machine::Github, &job.run)
    };
    policy.require_label = true;
    policy.label.clone_from(&job.label);
    policy.environment.test.clone_from(&job.check);
    policy.models.clear();
    policy.simple = None;
    Ok(Planned {
        job: name.to_owned(),
        machine,
        run: run.clone(),
        platform,
        paths: job.paths.clone(),
        signers,
        elsewhere: job.elsewhere,
        answer: answer.map(str::to_owned),
        rehearsal: false,
    })
}

#[cfg(test)]
pub mod tests;
