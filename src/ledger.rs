//! The budget of one run. Each request reserves the most that it can use, so that parallel requests cannot pass the limit together.
use std::{
    path::{Path, PathBuf},
    time::Instant,
};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::{meter::Usage, provider::Provider};

/// Below this many output tokens, a reply is of no use to an agent.
const LEAST_OUTPUT: u64 = 256;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Limits {
    pub tokens: u64,
    pub requests: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Report {
    pub provider: Provider,
    pub host: String,
    /// A test server answered, so this use never counts as a contribution.
    pub simulated: bool,
    /// The setting enforced on requests by the proxy. Earlier workflows only recorded the launch option.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent_effort: Option<crate::gate::Effort>,
    pub limits: Limits,
    /// Tokens charged against the limit.
    pub tokens: u64,
    pub requests: u64,
    /// Requests that Donagent turned away.
    pub refused: u64,
    /// Requests that the provider answered with an error.
    pub failed: u64,
    /// Requests whose reply had no totals, each charged for all it had reserved.
    pub unmetered: u64,
    pub models: Vec<ModelUse>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct ModelUse {
    pub requested: String,
    /// The model that the provider says answered.
    pub served: String,
    pub requests: u64,
    #[serde(flatten)]
    pub usage: Usage,
}

/// The tokens held for a request until its reply tells the real use.
#[derive(Debug, PartialEq)]
pub struct Hold {
    input: u64,
    pub output: u64,
}

#[derive(Debug)]
pub enum Outcome {
    Used { served: String, usage: Usage },
    Unmetered,
    Failed,
}

pub struct Ledger {
    path: PathBuf,
    /// The file that tells the agent what is left, so that it can finish in time.
    left: PathBuf,
    start: Instant,
    /// After these, the container of the agent ends.
    minutes: u64,
    report: Report,
    held: u64,
    open: u64,
    /// The tokens of the last request, which the next one repeats.
    last: u64,
    /// Why there may be no more requests, whatever is left of the limits.
    closed: Option<String>,
}

impl Ledger {
    pub fn create(path: &Path, left: &Path, minutes: u64, report: Report) -> Result<Self> {
        let ledger = Self {
            path: path.to_owned(),
            left: left.to_owned(),
            start: Instant::now(),
            minutes,
            report,
            held: 0,
            open: 0,
            last: 0,
            closed: None,
        };
        ledger.save()?;
        Ok(ledger)
    }

    /// Counts a request, or says that there may be no more.
    pub fn count(&mut self) -> Result<(), String> {
        if let Some(reason) = &self.closed {
            return Err(reason.clone());
        }
        let limit = self.report.limits.requests;
        if self.report.requests >= limit {
            return Err(format!("the limit of {limit} requests is reached"));
        }
        self.report.requests += 1;
        self.save().map_err(|error| format!("{error:#}"))
    }

    /// Holds tokens for a request, or says why there are too few. The hold may allow less output than wanted.
    pub fn reserve(&mut self, input: u64, output: u64) -> Result<Hold, String> {
        let tokens = self.report.limits.tokens;
        let left = tokens
            .saturating_sub(self.report.tokens)
            .saturating_sub(self.held);
        let room = left.saturating_sub(input);
        if room < LEAST_OUTPUT {
            return Err(format!(
                "this request may use {input} tokens or more, and {left} are left of the limit of {tokens}"
            ));
        }
        let hold = Hold {
            input,
            output: output.min(room),
        };
        self.count()?;
        self.held += hold.input + hold.output;
        self.open += 1;
        self.save().map_err(|error| format!("{error:#}"))?;
        Ok(hold)
    }

    pub fn settle(&mut self, hold: Hold, requested: &str, outcome: Outcome) -> Result<()> {
        let reserved = hold.input + hold.output;
        self.held = self.held.saturating_sub(reserved);
        self.open = self.open.saturating_sub(1);
        match outcome {
            Outcome::Used { served, usage } => {
                self.last = usage.total();
                self.report.tokens = self.report.tokens.saturating_add(self.last);
                let known = self
                    .report
                    .models
                    .iter_mut()
                    .find(|model| model.requested == requested && model.served == served);
                if let Some(model) = known {
                    model.requests += 1;
                    model.usage.add(&usage);
                } else {
                    self.report.models.push(ModelUse {
                        requested: requested.to_owned(),
                        served,
                        requests: 1,
                        usage,
                    });
                }
            }
            Outcome::Unmetered => {
                self.report.unmetered += 1;
                self.report.tokens = self.report.tokens.saturating_add(reserved);
            }
            Outcome::Failed => self.report.failed += 1,
        }
        self.save()
    }

    /// Allows no more requests from now on. The first reason stays.
    pub fn close(&mut self, reason: String) {
        self.closed.get_or_insert(reason);
    }

    pub fn refuse(&mut self) -> Result<()> {
        self.report.refused += 1;
        self.save()
    }

    pub fn idle(&self) -> bool {
        self.open == 0
    }

    /// Charges what is still held, so the file is right even if the proxy ends here.
    fn save(&self) -> Result<()> {
        let mut report = self.report.clone();
        report.unmetered += self.open;
        report.tokens = report.tokens.saturating_add(self.held);
        replace(&self.path, &serde_json::to_vec_pretty(&report)?)?;
        self.tell()
    }

    /// Tells the agent what is left.
    pub fn tell(&self) -> Result<()> {
        let Limits { tokens, requests } = self.report.limits;
        let (minutes, spent) = (self.minutes, self.start.elapsed().as_secs().div_ceil(60));
        let mut left = format!(
            "{} of {tokens} tokens, {} of {requests} requests, and {} of {minutes} minutes are left\n",
            tokens
                .saturating_sub(self.report.tokens)
                .saturating_sub(self.held),
            requests.saturating_sub(self.report.requests),
            minutes.saturating_sub(spent)
        );
        if self.last > 0 {
            left += &format!("the last request took {} tokens\n", self.last);
        }
        replace(&self.left, left.as_bytes())
    }
}

/// Writes a file in one step, so that a reader never sees half of it.
fn replace(path: &Path, bytes: &[u8]) -> Result<()> {
    let next = path.with_extension("next");
    std::fs::write(&next, bytes)
        .and_then(|()| std::fs::rename(&next, path))
        .with_context(|| format!("cannot write {}", path.display()))
}

/// The name of an artifact that tells later runs of the same day what this run may use, or has used.
#[derive(clap::Args)]
pub struct Marker {
    /// The day in UTC, as in 20261231
    day: String,
    /// The number and the attempt of the run, and the hash of its task, as in 123-1-abcd
    run: String,
    state: State,
    tokens: u64,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum State {
    Held,
    Used,
}

impl std::fmt::Display for Marker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let state = match self.state {
            State::Held => "held",
            State::Used => "used",
        };
        let Self {
            day, run, tokens, ..
        } = self;
        write!(f, "donagent-{day}-{run}-{state}-{tokens}")
    }
}

/// What the artifacts of a run say about a day.
#[derive(Default)]
struct Spent {
    held: u64,
    used: u64,
    /// Whether the run said what it used, on this day or another one.
    ended: bool,
}

/// The tokens that the runs of a day used, by the names of their artifacts. A run counts for the day on which it ended. One that never said what it used counts with all it had held, on each day that it could have reached.
pub fn spent<'a>(names: impl Iterator<Item = &'a str>, day: &str) -> u64 {
    let mut runs = std::collections::HashMap::<&str, Spent>::new();
    for name in names {
        let parts = name
            .strip_prefix("donagent-")
            .and_then(|name| name.split_once('-'))
            .and_then(|(of, name)| Some((of, name.rsplit_once('-')?)));
        let Some((of, (rest, tokens))) = parts else {
            continue;
        };
        let (Some((run, state)), Ok(tokens)) = (rest.rsplit_once('-'), tokens.parse()) else {
            continue;
        };
        let today = if of == day { tokens } else { 0 };
        let entry = runs.entry(run).or_default();
        match state {
            "held" => entry.held = entry.held.max(today),
            "used" => {
                entry.used = entry.used.max(today);
                entry.ended = true;
            }
            _ => {}
        }
    }
    runs.values()
        .map(|run| if run.ended { run.used } else { run.held })
        .fold(0, u64::saturating_add)
}

