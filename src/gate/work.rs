//! Finds the work for a run: an issue that a maintainer offered to agents, or a pull request of the contributor that still needs an answer.
use std::path::PathBuf;

use anyhow::{Context as _, Result, anyhow, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::{change::sha256, policy::Policy, submit as submission, text};

mod claims;
mod feedback;
mod submit;

use feedback::{Comment, Review, Thread};

/// The most characters that an agent reads about a pull request.
const LONGEST: usize = 20_000;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Issue,
    Pull,
}

impl Kind {
    /// The word in the names of branches.
    pub fn name(self) -> &'static str {
        match self {
            Self::Issue => "issue",
            Self::Pull => "pull",
        }
    }

    pub fn words(self) -> &'static str {
        match self {
            Self::Issue => "issue",
            Self::Pull => "pull request",
        }
    }
}

/// Who looks for work, and what they prefer.
#[derive(clap::Args)]
pub struct Contributor {
    /// The number of an issue or a pull request; repeat it for more, the most wanted first. Without one, those of the contributor come first
    #[arg(long)]
    pub wanted: Vec<u64>,
    /// The number of the person who starts the run
    #[arg(long)]
    pub actor_id: u64,
    /// The number of the repository that gets the branch: the fork of the contributor, or the project itself
    #[arg(long)]
    pub own_id: u64,
    /// The branches of earlier runs there, each on a line as its last commit and its name
    #[arg(long)]
    pub branches: PathBuf,
    /// How many pull requests that earlier runs made for issues are open in the project
    #[arg(long, default_value_t = 0)]
    pub waiting: usize,
    /// The claims on issues of the project, as scripts/claims prints them
    #[arg(long)]
    pub claims: Option<PathBuf>,
    /// The time, in seconds since 1970, which tells whether a claim has ended
    #[arg(long, default_value_t = 0)]
    pub now: u64,
    /// Take work that belongs to others or is done, as a rehearsal changes nothing
    #[arg(long)]
    pub rehearse: bool,
    /// The project has no rules for agents, so the policy is that of the contributor
    #[arg(long)]
    pub guest: bool,
}

/// Work that fits, with all that a plan needs to know about it.
#[derive(Debug)]
pub struct Work {
    pub kind: Kind,
    pub number: u64,
    pub title: String,
    pub text: String,
    /// The last commit and the branch of a pull request.
    pub head: Option<(String, String)>,
    /// Whether it has the label for simple work.
    pub simple: bool,
}

impl Work {
    /// The hash of the title and the text that the agent reads.
    pub fn sha256(&self) -> String {
        sha256(format!("{}\n\n{}", self.title, self.text))
    }
}

