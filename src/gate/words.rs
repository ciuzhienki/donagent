//! The texts that a plan gives to the agent and to the contributor.
use std::fmt::Write as _;

use anyhow::Result;

use super::{Kind, Means, Plan, Way};
use crate::{provider::Provider, text};

const PROMPT: &str = include_str!("../../agents/prompt.md");

/// What the agent reads: the rules, and then the work.
pub fn prompt(plan: &Plan, text: &str) -> String {
    let number = plan.task.number;
    let (work, source) = match plan.task.kind {
        Kind::Issue if plan.guest => (format!("issue {number}"), "The issue follows."),
        Kind::Issue => (
            format!("issue {number}"),
            "The issue follows. A maintainer has read it, but someone else may have written it.",
        ),
        Kind::Pull => (
            format!("pull request {number}"),
            "The pull request follows, with the feedback that still needs an answer. The files already hold its changes. Answer each point of the feedback, and do not start over.",
        ),
    };
    let list = |start: &[&str], patterns: &[String]| {
        let more = patterns.iter().map(String::as_str);
        let all: Vec<_> = start.iter().copied().chain(more).collect();
        all.join("`, `")
    };
    let tokens = match &plan.means {
        Means::Agent(lent) => lent.limits.tokens,
        Means::Job(_) => 0,
    };
    let passed = if plan.tested {
        " It passed on these files before you started."
    } else {
        ""
    };
    let head = PROMPT
        .replace("{tokens}", &tokens.to_string())
        .replace("{minutes}", &plan.policy.limits.minutes.to_string())
        .replace("{repository}", &plan.repository.name)
        .replace("{open}", &list(&[], &plan.policy.allow))
        .replace("{closed}", &list(&[".github/"], &plan.policy.deny))
        .replace("{files}", &plan.policy.limits.files.to_string())
        .replace("{lines}", &plan.policy.limits.lines.to_string())
        .replace("{test}", &plan.policy.environment.test)
        .replace("{passed}", passed)
        .replace("{work}", &work)
        .replace("{source}", source);
    format!("{head}\n# {}\n\n{text}\n", plan.title)
}

/// Tells the contributor what a run will do, before the key is used.
pub fn summary(plan: &Plan, rivals: &[u64], skipped: &[(u64, String)]) -> Result<String> {
    let mut text = String::new();
    writeln!(text, "## Planned run\n\n| Item | Value |\n| --- | --- |")?;
    let (name, number) = (&plan.repository.name, plan.task.number);
    // GitHub leads from here to the pull request, if it is one.
    let link = |number| format!("[{name}#{number}](https://github.com/{name}/issues/{number})");
    let item = match plan.task.kind {
        Kind::Issue => "Issue",
        Kind::Pull => "Pull request",
    };
    let mut rows = vec![(item, link(number))];
    if !rivals.is_empty() {
        let all: Vec<_> = rivals.iter().copied().map(link).collect();
        let more = "so look at that first";
        rows.push((
            "Open for it already",
            format!("{}, {more}", all.join(" and ")),
        ));
    }
    match &plan.means {
        Means::Agent(lent) => {
            let host = lent.provider.base().trim_start_matches("https://");
            rows.extend([
                (
                    "Agent",
                    format!("{:?} {}", lent.agent, lent.release.version),
                ),
                ("Provider", host.to_owned()),
                ("Model", format!("{} ({:?})", lent.model, lent.effort)),
                ("Most tokens", lent.limits.tokens.to_string()),
                ("Most requests", lent.limits.requests.to_string()),
            ]);
            if lent.provider == Provider::Subscription {
                let left = format!("{} percent or more", lent.keep);
                rows.push(("Left of each limit of your plan", left));
            }
        }
        Means::Job(job) => rows.extend([
            ("Job", job.job.clone()),
            ("Computed on", job.machine.name().to_owned()),
            ("Paths", job.paths.join(", ")),
        ]),
    }
    rows.push(("Most minutes", plan.policy.limits.minutes.to_string()));
    let how = match plan.way {
        Way::Push => format!("a branch in {}, from which you open it", plan.fork),
        Way::Send => "opened by you, with a script on your machine".into(),
        Way::Submit => "opened by the project, once you ask for it in a comment".into(),
    };
    rows.push(("Pull request", how));
    if plan.guest {
        rows.push(("Rules", "not from the project, which has none".to_owned()));
    }
    for (item, value) in rows {
        writeln!(text, "| {item} | {value} |")?;
    }
    if !skipped.is_empty() {
        writeln!(text, "\n## Skipped\n")?;
    }
    for (number, reason) in skipped {
        writeln!(text, "- {name}#{number}: {reason}")?;
    }
    let (about, shown) = match &plan.means {
        // The page of the issue may say something else by now.
        Means::Agent(lent) => (
            "The agent gets this text, whatever the page says later.",
            lent.prompt.clone(),
        ),
        Means::Job(job) => {
            let check = &plan.policy.environment.test;
            let command = match &job.answer {
                Some(branch) => format!("the answer comes from the branch {branch}"),
                None => job.run.clone(),
            };
            (
                "The first line gives the answer, and the rest checks it on a clean machine.",
                format!("{command}\n{check}"),
            )
        }
    };
    writeln!(text, "\n## Task\n\n{about}\n\n{}", text::fenced(&shown))?;
    Ok(text)
}
