//! What a job requires of a measured worker, and what GitHub checked before signing.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

use crate::{change::sha256, job::Job, policy::hex};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, clap::ValueEnum, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    Phala,
    Gcp,
}

impl Platform {
    pub fn name(self) -> &'static str {
        match self {
            Self::Phala => "Phala",
            Self::Gcp => "GCP",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Pins {
    pub os: String,
    pub kms: String,
    pub compose: String,
    pub measurement: String,
}

impl Pins {
    fn valid(&self) -> bool {
        [&self.os, &self.kms, &self.compose, &self.measurement]
            .into_iter()
            .all(|digest| hex(digest, 64))
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub command: String,
    pub phala: Option<Pins>,
    pub gcp: Option<Pins>,
}

impl Policy {
    pub fn providers(&self) -> &'static str {
        match (&self.phala, &self.gcp) {
            (Some(_), Some(_)) => "phala or gcp",
            (Some(_), None) => "phala",
            (None, Some(_)) => "gcp",
            (None, None) => "an approved provider",
        }
    }

    pub fn pins(&self, platform: Platform) -> Option<&Pins> {
        match platform {
            Platform::Phala => self.phala.as_ref(),
            Platform::Gcp => self.gcp.as_ref(),
        }
    }

    pub fn validate(&self, job: &Job) -> Result<()> {
        ensure!(
            !job.on_github() && !job.elsewhere && job.machines.is_empty(),
            "a job with tee cannot allow other machines"
        );
        ensure!(
            matches!(job.paths.as_slice(), [path] if !path.ends_with('/')),
            "tee needs one answer file in paths"
        );
        ensure!(
            !self.command.trim().is_empty()
                && !self.command.contains('\0')
                && (self.gcp.is_some() || self.phala.is_some()),
            "tee needs a command and pins for phala or gcp"
        );
        ensure!(
            self.phala.iter().chain(&self.gcp).all(Pins::valid),
            "tee needs OS, KMS, Compose, and measurement digests of 64 hex digits"
        );
        Ok(())
    }
}

/// These facts come from the fixed verifier step, never from an answer branch.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Verified {
    pub platform: Platform,
    pub pins: Pins,
    pub output: String,
    pub request_sha256: String,
    pub answer_sha256: String,
    pub evidence_sha256: String,
    pub challenge: String,
    pub instance: String,
    pub device: String,
    pub aggregate: String,
    pub run_id: u64,
    pub attempt: u64,
}

impl Verified {
    pub fn valid(&self, run_id: u64, attempt: u64) -> bool {
        self.run_id == run_id
            && self.attempt == attempt
            && self.pins.valid()
            && !self.output.is_empty()
            && hex(&self.instance, 40)
            && self.instance != "0".repeat(40)
            && self.device != sha256("")
            && self.device != "0".repeat(64)
            && self.aggregate != "0".repeat(64)
            && [
                &self.device,
                &self.aggregate,
                &self.request_sha256,
                &self.answer_sha256,
                &self.evidence_sha256,
                &self.challenge,
            ]
            .into_iter()
            .all(|s| hex(s, 64))
    }

    pub fn fits(&self, job: &Job, requested: &str) -> bool {
        job.tee.as_ref().is_some_and(|policy| {
            policy.pins(self.platform) == Some(&self.pins)
                && requested == sha256(&policy.command)
                && matches!(job.paths.as_slice(), [path] if *path == self.output)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::job::{self, tests::offering};

    fn pins() -> Pins {
        Pins {
            os: "a".repeat(64),
            kms: "b".repeat(64),
            compose: "c".repeat(64),
            measurement: "d".repeat(64),
        }
    }

    fn measured() -> Job {
        let mut job = offering().jobs.remove("search").unwrap();
        job.run.clear();
        job.machines.clear();
        job.elsewhere = false;
        job.paths = vec!["answer.txt".into()];
        job.tee = Some(Policy {
            command: "bash search".into(),
            phala: Some(pins()),
            gcp: None,
        });
        job
    }

    #[test]
    fn a_measured_job_requires_one_file_a_command_and_all_the_measurements() {
        let rules = offering();
        let check = |job: &Job| job.validate("search", &rules);
        let job = measured();
        check(&job).unwrap();
        for paths in [vec!["results/".into()], vec!["a".into(), "b".into()]] {
            assert!(
                check(&Job {
                    paths,
                    ..job.clone()
                })
                .is_err()
            );
        }
        for change in [
            |tee: &mut Policy| tee.command = " ".into(),
            |tee: &mut Policy| tee.command = "bash\0search".into(),
            |tee: &mut Policy| tee.phala = None,
            |tee: &mut Policy| tee.phala.as_mut().unwrap().measurement.truncate(63),
            |tee: &mut Policy| {
                tee.gcp = Some(Pins {
                    os: "z".repeat(64),
                    ..pins()
                })
            },
        ] {
            let mut job = measured();
            change(job.tee.as_mut().unwrap());
            assert!(check(&job).is_err());
        }
    }

    #[test]
    fn a_contributor_must_choose_an_approved_platform_before_paying() {
        for (phala, gcp, choices) in [
            (true, false, "phala"),
            (false, true, "gcp"),
            (true, true, "phala or gcp"),
        ] {
            let mut policy = offering();
            let mut task = measured();
            let tee = task.tee.as_mut().unwrap();
            tee.phala = phala.then(pins);
            tee.gcp = gcp.then(pins);
            policy.jobs.insert("search".into(), task);
            let error = job::plan(&mut policy, "search", None, 3, None)
                .unwrap_err()
                .to_string();
            assert!(
                error.contains(&format!("choosing {choices} under provider")),
                "{error}"
            );
            assert!(error.contains("cost money") && error.contains("docs/tdx.md"));
            for (platform, allowed) in [(Platform::Phala, phala), (Platform::Gcp, gcp)] {
                assert!(
                    job::plan(&mut policy, "search", Some("answer"), 3, Some(platform)).is_err()
                );
                let made = job::plan(&mut policy.clone(), "search", None, 3, Some(platform));
                assert_eq!(made.is_ok(), allowed);
            }
        }
    }
}
