//! Matches paths with the patterns of a policy: those that are open or closed to agents, and those of tests.
use std::{
    io::{Read as _, Write as _},
    path::PathBuf,
};

use anyhow::Result;

use crate::policy::Policy;

/// Paths that decide what runs, what reviewers see, or who reviews. No policy can open them to agents.
const PROTECTED: [&str; 5] = [
    ".github/",
    ".gitattributes",
    ".gitmodules",
    ".git/",
    "CODEOWNERS",
];
/// Files that instruct agents, so whoever writes them steers the next one, and the directory whose code Gradle runs in each build.
const SPECIAL: [&str; 11] = [
    "agent.md",
    "agents.md",
    "agents.override.md",
    "claude.md",
    "claude.local.md",
    "crush.md",
    "gemini.md",
    "qwen.md",
    "skill.md",
    "warp.md",
    "buildsrc",
];
/// Files that decide what others download or run when they build a project.
const BUILD: &str = include_str!("build-files");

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

/// Whether the project closes a path to everything that a run makes.
pub fn denied(deny: &[String], path: &str) -> bool {
    let mut known = PROTECTED.into_iter().chain(deny.iter().map(String::as_str));
    known.any(|pattern| covers(pattern, path, |_| true))
}

/// Whether agents may change a path: `allow` opens it, and nothing closes it. A pattern does not open what has power over others unless it has the name of that.
pub fn open(policy: &Policy, path: &str) -> bool {
    let mut allow = policy.allow.iter();
    !denied(&policy.deny, path) && allow.any(|pattern| covers(pattern, path, |place| place.says()))
}

/// The reason why a run may not change a path, unless it may. What the policy opens is for agents, since a job has paths of its own.
pub fn refusal(policy: &Policy, path: &str, job: bool) -> Option<String> {
    let closed = denied(&policy.deny, path);
    if !closed && (job || open(policy, path)) {
        return None;
    }
    let near = !closed && policy.allow.iter().any(|pattern| reaches(pattern, path));
    let more = if near {
        " unless the policy names it"
    } else {
        ""
    };
    Some(format!("agents may not change {path}{more}"))
}

/// Whether a file has power over people or programs that do not look at it: a hidden one, or one that they build with or take instructions from.
pub fn powerful(path: &str) -> bool {
    let path = path.to_lowercase();
    let names: Vec<_> = path.split('/').collect();
    names.iter().any(|name| special(name)) || builds(&names)
}

/// Whether a pattern fits a path, which says nothing about whether it opens the path to agents.
pub fn reaches(pattern: &str, path: &str) -> bool {
    covers(pattern, path, |_| true)
}

/// Whether a path belongs to the tests of the project.
pub fn tested(tests: &[String], path: &str) -> bool {
    tests.iter().any(|pattern| covers(pattern, path, |_| true))
}

/// Where a pattern fits a path, name by name.
struct Place<'a> {
    names: &'a [&'a str],
    above: &'a [&'a str],
    fitting: &'a [&'a str],
    below: &'a [&'a str],
}

impl Place<'_> {
    /// Whether the pattern itself names each special part of the path, and the file if others build with it. All that is in a special directory goes with it.
    fn says(&self) -> bool {
        let mut pairs = self.names.iter().zip(self.fitting);
        let last = self.names.last().copied().unwrap_or_default();
        let path = [self.above, self.fitting, self.below].concat();
        let named = !builds(&path) || self.below.is_empty() && builds(self.names);
        pairs.all(|(name, part)| special(name) || !special(part))
            && !self.above.iter().any(|part| special(part))
            && (special(last) || named && !self.below.iter().any(|part| special(part)))
    }
}

/// Whether a name is easy to overlook in a change but decides what tools do: a hidden one, or one that instructs agents.
fn special(name: &str) -> bool {
    name.starts_with('.') || SPECIAL.contains(&name)
}

