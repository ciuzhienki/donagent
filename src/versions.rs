//! The versions of Donagent whose records count. Each one knows those before it that were good, so nobody has to list them after an update.
use anyhow::{Result, ensure};

use crate::policy::{Policy, hex};

const EARLIER: &str = include_str!("versions.txt");

fn earlier() -> impl Iterator<Item = (&'static str, &'static str)> {
    let lines = EARLIER.lines().filter(|line| !line.starts_with('#'));
    lines.filter_map(|line| line.split_once(' '))
}

/// Lets a policy accept the records of the version that judges them, whose commit this is, and of those before it.
pub fn accept(policy: &mut Policy, own: &str) -> Result<()> {
    ensure!(hex(own, 40), "`--workflow` takes a full commit hash");
    let commits = earlier().map(|(commit, _)| commit);
    let commits = [own].into_iter().chain(commits);
    policy.workflows.extend(commits.map(Into::into));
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
        // A line with a mistake would be a version that silently does not count.
        let lines = EARLIER.lines().filter(|line| !line.starts_with('#'));
        assert_eq!(policy.workflows.len(), lines.count() + 1);
        assert!(earlier().count() > 0);
        for (commit, tag) in earlier() {
            assert!(hex(commit, 40), "{commit}");
            assert!(tag.starts_with("runs-") || tag.starts_with('v'), "{tag}");
        }
        assert!(accept(&mut policy, "main").is_err());
    }

    #[test]
    fn a_version_with_a_flaw_does_not_count() {
        let withdrawn = include_str!("withdrawn.txt");
        for line in withdrawn.lines().filter(|line| !line.starts_with('#')) {
            let (commit, reason) = line.split_once(' ').unwrap();
            assert!(hex(commit, 40) && !reason.ends_with('.'), "{line}");
            assert!(!earlier().any(|(good, _)| good == commit), "{line}");
        }
    }
}