/// Whether a run spent tokens on a task before, whose hash is in the names of the artifacts.
pub fn tried<'a>(mut names: impl Iterator<Item = &'a str>, task: &str) -> bool {
    let end = format!("-{task}-used-");
    names.any(|name| {
        name.split_once(&end)
            .is_some_and(|(_, tokens)| tokens != "0")
    })
}

#[cfg(test)]
pub mod tests {
    use std::time::Duration;

    use super::*;

    pub fn report(tokens: u64, requests: u64) -> Report {
        Report {
            provider: Provider::Gemini,
            host: "generativelanguage.googleapis.com".into(),
            simulated: false,
            sent_effort: None,
            limits: Limits { tokens, requests },
            tokens: 0,
            requests: 0,
            refused: 0,
            failed: 0,
            unmetered: 0,
            models: Vec::new(),
        }
    }

    fn used(input: u64, output: u64) -> Outcome {
        Outcome::Used {
            served: "m-1".into(),
            usage: Usage {
                input,
                output,
                ..Usage::default()
            },
        }
    }

    #[test]
    fn parallel_requests_cannot_pass_the_limit() {
        let home = tempfile::tempdir().unwrap();
        let (path, left) = (home.path().join("ledger.json"), home.path().join("left"));
        let mut ledger = Ledger::create(&path, &left, 30, report(10_000, 9)).unwrap();
        let left = || std::fs::read_to_string(&left).unwrap();
        assert_eq!(
            left(),
            "10000 of 10000 tokens, 9 of 9 requests, and 30 of 30 minutes are left\n"
        );
        let first = ledger.reserve(1000, 5000).unwrap();
        let second = ledger.reserve(1000, 5000).unwrap();
        assert_eq!((first.output, second.output), (5000, 3000));
        assert!(ledger.reserve(1, 5000).unwrap_err().contains("0 are left"));

        ledger.settle(first, "m", used(400, 100)).unwrap();
        // The agent has the first reply, and waits for the second.
        assert!(left().starts_with("5500 of 10000 tokens, 7 of 9 requests, and "));
        assert!(left().ends_with(" minutes are left\nthe last request took 500 tokens\n"));
        // Meanwhile, a command of the agent takes its time.
        ledger.start = ledger.start.checked_sub(Duration::from_secs(700)).unwrap();
        ledger.tell().unwrap();
        assert!(left().contains(" and 18 of 30 minutes are left\n"));
        assert_eq!(ledger.reserve(1000, 9000).unwrap().output, 4500);
        ledger.settle(second, "m", Outcome::Unmetered).unwrap();
        // The proxy could end here, with a request whose use nobody knows.
        assert!(!ledger.idle());
        let saved: Report = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            (saved.tokens, saved.unmetered, saved.requests),
            (10_000, 2, 3)
        );
        let model = saved.models.first().unwrap();
        assert_eq!(
            (model.served.as_str(), model.requests, model.usage.input),
            ("m-1", 1, 400)
        );
    }

    #[test]
    fn requests_are_limited_and_grouped_by_model() {
        let home = tempfile::tempdir().unwrap();
        let [path, left] = ["ledger.json", "left"].map(|name| home.path().join(name));
        let mut ledger = Ledger::create(&path, &left, 30, report(10_000, 3)).unwrap();
        for outcome in [used(1, 2), used(3, 4), Outcome::Failed] {
            let hold = ledger.reserve(10, 1000).unwrap();
            ledger.settle(hold, "m", outcome).unwrap();
        }
        assert!(ledger.idle());
        assert!(ledger.reserve(10, 1000).unwrap_err().contains("3 requests"));
        assert!(ledger.count().unwrap_err().contains("3 requests"));
        ledger.refuse().unwrap();
        let report = &ledger.report;
        assert_eq!((report.tokens, report.failed, report.refused), (10, 1, 1));
        assert_eq!(report.models.len(), 1);
        assert_eq!(report.models.first().unwrap().usage.output, 6);
    }

    #[test]
    fn the_use_of_a_day_counts_runs_that_never_finished() {
        let marker = |day: &str, run: &str, state, tokens| {
            let (day, run) = (day.to_owned(), run.to_owned());
            Marker {
                day,
                run,
                state,
                tokens,
            }
            .to_string()
        };
        let names = [
            marker("20261222", "11-1", State::Held, 500),
            marker("20261222", "11-1", State::Used, 120),
            marker("20261222", "12-1", State::Held, 700),
            marker("20261221", "10-1", State::Held, 900),
            "donagent-20261222-odd".into(),
            "donagent-20261222-13-1-held-many".into(),
            "donagent-20261222-13-1-lost-5".into(),
            "report".into(),
        ];
        assert_eq!(spent(names.iter().map(String::as_str), "20261222"), 820);
        assert_eq!(spent(std::iter::empty(), "20261222"), 0);
    }

    #[test]
    fn a_run_past_midnight_counts_where_it_ended() {
        let held = [
            "donagent-20261222-1-1-a-held-500",
            "donagent-20261223-1-1-a-held-500",
        ];
        let count = |more: &[&str], day| {
            let names = held.iter().chain(more).copied();
            spent(names, day)
        };
        for (more, first, second) in [
            // Someone stopped the machine, and nobody knows on which day.
            (&[][..], 500, 500),
            (&["donagent-20261222-1-1-a-used-90"], 90, 0),
            (&["donagent-20261223-1-1-a-used-90"], 0, 90),
            // The same task in a second run is another run.
            (&["donagent-20261223-2-1-a-used-90"], 500, 590),
        ] {
            assert_eq!(count(more, "20261222"), first, "{more:?}");
            assert_eq!(count(more, "20261223"), second, "{more:?}");
            assert_eq!(count(more, "20261224"), 0, "{more:?}");
        }
    }

    #[test]
    fn a_task_was_tried_once_a_run_paid_for_it() {
        for (name, expected) in [
            ("donagent-20261222-11-1-abcd-used-120", true),
            ("donagent-20261222-11-1-abcd-used-0", false),
            ("donagent-20261222-11-1-abcd-held-500", false),
            ("donagent-20261222-11-1-abc-used-120", false),
            ("donagent-20261222-11-1-used-120", false),
        ] {
            assert_eq!(tried([name].into_iter(), "abcd"), expected, "{name}");
        }
    }
}
