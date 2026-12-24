//! What a run says about a change: who ran which model, how much it used, and whether the tests passed.
use std::{fmt, path::PathBuf, str::FromStr};

use anyhow::{Context as _, Result, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{
    change::{Repository, sha256, subject},
    gate::{self, Agent, Effort, Plan, Task},
    job::{self, Machine, Spent},
    ledger::Report,
    pack::Change,
    policy::Evidence,
};

/// The start of the comment about the evidence. People do not see it.
pub const MARK: &str = "<!-- donagent evidence -->\n";
pub const KIND: &str = "https://github.com/ciuzhienki/donagent/contribution/v1";

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Record {
    pub repository: Repository,
    pub base: String,
    pub change: Change,
    pub task: Task,
    #[serde(flatten)]
    pub means: Means,
    pub tests: Tests,
    /// Whether the contributor chose the tests and the other rules, as the project had none.
    #[serde(default)]
    pub guest: bool,
    pub run: Run,
}

/// The fields of one source only. A record with both kinds of work has no unambiguous grade.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum Means {
    Agent {
        agent: Agent,
        version: String,
        effort: Effort,
        #[serde(rename = "use")]
        usage: Report,
    },
    Job {
        job: String,
        machine: Machine,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cloud: Option<Cloud>,
        #[serde(flatten)]
        spent: Spent,
        rehearsal: bool,
    },
}

/// Facts from the approved plan and the separate GitHub runner, never from the remote machine.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Cloud {
    pub requested_sha256: String,
    pub base_exit: u8,
}

impl Record {
    pub fn in_cloud(&self) -> bool {
        matches!(
            self.means,
            Means::Job {
                machine: Machine::Tdx,
                ..
            }
        )
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Tests {
    pub command: String,
    pub image: String,
    /// The hash of the environment. Older records have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
    pub passed: bool,
}

/// The run on GitHub, by the numbers that stay the same when names change.
#[derive(Clone, Debug, Deserialize, Serialize, clap::Args)]
pub struct Run {
    /// The repository that ran the workflow
    #[arg(long)]
    pub repository_id: u64,
    #[arg(long)]
    pub run_id: u64,
    #[arg(long)]
    pub attempt: u64,
    /// The person who started the run
    #[arg(long)]
    pub actor: String,
    #[arg(long)]
    pub actor_id: u64,
    /// The commit of the workflow
    #[arg(long)]
    pub workflow: String,
}

#[derive(clap::Args)]
pub struct Options {
    /// The directory with plan.json, change.json, and ledger.json, to which this adds record.json and change.txt
    #[arg(long)]
    files: PathBuf,
    /// Whether the tests passed
    #[arg(long, action = clap::ArgAction::Set)]
    passed: bool,
    /// Exit status of the independent check without the TDX answer
    #[arg(long)]
    base_exit: Option<u8>,
    #[command(flatten)]
    run: Run,
}

pub fn read<T: DeserializeOwned>(path: &std::path::Path) -> Result<T> {
    let bytes = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    serde_json::from_slice(&bytes).with_context(|| format!("cannot use {}", path.display()))
}

pub fn run(options: Options) -> Result<()> {
    let plan: Plan = read(&options.files.join("plan.json"))?;
    let cloud = matches!(&plan.means, gate::Means::Job(job) if job.machine == Machine::Tdx);
    ensure!(
        options.base_exit == cloud.then_some(1),
        "only a TDX run needs a check that exited 1 without the answer"
    );
    let change: Change = read(&options.files.join("change.json"))?;
    let text = subject(plan.repository.id, &plan.base, &change.tree);
    let ledger = options.files.join("ledger.json");
    let means = match plan.means {
        gate::Means::Agent(lent) => {
            let usage: Report = read(&ledger)?;
            plan.policy.check_effort(lent.effort)?;
            ensure!(
                usage.sent_effort == Some(lent.effort),
                "the proxy did not confirm the planned effort"
            );
            Means::Agent {
                agent: lent.agent,
                version: lent.release.version,
                effort: lent.effort,
                usage,
            }
        }
        gate::Means::Job(job) => {
            ensure!(
                plan.task.kind == gate::Kind::Issue,
                "a job must answer an issue"
            );
            let spent: Spent = read(&ledger)?;
            let source = spent.source(job.machine)?;
            let offered = source.allowed(&plan.policy, options.run.actor_id, &job.job)?;
            ensure!(
                offered.check == plan.policy.environment.test
                    && offered.paths == job.paths
                    && job.answer.is_some() == (job.machine == Machine::Elsewhere)
                    && job.platform.is_some() == cloud,
                "the answer, paths, or check differ from the job in the plan"
            );
            match source {
                job::Source::Github(seconds) => ensure!(
                    job.run == offered.run && seconds.is_some(),
                    "the GitHub run needs the planned command and its time"
                ),
                job::Source::Known(signer) => ensure!(
                    job.signers.get(&signer.name) == Some(&signer.key),
                    "the machine that signed the answer is missing from the plan"
                ),
                job::Source::Other => ensure!(job.elsewhere, "the plan needs a signed answer"),
                job::Source::Tdx(proof) => ensure!(
                    !plan.guest
                        && !job.rehearsal
                        && change.files == 1
                        && Some(proof.platform) == job.platform
                        && proof.valid(options.run.run_id, options.run.attempt)
                        && proof.fits(offered, &sha256(&job.run)),
                    "the TDX command, evidence, or check differs from the policy"
                ),
            };
            Means::Job {
                job: job.job,
                machine: job.machine,
                cloud: options.base_exit.map(|base_exit| Cloud {
                    requested_sha256: sha256(&job.run),
                    base_exit,
                }),
                rehearsal: job.rehearsal,
                spent,
            }
        }
    };
    let record = Record {
        repository: plan.repository,
        base: plan.base,
        change,
        task: plan.task,
        means,
        tests: Tests {
            environment: Some(plan.policy.environment.digest()?),
            command: plan.policy.environment.test,
            image: plan.policy.environment.image,
            passed: options.passed,
        },
        guest: plan.guest,
        run: options.run,
    };
    std::fs::write(options.files.join("change.txt"), text)?;
    std::fs::write(
        options.files.join("record.json"),
        serde_json::to_string_pretty(&record)?,
    )?;
    Ok(())
}

/// The line about a pull request in its status and in a comment, from which the board reads it back.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Summary {
    /// The weakest evidence of a commit that has some.
    pub evidence: Evidence,
    /// How many commits have evidence, and how many need it, if not all do.
    pub share: Option<(usize, usize)>,
    pub models: Vec<String>,
    pub tokens: u64,
    pub passed: bool,
}

impl fmt::Display for Summary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // GitHub allows 140 characters in all. The line also starts a comment, where the name of a model must not be markup.
        let plain = |c: char| c.is_ascii_alphanumeric() || " +-._/:".contains(c);
        let models = self.models.join(" + ");
        let models = models.chars().map(|c| if plain(c) { c } else { '?' });
        let models: String = models.take(70).collect();
        let tests = if self.passed { "passed" } else { "failed" };
        f.write_str(self.evidence.name())?;
        if let Some((known, total)) = self.share {
            write!(f, " for {known} of {total} commits")?;
        }
        write!(f, ": {models}, {} tokens, tests {tests}", self.tokens)
    }
}

