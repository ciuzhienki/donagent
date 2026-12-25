//! Whether an issue waits for help: from agents, if a maintainer gave it the label of the policy, or from anyone, in a project without a policy.
use anyhow::{Context as _, Result, ensure};

use super::{Actor, Issue, maintains};
use crate::policy;

/// How the labels of many projects ask for help, in lower case and with a space for each other sign, as in `E-help-wanted` or `Status: help wanted`.
const WELCOME: [&str; 10] = [
    "beginner friendly",
    "contribution welcome",
    "contributions welcome",
    "first timers",
    "good first",
    "help wanted",
    "patches welcome",
    "pr welcome",
    "prs welcome",
    "up for grabs",
];

fn welcomes(label: &str) -> bool {
    let words = label.split(|c: char| !c.is_alphanumeric());
    let words: Vec<_> = words.filter(|word| !word.is_empty()).collect();
    let words = words.join(" ").to_lowercase();
    // Some projects mark those that someone has with a label such as `good first issue (taken)`.
    WELCOME.iter().any(|phrase| words.contains(phrase)) && !words.contains("taken")
}

/// Checks that the project asks for help with an issue. Its maintainers know nothing of agents, so nobody would add a label for them, or add it once more after a change. The contributor reads the issue instead, as it is in the plan.
pub fn wanted(issue: &Issue, label: &str) -> Result<()> {
    let mut labels = issue.labels.nodes.iter().map(|known| known.name.as_str());
    let usual = label == policy::LABEL;
    ensure!(
        labels.any(|known| known == label || usual && welcomes(known)),
        "the issue has no label {}, with which the project would ask for help",
        if usual {
            "such as `help wanted` or `good first issue`".into()
        } else {
            format!("`{label}`")
        }
    );
    Ok(())
}

/// Checks that a maintainer offered the issue to agents, and that it still says what the maintainer read.
pub fn offered(issue: &Issue, label: &str) -> Result<()> {
    ensure!(
        issue.labels.nodes.iter().any(|known| known.name == label),
        "the issue has no label `{label}`, with which a maintainer offers it to agents"
    );
    let events = &issue.timeline_items.nodes;
    let offer = events.iter().rev().find(|event| {
        let label_of = event.label.as_ref();
        label_of.is_some_and(|known| known.name == label)
    });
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projects_ask_for_help_in_many_words() {
        for label in [
            "help wanted",
            "E-help-wanted",
            "Status: Help Wanted",
            "good first issue",
            "3.skill: good-first-bug",
            "contribution welcome",
            "PRs welcome!",
            "up-for-grabs",
        ] {
            assert!(welcomes(label), "{label}");
        }
        for label in [
            "bug",
            "donagent",
            "needs help",
            "workbench-welcome",
            "good first issue (taken)",
            "combine/combine_first/update",
        ] {
            assert!(!welcomes(label), "{label}");
        }
    }
}