/// An issue or a pull request, as `queries/work.graphql` asks for it.
#[derive(Deserialize)]
#[serde(tag = "__typename")]
pub enum Item {
    Issue(Box<Issue>),
    PullRequest(Box<Pull>),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Issue {
    number: u64,
    title: String,
    /// The description as people see it, without comments and other parts that GitHub does not show.
    #[serde(rename = "bodyText")]
    body: String,
    state: String,
    author: Option<Actor>,
    author_association: String,
    last_edited_at: Option<String>,
    labels: Nodes<Label>,
    assignees: Nodes<Actor>,
    /// The pull requests that say they close the issue.
    #[serde(rename = "closedByPullRequestsReferences")]
    solutions: Nodes<Solution>,
    timeline_items: Nodes<Event>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pull {
    number: u64,
    title: String,
    #[serde(rename = "bodyText")]
    body: String,
    state: String,
    author: Option<Actor>,
    head_ref_name: String,
    head_ref_oid: String,
    head_repository: Option<Place>,
    /// Whether the branch is in another repository than the project.
    is_cross_repository: Option<bool>,
    labels: Nodes<Label>,
    commits: Nodes<Step>,
    review_threads: Nodes<Thread>,
    reviews: Nodes<Review>,
    comments: Nodes<Comment>,
}

#[derive(Deserialize)]
struct Nodes<T> {
    nodes: Vec<T>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Actor {
    login: String,
    #[serde(rename = "__typename")]
    kind: String,
    database_id: Option<u64>,
}

#[derive(Deserialize)]
struct Label {
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Solution {
    number: u64,
    state: String,
    author: Option<Actor>,
    #[serde(default)]
    head_ref_name: String,
    is_cross_repository: Option<bool>,
}

/// A label, or a new title where there is no label. Times are in UTC and in one format, so they compare as text.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Event {
    created_at: String,
    actor: Option<Actor>,
    label: Option<Label>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Place {
    database_id: u64,
}

#[derive(Deserialize)]
struct Step {
    commit: Commit,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Commit {
    oid: String,
    committed_date: String,
}

fn maintains(association: &str) -> bool {
    matches!(association, "OWNER" | "MEMBER" | "COLLABORATOR")
}

/// Checks that a maintainer offered the issue to agents, and that it still says what the maintainer read.
fn offered(issue: &Issue, label: &str) -> Result<()> {
    ensure!(
        issue.labels.nodes.iter().any(|known| known.name == label),
        "the issue has no label `{label}`, with which a maintainer offers it to agents"
    );
    let events = &issue.timeline_items.nodes;
    let named = |event: &&Event| {
        event
            .label
            .as_ref()
            .is_some_and(|known| known.name == label)
    };
    let offer = events.iter().rev().find(named);
    let offer = offer.context("GitHub does not say who added the label")?;
    ensure!(
        offer
            .actor
            .as_ref()
            .is_some_and(|actor| actor.kind == "User"),
        "a program added the label, but a person has to read the issue"
    );
    // A template can add labels for anyone who opens an issue.
    let login = |actor: &Option<Actor>| actor.as_ref().map(|actor| actor.login.clone());
    ensure!(
        login(&offer.actor) != login(&issue.author) || maintains(&issue.author_association),
        "only a maintainer can offer an issue"
    );
    let renamed = events.iter().filter(|event| event.label.is_none());
    let changed = renamed
        .map(|event| &event.created_at)
        .chain(&issue.last_edited_at)
        .any(|time| *time >= offer.created_at);
    ensure!(
        !changed,
        "the issue changed after a maintainer offered it, so the label must be removed and added again"
    );
    Ok(())
}

impl Item {
    fn labels(&self) -> &[Label] {
        match self {
            Self::Issue(issue) => &issue.labels.nodes,
            Self::PullRequest(pull) => &pull.labels.nodes,
        }
    }

    fn number(&self) -> u64 {
        match self {
            Self::Issue(issue) => issue.number,
            Self::PullRequest(pull) => pull.number,
        }
    }
}

impl Contributor {
    fn is(&self, actor: &Actor) -> bool {
        actor.database_id == Some(self.actor_id)
    }

    /// Whether a pull request is the contributor's, also if the project opened it for them.
    fn owns(&self, author: Option<&Actor>, branch: &str, crossing: Option<bool>) -> bool {
        author.is_some_and(|author| {
            let program = submission::program(&author.kind, &author.login);
            let submitted = program && crossing == Some(false);
            self.is(author) || (submitted && submission::person(branch) == Some(self.actor_id))
        })
    }

    /// Orders work that nobody asked for by name: the pull requests of the contributor, then their issues and those that wait for them, and then others. These have an order of their own for each person, so that two seldom start on the same one.
    fn rank(&self, item: &Item) -> (u8, String) {
        let number = item.number();
        match item {
            Item::PullRequest(_) => (0, format!("{number:020}")),
            Item::Issue(issue)
                if issue
                    .author
                    .iter()
                    .chain(&issue.assignees.nodes)
                    .any(|actor| self.is(actor)) =>
            {
                (1, format!("{number:020}"))
            }
            Item::Issue(_) => (2, sha256(format!("{} {number}", self.actor_id))),
        }
    }

    /// Refuses work for which an earlier run left a change that nobody has looked at.
    fn first(&self, name: &str, used: impl Fn(&str) -> bool) -> Result<()> {
        let branches = std::fs::read_to_string(&self.branches)?;
        let start = format!("donagent/{name}-");
        let mut branches = branches.lines().filter_map(|line| line.split_once(' '));
        if let Some((_, branch)) =
            branches.find(|(commit, branch)| branch.starts_with(&start) && !used(commit))
        {
            bail!(
                "the branch {branch} has the change of an earlier run, so use it or delete the branch first"
            );
        }
        Ok(())
    }

    /// Says why no run may start on another issue, if the reviewers have enough to read from this contributor.
    fn full(&self, policy: &Policy) -> Option<String> {
        let most = policy.limits.pulls?;
        (self.waiting >= most && !self.rehearse).then(|| {
            format!(
                "you have {} open pull requests from agents here, and new issues wait while there are {most} or more, so go on with one of those or wait for a review",
                self.waiting
            )
        })
    }

    /// Checks an issue. Someone else may have a pull request for it, which only keeps those from it who neither named nor claimed it.
    fn issue(&self, issue: &Issue, label: &str, claimed: bool) -> Result<Work> {
        ensure!(issue.state == "OPEN", "the issue is not open");
        let wrote = issue.author.as_ref().is_some_and(|actor| self.is(actor));
        // Where nobody offers issues to agents, people can still send theirs to work on what they wrote.
        if !(self.guest && wrote) {
            offered(issue, label)?;
        }
        let problems = text::problems(&issue.title, &issue.body, false);
        ensure!(problems.is_empty(), "in the issue, {}", problems.join("; "));
        if !self.rehearse {
            let assignees = &issue.assignees.nodes;
            let assigned = assignees.iter().any(|actor| self.is(actor));
            ensure!(
                assignees.is_empty() || assigned,
                "the issue is assigned to someone else"
            );
            ensure!(
                !self.guest || wrote || assigned || !self.wanted.is_empty(),
                "the project has no rules for agents, so only its number can pick this issue"
            );
            let open = issue.solutions.nodes.iter();
            for pull in open.filter(|pull| pull.state == "OPEN") {
                let own = self.owns(
                    pull.author.as_ref(),
                    &pull.head_ref_name,
                    pull.is_cross_repository,
                );
                ensure!(
                    !own,
                    "your pull request {} is open for it, so go on with that one",
                    pull.number
                );
                ensure!(
                    claimed || !self.wanted.is_empty(),
                    "pull request {} is open for it",
                    pull.number
                );
            }
            self.first(&format!("issue-{}", issue.number), |_| false)?;
        }
        Ok(Work {
            kind: Kind::Issue,
            number: issue.number,
            title: issue.title.clone(),
            text: issue.body.clone(),
            head: None,
            simple: false,
        })
    }

    /// Checks that the change of a run can go to a pull request.
    fn goes_on(&self, pull: &Pull) -> Result<()> {
        ensure!(pull.state == "OPEN", "the pull request is not open");
        let place = pull.head_repository.as_ref().map(|place| place.database_id);
        ensure!(
            place == Some(self.own_id),
            "its branch is not in the repository that gets the change, so enter that repository as the project"
        );
        let (author, crossing) = (pull.author.as_ref(), pull.is_cross_repository);
        ensure!(
            self.rehearse || self.owns(author, &pull.head_ref_name, crossing),
            "only its author can let an agent go on with a pull request"
        );
        Ok(())
    }

    fn pull(&self, pull: &Pull) -> Result<Work> {
        self.goes_on(pull)?;
        let remarks = pull.remarks();
        if !self.rehearse {
            ensure!(
                remarks
                    .iter()
                    .any(|remark| remark.asks || !self.wanted.is_empty()),
                "no open thread and no comment since its last commit asks for a change"
            );
            let commits = &pull.commits.nodes;
            self.first(&format!("pull-{}", pull.number), |tip| {
                commits.iter().any(|step| step.commit.oid == tip)
            })?;
        }
        let body: String = text::clean(&pull.body).chars().take(4000).collect();
        let remarks: Vec<_> = remarks.into_iter().map(|remark| remark.text).collect();
        // The commit tells this task from the same feedback on later files.
        let mut text = format!(
            "{body}\n\n# Feedback at commit {}\n\n{}",
            pull.head_ref_oid,
            remarks.join("\n")
        );
        if let Some((end, _)) = text.char_indices().nth(LONGEST) {
            text.truncate(end);
            text.push_str("\n\nThe rest is too long for this run.");
        }
        Ok(Work {
            kind: Kind::Pull,
            number: pull.number,
            title: text::clean(&pull.title),
            text,
            head: Some((pull.head_ref_oid.clone(), pull.head_ref_name.clone())),
            simple: false,
        })
    }

    /// Picks the first work that fits, and tells why others before it do not. Work that a run already tried in vain is left alone until it changes or someone names it.
    pub fn choose(
        &self,
        items: &[Item],
        policy: &Policy,
        model: &str,
        tried: impl Fn(&str) -> bool,
    ) -> Result<(Work, Vec<(u64, String)>)> {
        let full = self.full(policy);
        let mut order = self.wanted.clone();
        if order.is_empty() {
            let mut ranked: Vec<_> = items
                .iter()
                .filter(|item| full.is_none() || matches!(item, Item::PullRequest(_)))
                .map(|item| (self.rank(item), item.number()))
                .collect();
            ranked.sort_unstable();
            order.extend(ranked.into_iter().map(|(_, number)| number));
        }
        order.dedup();
        let mut skipped = Vec::new();
        for number in order {
            let item = items.iter().find(|item| item.number() == number);
            let work = match item {
                Some(Item::Issue(issue)) => match &full {
                    Some(reason) => Err(anyhow!("{reason}")),
                    None => self
                        .claimed(issue, policy)
                        .and_then(|claimed| self.issue(issue, &policy.label, claimed)),
                },
                Some(Item::PullRequest(pull)) => self.pull(pull),
                None => Err(anyhow!("GitHub shows no such issue or pull request")),
            };
            let easy = |label: &str| {
                let labels = item.map(Item::labels).unwrap_or_default();
                labels.iter().any(|known| known.name == label)
            };
            let simple = policy.simple.as_ref();
            let work = work.map(|work| Work {
                simple: simple.is_some_and(|simple| easy(&simple.label)),
                ..work
            });
            let reason = match work {
                Ok(work) if !policy.allows_model(model, work.simple) => format!(
                    "{model} may only do simple work here, which has the label `{}`",
                    simple.map_or("", |simple| &simple.label)
                ),
                Ok(work) if self.wanted.is_empty() && tried(&work.sha256()) => {
                    "a run of yours worked on it before, and it has not changed since, so name its number to try again".into()
                }
                Ok(work) => return Ok((work, skipped)),
                Err(reason) => format!("{reason:#}"),
            };
            skipped.push((number, reason));
        }
        let reasons = skipped
            .iter()
            .map(|(number, reason)| format!("\n- {number}: {reason}"))
            .chain(
                full.filter(|_| self.wanted.is_empty())
                    .map(|reason| format!("\n- issues: {reason}")),
            );
        bail!(
            "no work is ready for a run{}",
            reasons.collect::<Vec<_>>().concat()
        )
    }
}

#[cfg(test)]
mod tests;
