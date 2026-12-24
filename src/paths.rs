//! Matches paths with the patterns of a policy: those that are closed to agents, and those of tests.
use std::{
    io::{Read as _, Write as _},
    path::PathBuf,
};

use anyhow::Result;

use crate::policy::Policy;

/// Paths that decide what runs or what reviewers see. No policy can open them to agents.
const PROTECTED: [&str; 4] = [".github/", ".gitattributes", ".gitmodules", ".git/"];

#[derive(clap::Args)]
pub struct Tests {
    #[arg(long)]
    policy: PathBuf,
}

/// Prints those paths of standard input that the policy counts as tests. Each path ends with a zero byte, as Git prints them.
pub fn tests(options: &Tests) -> Result<()> {
    let policy = Policy::read(&options.policy)?;
    let mut paths = Vec::new();
    std::io::stdin().read_to_end(&mut paths)?;
    let mut output = std::io::stdout().lock();
    for path in paths.split_inclusive(|&byte| byte == 0) {
        let name = String::from_utf8_lossy(path);
        if tested(&policy.tests, name.trim_end_matches('\0')) {
            output.write_all(path)?;
        }
    }
    Ok(())
}

/// Whether a path is closed to agents.
pub fn denied(deny: &[String], path: &str) -> bool {
    let mut known = PROTECTED.into_iter().chain(deny.iter().map(String::as_str));
    known.any(|pattern| covers(pattern, path))
}

/// Whether a path belongs to the tests of the project.
pub fn tested(tests: &[String], path: &str) -> bool {
    tests.iter().any(|pattern| covers(pattern, path))
}

/// As in a `.gitignore`, a pattern covers all that is in a directory, a slash at its end means only a directory, one with no other slash matches at any depth, and a star stands for any text in a name. Case does not matter, as it does not on many machines.
fn covers(pattern: &str, path: &str) -> bool {
    let (pattern, path) = (pattern.to_lowercase(), path.to_lowercase());
    let anchored = pattern.trim_end_matches('/').contains('/');
    let names: Vec<_> = pattern.trim_matches('/').split('/').collect();
    let path: Vec<_> = path.split('/').collect();
    let least = names.len() + usize::from(pattern.ends_with('/'));
    path.windows(names.len())
        .enumerate()
        .take(if anchored { 1 } else { path.len() })
        .any(|(start, part)| {
            path.len() - start >= least
                && names
                    .iter()
                    .zip(part)
                    .all(|(name, part)| fits(name, part).is_some())
        })
}

/// Compares one name with a pattern. Each star takes as little as it can, which is enough to find a match if there is one.
fn fits(pattern: &str, name: &str) -> Option<()> {
    let Some((start, rest)) = pattern.split_once('*') else {
        return (pattern == name).then_some(());
    };
    let (middle, end) = rest.rsplit_once('*').unwrap_or(("", rest));
    let mut left = name.strip_prefix(start)?.strip_suffix(end)?;
    for part in middle.split('*') {
        (_, left) = left.split_once(part)?;
    }
    Some(())
}

#[cfg(test)]
mod checks {
    use super::*;
    use crate::policy::tests::policy;

    #[test]
    fn closed_paths_match_their_patterns() {
        let policy = policy();
        for (path, expected) in [
            (".github/workflows/ci.yml", true),
            ("docs/.gitattributes", true),
            ("scripts/build", true),
            ("sub/AGENTS.md", true),
            ("src/main.rs", true),
            ("src/lib.rs", false),
            ("sub/scripts/build", true),
            ("sub/scripts", false),
            ("AGENTS.md/x", true),
            ("agents.MD", true),
            (".GitHub/x", true),
            ("my-scripts/build", false),
            ("lib/src/main.rs", false),
            ("src/main.rs.bak", false),
        ] {
            assert_eq!(denied(&policy.deny, path), expected, "{path}");
        }
        let root = ["/scripts/".to_owned()];
        assert!(denied(&root, "scripts/build") && !denied(&root, "sub/scripts/build"));
    }

    #[test]
    fn a_star_stands_for_text_in_one_name() {
        for (pattern, path, expected) in [
            ("*.test.ts", "src/a.test.ts", true),
            ("*.test.ts", "src/a.ts", false),
            ("test_*.py", "lib/test_a.py", true),
            ("test_*.py", "lib/test_a/b.py", false),
            ("src/*/tests/", "src/a/tests/b.rs", true),
            ("src/*/tests/", "src/a/b/tests/c.rs", false),
            ("a*b*c", "a-b-b-c", true),
            ("a*b*c", "a-c-b", false),
            ("ab*ba", "aba", false),
            ("*", "a/b", true),
            ("", "a", false),
            ("/", "a/b", false),
        ] {
            let found = tested(&[pattern.to_owned()], path);
            assert_eq!(found, expected, "{pattern} {path}");
        }
    }
}