/// Whether others build with the file at the end of these names, which are in lower case. A pattern for such files is itself such a path.
fn builds(path: &[&str]) -> bool {
    let lines = BUILD.lines().filter(|line| !line.starts_with('#'));
    let mut known = lines.flat_map(str::split_whitespace);
    known.any(|pattern| {
        let names: Vec<_> = pattern.split('/').collect();
        let start = path.len().checked_sub(names.len());
        let end = start.and_then(|start| path.get(start..));
        end.is_some_and(|end| {
            let mut pairs = names.iter().zip(end);
            pairs.all(|(name, part)| fits(name, part).is_some())
        })
    })
}

/// As in a `.gitignore`, a pattern covers all that is in a directory, a slash at its end means only a directory, one with no other slash matches at any depth, and a star stands for any text in a name. Case does not matter, as it does not on many machines. The pattern may fit in more than one place, and one that `good` accepts is enough.
fn covers(pattern: &str, path: &str, good: impl Fn(&Place) -> bool) -> bool {
    let (pattern, path) = (pattern.to_lowercase(), path.to_lowercase());
    let anchored = pattern.trim_end_matches('/').contains('/');
    let names: Vec<_> = pattern.trim_matches('/').split('/').collect();
    let path: Vec<_> = path.split('/').collect();
    let least = names.len() + usize::from(pattern.ends_with('/'));
    path.windows(names.len())
        .enumerate()
        .take(if anchored { 1 } else { path.len() })
        .any(|(start, fitting)| {
            let mut pairs = names.iter().zip(fitting);
            let (above, rest) = path.split_at(start);
            rest.len() >= least
                && pairs.all(|(name, part)| fits(name, part).is_some())
                && good(&Place {
                    names: &names,
                    above,
                    fitting,
                    below: rest.get(names.len()..).unwrap_or_default(),
                })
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
    fn the_project_keeps_the_worker_and_its_checks_under_review() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(".github");
        let rules = Policy::read(&root.join("donagent.toml")).unwrap();
        let owners = std::fs::read_to_string(root.join("CODEOWNERS")).unwrap();
        for folder in ["agents", "scripts", "src", "tee"] {
            let file = format!("{folder}/new");
            assert!(denied(&rules.deny, &file), "{file}");
            assert!(
                owners
                    .lines()
                    .any(|line| line.starts_with(&format!("/{folder}/ @")))
            );
        }
    }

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
            ("docs/CODEOWNERS", true),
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
    fn agents_change_only_what_is_open() {
        let open = |allow: &[&str], path: &str| {
            let allow = allow.iter().map(|&pattern| pattern.into()).collect();
            super::open(&Policy { allow, ..policy() }, path)
        };
        for (path, expected) in [
            ("README.md", true),
            ("src/lib.rs", true),
            // The policy closes these, whatever is open.
            ("src/main.rs", false),
            (".github/workflows/ci.yml", false),
            // Nobody named these.
            (".npmrc", false),
            ("app/.env", false),
            (".vscode/tasks.json", false),
            ("docs/.hidden/a.md", false),
            ("CLAUDE.md", false),
            ("docs/Gemini.md", false),
            ("package.json", false),
            ("app/Dockerfile.dev", false),
            ("docs/requirements-dev.txt", false),
            ("app/vite.config.ts", false),
            ("app/config.ts", true),
            ("requirements/dev.txt", false),
            ("requirements/notes.md", true),
            ("app/buildSrc/src/A.java", false),
            ("AGENTS.override.md", false),
            // Only files have these names, and not what is in a directory.
            ("build/a.c", true),
            ("package.json/a.txt", true),
        ] {
            assert_eq!(open(&["*"], path), expected, "{path}");
        }
        for (allow, path, expected) in [
            ("src/", "src/lib.rs", true),
            ("src/", "README.md", false),
            ("src/", "lib/src/a.rs", true),
            ("/src/", "lib/src/a.rs", false),
            ("src/", "src/.cargo/config.toml", false),
            ("src/.cargo/", "src/.cargo/config.toml", true),
            // A name opens it at any depth, but not in a directory that is hidden itself.
            (".npmrc", "app/.npmrc", true),
            (".npmrc", ".yarn/.npmrc", false),
            (".config/", ".config/a/.b", true),
            (".*", ".gitignore", true),
            ("*.md", "docs/a.md", true),
            ("*.md", "GEMINI.md", false),
            ("gemini.md", "docs/GEMINI.md", true),
            ("apps/*/src/", "apps/a/src/b.ts", true),
            ("apps/*/src/", "apps/.a/src/b.ts", false),
            // The same goes for files that others build with.
            ("apps/", "apps/a/package.json", false),
            ("*.json", "package.json", false),
            ("package.json", "apps/a/package.json", true),
            ("apps/*/package.json", "apps/a/package.json", true),
            ("/package.json", "apps/a/package.json", false),
            ("requirements*.txt", "requirements-dev.txt", true),
            ("package.json/", "package.json/package.json", false),
            ("requirements/*.txt", "requirements/dev.txt", true),
            ("requirements/dev.txt", "requirements/dev.txt", true),
            ("requirements/", "requirements/dev.txt", false),
            ("*.txt", "requirements/dev.txt", false),
            ("buildSrc/", "buildSrc/src/A.java", true),
            ("buildSrc/src/", "buildSrc/src/A.java", true),
            (".config/", ".config/a/package.json", true),
            // No pattern opens what is protected or denied.
            (".github/", ".github/workflows/ci.yml", false),
            ("AGENTS.md", "AGENTS.md", false),
            ("src/main.rs", "src/main.rs", false),
        ] {
            assert_eq!(open(&[allow], path), expected, "{allow} {path}");
        }
        assert!(open(&["src/", "docs/"], "docs/a.md"));
    }

    #[test]
    fn a_reason_tells_what_would_open_a_path() {
        let policy = policy();
        for (path, reason) in [
            ("src/lib.rs", None),
            (
                "Cargo.toml",
                Some("agents may not change Cargo.toml unless the policy names it"),
            ),
            ("AGENTS.md", Some("agents may not change AGENTS.md")),
            ("src/main.rs", Some("agents may not change src/main.rs")),
        ] {
            assert_eq!(refusal(&policy, path, false).as_deref(), reason);
        }
        assert!(refusal(&policy, "Cargo.toml", true).is_none());
        assert!(refusal(&policy, "src/main.rs", true).is_some());
        let policy = Policy {
            allow: vec!["src/".into()],
            ..policy
        };
        let reason = refusal(&policy, "Cargo.toml", false).unwrap();
        assert_eq!(reason, "agents may not change Cargo.toml");
    }

    #[test]
    fn files_with_power_are_known() {
        for (path, expected) in [
            ("a/Cargo.toml", true),
            ("a/.npmrc", true),
            (".vscode/tasks.json", true),
            ("docs/AGENTS.md", true),
            ("App.csproj", true),
            ("Makefile", true),
            ("Package@swift-6.swift", true),
            ("lib/tasks/a.rake", true),
            ("api/requirements/dev.in", true),
            ("buildSrc/src/A.java", true),
            ("src/make.rs", false),
            ("src/app.service.ts", false),
            ("dev.in", false),
            ("cargo.toml/a.rs", false),
            ("README.md", false),
        ] {
            assert_eq!(powerful(path), expected, "{path}");
        }
        for name in BUILD.lines().filter(|line| !line.starts_with('#')) {
            for name in name.split_whitespace() {
                let names: Vec<_> = name.split('/').collect();
                assert!(name == name.to_lowercase() && names.len() <= 2, "{name}");
                assert!(!name.starts_with('.') && builds(&names), "{name}");
            }
        }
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
