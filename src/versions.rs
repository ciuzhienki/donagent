//! The versions of Donagent whose records count. Each one knows those before it that were good, so nobody has to list them after an update.
use std::path::Path;

use anyhow::{Context as _, Result, ensure};

use crate::policy::{Policy, hex};

const EARLIER: &str = include_str!("versions.txt");

/// The commits in a list, each with the words behind it.
fn commits(list: &str) -> impl Iterator<Item = (&str, &str)> {
    let lines = list.lines().filter(|line| !line.starts_with('#'));
    lines.map(|line| line.split_once(' ').unwrap_or((line, "")))
}

/// Lets a policy accept the records of the version that judges them, whose commit this is, and of those before it.
pub fn accept(policy: &mut Policy, own: &str) -> Result<()> {
    ensure!(hex(own, 40), "`--workflow` takes a full commit hash");
    let earlier = commits(EARLIER).map(|(commit, _)| commit);
    let good = [own].into_iter().chain(earlier);
    policy.workflows.extend(good.map(Into::into));
    Ok(())
}

/// Takes away the versions with a flaw that came to light later, whatever else accepts them.
pub fn withdraw(policy: &mut Policy, list: &Path) -> Result<()> {
    let text =
        std::fs::read_to_string(list).with_context(|| format!("cannot read {}", list.display()))?;
    let flawed = commits(&text).map(|(commit, reason)| (commit.into(), reason.into()));
    policy.withdrawn = flawed.collect();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::tests::policy;

    #[test]
    fn a_version_knows_those_before_it() {
        let mut policy = policy();
        let own = "e".repeat(40);
        accept(&mut policy, &own).unwrap();
        assert_eq!(policy.workflows.first(), Some(&own));
        assert_eq!(policy.workflows.len(), commits(EARLIER).count() + 1);
        // A line with a mistake would be a version that silently does not count.
        for (commit, tag) in commits(EARLIER) {
            assert!(hex(commit, 40), "{commit}");
            let version = tag.strip_prefix('v').expect("release tag");
            let parts = version.split('.');
            assert_eq!(parts.clone().count(), 3, "{tag}");
            for part in parts {
                assert!(
                    !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()),
                    "{tag}"
                );
            }
        }
        assert!(accept(&mut policy, "main").is_err());
    }

    #[test]
    fn no_version_is_both_good_and_withdrawn() {
        for (commit, reason) in commits(include_str!("withdrawn.txt")) {
            assert!(hex(commit, 40), "{commit}");
            // Both the page of a run and the comment of Intake repeat the reason in a sentence of theirs, and the comment cuts off long ones.
            let fits = (10..=50).contains(&reason.len());
            assert!(fits && !reason.ends_with('.'), "{reason}");
            let good = commits(EARLIER).any(|(good, _)| good == commit);
            assert!(!good, "{commit}");
        }
    }
}