impl FromStr for Summary {
    type Err = anyhow::Error;

    fn from_str(text: &str) -> Result<Self> {
        let (start, rest) = text.split_once(": ").context("no evidence")?;
        let (evidence, share) = start.split_once(" for ").unwrap_or((start, ""));
        let share = share.strip_suffix(" commits").and_then(|share| {
            let (known, total) = share.split_once(" of ")?;
            Some((known.parse().ok()?, total.parse().ok()?))
        });
        let (rest, tests) = rest.rsplit_once(" tokens, tests ").context("no tests")?;
        let (models, tokens) = rest.rsplit_once(", ").context("no tokens")?;
        let known = [Evidence::Recorded, Evidence::Attested];
        let evidence = known.into_iter().find(|known| known.name() == evidence);
        ensure!(matches!(tests, "passed" | "failed"), "unknown test result");
        Ok(Self {
            evidence: evidence.context("unknown evidence")?,
            share,
            models: models.split(" + ").map(str::to_owned).collect(),
            tokens: tokens.parse()?,
            passed: tests == "passed",
        })
    }
}

/// The start of a line in the comment that lists the runs. People do not see it.
pub const RUNS: &str = "<!-- donagent runs ";

/// A run behind a pull request, which can be behind others too. Each attempt of a run pays for its own tokens.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Source {
    pub run: u64,
    pub attempt: u64,
    pub evidence: Evidence,
    pub tokens: u64,
    /// The repository of the run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
    /// The job, if a machine did the work instead of an agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    /// The time that a machine of GitHub computed for the job.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<u64>,
    /// The person who started the run, if a workflow opened the pull request for them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
}

