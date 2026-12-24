//! Work for a machine instead of an agent: the policy names a job, any machine may compute its answer, and a machine of GitHub checks that.
use std::collections::BTreeMap;

use anyhow::{Context as _, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::{paths::denied, policy::Policy};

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
    /// Someone brought it. Only the check says anything about it.
    Elsewhere,
}

impl Machine {
    pub fn name(self) -> &'static str {
        match self {
            Self::Github => "a machine of GitHub",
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
#[derive(Deserialize)]
pub struct Spent {
    pub seconds: Option<u64>,
    /// The machine whose signature the run checked.
    #[serde(default)]
    pub signer: Option<Signer>,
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
    pub fn validate(&self, name: &str, policy: &Policy) -> Result<()> {
        named(name)?;
        let label = self.label.trim();
        let simple = policy.simple.as_ref().map(|simple| simple.label.as_str());
        ensure!(
            !label.is_empty() && label != policy.label && Some(label) != simple,
            "the job {name} needs a label of its own"
        );
        ensure!(
            !self.check.trim().is_empty(),
            "the job {name} needs a `check`"
        );
        ensure!(
            self.elsewhere || !self.machines.is_empty() || !self.run.trim().is_empty(),
            "the job {name} needs a `run`, `machines`, or `elsewhere = true` for answers from any machine"
        );
        let unknown = |machine: &&String| !policy.machines.contains_key(*machine);
        ensure!(
            !self.machines.iter().any(|machine| unknown(&machine)),
            "the job {name} names a machine that `machines` of the policy does not have"
        );
        let normal = |path: &str| {
            let mut parts = path.trim_end_matches('/').split('/');
            !path.starts_with('-') && parts.all(|part| !matches!(part, "" | "." | ".."))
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
pub fn plan(policy: &mut Policy, name: &str, answer: Option<&str>, actor: u64) -> Result<Planned> {
    let job = policy
        .jobs
        .get(name)
        .cloned()
        .with_context(|| format!("this repository has no job {name}"))?;
    let known = job.machines.iter().filter_map(|machine| {
        let known = policy.machines.get(machine)?;
        (known.id == actor).then(|| (machine.clone(), known.key.clone()))
    });
    let signers: BTreeMap<_, _> = known.collect();
    if let Some(branch) = answer {
        ensure!(
            job.elsewhere || !signers.is_empty(),
            "the job {name} takes no answers from machines of yours, so leave the answer empty"
        );
        let plain = |c: char| c.is_ascii_alphanumeric() || "-._/".contains(c);
        ensure!(
            branch.starts_with(|c: char| c.is_ascii_alphanumeric()) && branch.chars().all(plain),
            "this is no name of a branch with an answer"
        );
    } else {
        ensure!(
            !job.run.trim().is_empty(),
            "the job {name} only takes answers from other machines, so name the branch with yours"
        );
    }
    policy.label = job.label;
    policy.environment.test = job.check;
    policy.models.clear();
    policy.simple = None;
    Ok(Planned {
        job: name.to_owned(),
        machine: answer.map_or(Machine::Github, |_| Machine::Elsewhere),
        run: job.run,
        paths: job.paths,
        signers,
        elsewhere: job.elsewhere,
        answer: answer.map(str::to_owned),
        rehearsal: false,
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::policy::tests::policy;

    /// A policy with the job `search` and the machine `lab` of person 3.
    pub fn offering() -> Policy {
        let mut policy = policy();
        let lab = Registered {
            owner: "someone".into(),
            id: 3,
            key: format!("ssh-ed25519 {}", "A".repeat(68)),
            about: "aarch64".into(),
        };
        policy.machines.insert("lab".into(), lab);
        let job = Job {
            label: "compute".into(),
            paths: vec!["answers/".into(), "best.txt".into()],
            run: "sh search.sh".into(),
            elsewhere: true,
            machines: vec!["lab".into()],
            check: "sh check.sh".into(),
        };
        policy.jobs.insert("search".into(), job);
        policy
    }

    #[test]
    fn a_path_holds_itself_and_what_is_below() {
        let paths = ["answers/".to_owned(), "best.txt".to_owned()];
        for (file, expected) in [
            ("answers/1.txt", true),
            ("answers/a/b", true),
            ("best.txt", true),
            ("best.txt.sh", false),
            ("answers-2/1.txt", false),
            ("src/answers/1.txt", false),
            ("Best.txt", false),
        ] {
            assert_eq!(holds(&paths, file), expected, "{file}");
        }
    }

    #[test]
    fn mistakes_in_a_job_are_found() {
        offering().jobs["search"]
            .validate("search", &offering())
            .unwrap();
        type Case = (fn(&mut Job), &'static str);
        let cases: [Case; 10] = [
            (
                |job| {
                    job.run.clear();
                    job.machines.clear();
                    job.elsewhere = false;
                },
                "run",
            ),
            (|job| job.machines.push("other".into()), "names a machine"),
            (|job| job.label = " ".into(), "label"),
            (|job| job.label = "donagent".into(), "label"),
            (|job| job.check = " ".into(), "check"),
            (|job| job.paths.clear(), "paths"),
            (|job| job.paths = vec!["../x".into()], "paths"),
            (|job| job.paths = vec!["/etc".into()], "paths"),
            (|job| job.paths = vec!["--x".into()], "paths"),
            (|job| job.paths = vec!["scripts/x".into()], "deny"),
        ];
        for (change, part) in cases {
            let policy = offering();
            let mut job = policy.jobs["search"].clone();
            change(&mut job);
            let error = job.validate("search", &policy).unwrap_err().to_string();
            assert!(error.contains(part), "{error}");
        }
        let policy = offering();
        for name in ["", "-x", "A", "a b"] {
            assert!(policy.jobs["search"].validate(name, &policy).is_err());
        }
    }

    #[test]
    fn a_machine_needs_a_plain_key() {
        let lab = offering().machines["lab"].clone();
        lab.validate("lab").unwrap();
        assert!(lab.validate("Lab 1").is_err());
        let long = "A".repeat(68);
        for key in [
            String::new(),
            format!("ssh-rsa {long}"),
            format!("ssh-ed25519 {long} someone@home"),
            format!("ssh-ed25519 {}\nx", "A".repeat(66)),
        ] {
            let lab = Registered { key, ..lab.clone() };
            assert!(lab.validate("lab").is_err(), "{}", lab.key);
        }
    }

    #[test]
    fn a_job_replaces_the_rules_for_agents() {
        let mut policy = offering();
        let made = plan(&mut policy, "search", None, 4).unwrap();
        assert_eq!((made.machine, made.answer), (Machine::Github, None));
        assert_eq!(policy.label, "compute");
        assert_eq!(policy.environment.test, "sh check.sh");

        let made = plan(&mut offering(), "search", Some("found/1"), 4).unwrap();
        assert_eq!(made.machine, Machine::Elsewhere);
        assert_eq!(made.answer.as_deref(), Some("found/1"));

        for branch in ["", "--upload-pack=x", "a b", "a:b"] {
            assert!(plan(&mut offering(), "search", Some(branch), 4).is_err());
        }
        assert!(plan(&mut offering(), "other", None, 4).is_err());
        let mut policy = offering();
        policy.jobs.get_mut("search").unwrap().elsewhere = false;
        let error = plan(&mut policy, "search", Some("found"), 4).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("no answers from machines of yours")
        );
        // The owner of a machine that the job names may still bring its answers.
        let made = plan(&mut policy.clone(), "search", Some("found"), 3).unwrap();
        assert!(made.signers.contains_key("lab") && !made.elsewhere);
        assert!(plan(&mut policy, "search", None, 4).is_ok());
        let mut policy = offering();
        policy.jobs.get_mut("search").unwrap().run.clear();
        assert!(plan(&mut policy, "search", None, 4).is_err());
        assert!(plan(&mut policy, "search", Some("found"), 4).is_ok());
    }
}