/// Reads the runs back from a comment.
pub fn sources(comment: &str) -> Vec<Source> {
    let list = |line: &'_ str| {
        let list = line.strip_prefix(RUNS)?.strip_suffix(" -->")?;
        serde_json::from_str(list).ok()
    };
    comment.lines().find_map(list).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{job::tests::offering, verify::tests::record};
    use serde_json::{Value, json};

    #[test]
    fn a_new_record_checks_the_actual_machine_against_the_plan() {
        let sample: Record = serde_json::from_value(record()).unwrap();
        let signed = json!({"signer": {"name": "lab", "key": offering().machines["lab"].key}});
        let branch = Some("found");
        let timed = json!({"seconds": 0});
        let other = json!({});
        let model = record()["use"].clone();
        let save = |answer, elsewhere, actor, ledger: &Value| -> Result<Record> {
            let mut policy = offering();
            policy.jobs.get_mut("search").unwrap().elsewhere = elsewhere;
            let planned = job::plan(&mut policy, "search", answer, 3, None)?;
            let plan = Plan {
                repository: sample.repository.clone(),
                fork: "someone/sample".into(),
                way: gate::Way::Send,
                base: sample.base.clone(),
                task: sample.task.clone(),
                title: "Find an answer".into(),
                branch: None,
                means: gate::Means::Job(planned),
                policy,
                guest: false,
                tested: false,
            };
            let home = tempfile::tempdir()?;
            let path = |name: &str| home.path().join(name);
            std::fs::write(path("plan.json"), serde_json::to_vec(&plan)?)?;
            std::fs::write(path("change.json"), serde_json::to_vec(&sample.change)?)?;
            std::fs::write(path("ledger.json"), ledger.to_string())?;
            run(Options {
                files: home.path().into(),
                passed: true,
                base_exit: None,
                run: Run {
                    actor_id: actor,
                    ..sample.run.clone()
                },
            })?;
            read(&path("record.json"))
        };
        for (answer, elsewhere, actor, ledger, reason) in [
            (None, false, 3, &timed, ""),
            (None, false, 3, &other, "its time"),
            (branch, true, 3, &other, ""),
            (branch, false, 3, &other, "unknown machines"),
            (branch, false, 3, &signed, ""),
            (branch, true, 4, &signed, "machine lab"),
            (branch, true, 3, &timed, "counts time"),
            (branch, true, 3, &model, "cannot use"),
        ] {
            let result = save(answer, elsewhere, actor, ledger);
            if reason.is_empty() {
                let record = serde_json::to_value(result.unwrap()).unwrap();
                for (field, value) in ledger.as_object().unwrap() {
                    assert_eq!(record[field], *value);
                }
                assert_eq!(record["tests"]["command"], "sh check.sh");
            } else {
                let error = result.unwrap_err().to_string();
                assert!(error.contains(reason), "{error}");
            }
        }
    }

    #[test]
    fn a_summary_reads_back() {
        let mut summary = Summary {
            evidence: Evidence::Attested,
            share: None,
            models: vec!["openai/gpt-5.5-codex".into(), "gemini-4-neon".into()],
            tokens: 1_234_567,
            passed: true,
        };
        let text = summary.to_string();
        assert_eq!(
            text,
            "attested: openai/gpt-5.5-codex + gemini-4-neon, 1234567 tokens, tests passed"
        );
        assert_eq!(text.parse::<Summary>().unwrap(), summary);
        summary.share = Some((1, 3));
        let text = summary.to_string();
        assert!(text.starts_with("attested for 1 of 3 commits: openai/"));
        assert_eq!(text.parse::<Summary>().unwrap(), summary);
        summary.models = vec!["[a](//b) <!-- @c".into()];
        assert!(summary.to_string().contains(": ?a??//b? ??-- ?c, "));
        for text in [
            "no agent record",
            "reported: m, 1 tokens, tests passed",
            "attested: m, many tokens, tests passed",
            "attested: m, 1 tokens, tests skipped",
        ] {
            assert!(text.parse::<Summary>().is_err(), "{text}");
        }
    }

    #[test]
    fn a_long_summary_fits_on_github() {
        let summary = Summary {
            evidence: Evidence::Recorded,
            share: Some((99, 100)),
            models: vec!["m".repeat(100); 5],
            tokens: 1_000_000_000_000,
            passed: false,
        };
        assert!(summary.to_string().chars().count() <= 140);
    }
}
