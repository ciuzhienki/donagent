//! Turns the files that an agent left into a change, and checks it against the policy. The files are hostile, so Git reads them with a repository and settings that the agent never saw.
use std::{
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context as _, Result, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::{
    change::sha256,
    gate::{Means, Plan},
    job,
    paths::denied,
    policy::Policy,
    text,
};

#[derive(clap::Args)]
pub struct Options {
    #[arg(long)]
    plan: PathBuf,
    /// A repository with the base commit, which the agent could not reach
    #[arg(long)]
    git: PathBuf,
    /// The files that the agent left
    #[arg(long)]
    files: PathBuf,
    /// The last message of the agent
    #[arg(long)]
    answer: PathBuf,
    /// The directory for change.patch, change.json, and answer.md
    #[arg(long)]
    output: PathBuf,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Change {
    /// The hash that Git gives to all files after the change.
    pub tree: String,
    /// The SHA-256 hash of the patch.
    pub patch: String,
    pub files: usize,
    pub lines: u64,
}

/// The most bytes in one file, since a few long lines could be of any size.
const LARGEST_FILE: u64 = 1024 * 1024;

/// The most characters for the words of the agent in the link that opens the pull request. GitHub refuses links of about 7000, and the check of a description more than 4000 without the encoding.
const LINK: usize = 3600;

struct Git<'a> {
    directory: &'a Path,
    files: &'a Path,
    index: PathBuf,
    /// The commit whose attributes count, since those of the agent could be in a file that Git ignores.
    base: &'a str,
}

impl Git<'_> {
    fn run(&self, arguments: &[&str]) -> Result<Vec<u8>> {
        let output = Command::new("git")
            .args([
                "-c",
                "core.hooksPath=/dev/null",
                "-c",
                "core.fsmonitor=false",
            ])
            .args([
                "-c",
                "core.attributesFile=/dev/null",
                "-c",
                "core.excludesFile=/dev/null",
            ])
            .args(["-c", "core.autocrlf=false", "-c", "core.quotePath=true"])
            .args(arguments)
            .env_clear()
            .envs(std::env::var_os("PATH").map(|path| ("PATH", path)))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_ATTR_NOSYSTEM", "1")
            .env("GIT_ATTR_SOURCE", self.base)
            .env("GIT_DIR", self.directory)
            .env("GIT_WORK_TREE", self.files)
            .env("GIT_INDEX_FILE", &self.index)
            .current_dir(self.files)
            .output()
            .context("cannot run Git")?;
        if !output.status.success() {
            let name = arguments.first().copied().unwrap_or_default();
            let error = String::from_utf8_lossy(&output.stderr);
            bail!("git {name} failed: {}", error.trim());
        }
        Ok(output.stdout)
    }

    fn text(&self, arguments: &[&str]) -> Result<String> {
        String::from_utf8(self.run(arguments)?)
            .context("the change has a name or a line that is not UTF-8")
    }

    /// Compares two trees. Every file counts as text, whatever the attributes say.
    fn diff(&self, format: &[&str], tree: &str) -> Result<String> {
        let mut arguments = vec![
            "diff-tree",
            "-r",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
        ];
        arguments.extend(format);
        arguments.extend([self.base, tree]);
        self.text(&arguments)
    }
}

/// Checks the path, the kind, and the size of each changed file, and counts the files. A job may only change its own paths.
fn count_files(
    policy: &Policy,
    paths: Option<&[String]>,
    directory: &Path,
    raw: &str,
) -> Result<usize> {
    let mut files = 0;
    let mut fields = raw.split('\0');
    while let (Some(entry), Some(path)) = (fields.next(), fields.next()) {
        files += 1;
        let mode = entry.split(' ').nth(1).unwrap_or_default();
        ensure!(
            text::visible(path) && !path.contains('\n'),
            "a file name has hidden characters"
        );
        // Windows drops these, and then the name could be that of a closed path.
        let bare = |part: &str| !part.ends_with(['.', ' ']);
        ensure!(
            path.split('/').all(bare),
            "{path} has a name that ends in a dot or a space"
        );
        ensure!(!denied(&policy.deny, path), "agents may not change {path}");
        ensure!(
            paths.is_none_or(|paths| job::holds(paths, path)),
            "{path} is not among the paths of the job"
        );
        ensure!(
            matches!(mode, "100644" | "100755" | "000000"),
            "{path} is a link or a repository, not a file"
        );
        ensure!(
            mode == "000000" || directory.join(path).symlink_metadata()?.len() <= LARGEST_FILE,
            "{path} is larger than {LARGEST_FILE} bytes"
        );
    }
    Ok(files)
}

fn count_lines(counts: &str) -> Result<u64> {
    let mut lines: u64 = 0;
    for entry in counts.split('\0').filter(|entry| !entry.is_empty()) {
        for count in entry.split('\t').take(2) {
            lines = lines.saturating_add(count.parse().context("a file is not text")?);
        }
    }
    Ok(lines)
}

fn pack(policy: &Policy, paths: Option<&[String]>, git: &Git) -> Result<(String, Change)> {
    // A new index makes Git read every file again, whatever dates the agent gave them.
    git.run(&["read-tree", git.base])?;
    git.run(&["add", "--all", "--", "."])?;
    let tree = git.text(&["write-tree"])?.trim().to_owned();
    let raw = git.diff(&["--raw", "-z"], &tree)?;
    ensure!(!raw.is_empty(), "the run changed nothing");
    let files = count_files(policy, paths, git.files, &raw)?;
    let lines = count_lines(&git.diff(&["--numstat", "--text", "-z"], &tree)?)?;
    let limits = policy.limits;
    ensure!(
        files <= limits.files && lines <= limits.lines,
        "the change has {files} files and {lines} lines, more than the limit of {} files and {} lines",
        limits.files,
        limits.lines
    );
    let patch = git.diff(&["--patch", "--text", "--full-index"], &tree)?;
    let added = patch.lines().filter_map(|line| line.strip_prefix('+'));
    for line in added {
        ensure!(text::visible(line), "the change adds hidden characters");
        ensure!(
            !text::secret(line),
            "the change adds something like a credential"
        );
    }
    let change = Change {
        tree,
        patch: sha256(&patch),
        files,
        lines,
    };
    Ok((patch, change))
}

/// The words of the agent, fit for the description of a pull request that a person reads and opens.
pub fn answer(text: &str) -> String {
    shown(text, LINK)
}

/// The words of an agent without what GitHub would act on, and at most as many characters as fit in a link with this much room.
pub fn shown(text: &str, mut room: usize) -> String {
    let text = text.trim();
    if text.is_empty() || !text::visible(text) || text::secret(text) {
        return "The agent left no summary that can be shown.".into();
    }
    let lines: Vec<_> = text
        .lines()
        .map(|line| line.trim_start_matches(['#', ' ']))
        .collect();
    let mut safe = String::new();
    let text = lines.join("\n");
    let mut rest = text.chars().peekable();
    while let Some(c) = rest.next() {
        let number = rest.peek().is_some_and(char::is_ascii_digit);
        // On GitHub, these signs call people, and link or close issues, as in `@someone`, `#12`, and `GH-12`.
        let start = safe.len().checked_sub(2).and_then(|at| safe.get(at..));
        match c {
            '@' => safe.push_str("(at)"),
            '#' if number => safe.push_str("no. "),
            '-' if number && start.is_some_and(|start| start.eq_ignore_ascii_case("gh")) => {
                safe.push(' ');
            }
            c => safe.push(c),
        }
    }
    // Links do the same, images can tell who looks at them, and a comment hides what follows.
    let safe = safe.replace("<!--", "< !--").replace("://", ":// ");
    let fits = |c: &char| {
        let length = if c.is_ascii_alphanumeric() {
            1
        } else {
            3 * c.len_utf8()
        };
        let left = room.checked_sub(length);
        room = left.unwrap_or(0);
        left.is_some()
    };
    let short: String = safe.chars().take_while(fits).collect();
    if short.len() < safe.len() {
        short + "…"
    } else {
        safe
    }
}

pub fn run(options: &Options) -> Result<()> {
    let plan: Plan = serde_json::from_slice(&std::fs::read(&options.plan)?)?;
    let output = std::path::absolute(&options.output)?;
    let git = Git {
        directory: &std::path::absolute(&options.git)?,
        files: &std::path::absolute(&options.files)?,
        index: output.join("index"),
        base: &plan.base,
    };
    // The words come first, since they may say why there is no change.
    let words = std::fs::read(&options.answer)?;
    let words = answer(&String::from_utf8_lossy(&words));
    std::fs::write(output.join("answer.md"), words)?;
    let paths = match &plan.means {
        Means::Agent(_) => None,
        Means::Job(job) => Some(job.paths.as_slice()),
    };
    let (patch, change) = pack(&plan.policy, paths, &git)?;
    std::fs::write(output.join("change.patch"), patch)?;
    std::fs::write(output.join("change.json"), serde_json::to_string(&change)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use tempfile::TempDir;

    use super::*;
    use crate::policy::tests::policy;

    struct Sample {
        home: TempDir,
        base: String,
        /// The paths of a job, if the change is the answer to one.
        paths: Option<Vec<String>>,
    }

    impl Sample {
        fn new() -> Self {
            let home = tempfile::tempdir().unwrap();
            let files = home.path().join("files");
            std::fs::create_dir(&files).unwrap();
            std::fs::write(files.join("a.txt"), "one\ntwo\n").unwrap();
            std::fs::write(files.join("data.txt"), "old\u{200b}\n").unwrap();
            std::fs::write(files.join(".gitignore"), "/target/\n").unwrap();
            let git = |arguments: &[&str]| {
                let output = Command::new("git")
                    .arg("-C")
                    .arg(&files)
                    .args(arguments)
                    .output()
                    .unwrap();
                assert!(output.status.success(), "{output:?}");
                String::from_utf8(output.stdout).unwrap().trim().to_owned()
            };
            git(&["init", "--quiet"]);
            git(&["add", "--all"]);
            git(&[
                "-c",
                "user.name=x",
                "-c",
                "user.email=x@localhost",
                "commit",
                "--quiet",
                "--no-verify",
                "-m",
                "x",
            ]);
            let base = git(&["rev-parse", "HEAD"]);
            std::fs::rename(files.join(".git"), home.path().join("base.git")).unwrap();
            Self {
                home,
                base,
                paths: None,
            }
        }

        fn write(&self, name: &str, text: &str) {
            let path = self.home.path().join("files").join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }

        fn pack(&self) -> Result<(String, Change)> {
            let git = Git {
                directory: &self.home.path().join("base.git"),
                files: &self.home.path().join("files"),
                index: self.home.path().join("index"),
                base: &self.base,
            };
            pack(&policy(), self.paths.as_deref(), &git)
        }
    }

    #[test]
    fn a_job_changes_only_its_paths() {
        let mut sample = Sample::new();
        sample.paths = Some(vec!["answers/".into()]);
        sample.write("answers/1.txt", "42\n");
        assert_eq!(sample.pack().unwrap().1.files, 1);
        sample.write("a.txt", "one\n");
        let error = sample.pack().unwrap_err().to_string();
        assert!(error.contains("a.txt is not among the paths"), "{error}");
    }

    #[test]
    fn a_small_change_becomes_a_patch() {
        let sample = Sample::new();
        sample.write("a.txt", "one\nthree\n");
        sample.write("src/lib.rs", "//! New\n");
        sample.write("target/out", "ignored");
        // The settings of the agent are not those that Git uses here.
        sample.write(
            ".git/config",
            "[core]\n\tfsmonitor = false\n\tbare = true\n",
        );
        std::fs::remove_file(sample.home.path().join("files/data.txt")).unwrap();
        let (patch, change) = sample.pack().unwrap();
        assert_eq!((change.files, change.lines), (3, 4));
        assert_eq!(change.patch, sha256(&patch));
        assert!(
            patch.contains("+three") && patch.contains("b/src/lib.rs") && !patch.contains("target")
        );
    }

    #[test]
    fn attributes_that_nobody_would_see_do_not_count() {
        let sample = Sample::new();
        sample.write(".gitignore", "/target/\n.gitattributes\n");
        sample.write(".gitattributes", "* text\n");
        sample.write("a.txt", "one\r\ntwo\r\n");
        let (patch, change) = sample.pack().unwrap();
        assert_eq!(change.files, 2);
        assert!(patch.contains("+two\r\n"), "{patch}");
    }

    #[test]
    fn a_change_outside_the_rules_is_refused() {
        type Case = (fn(&Sample), &'static str);
        let cases: [Case; 15] = [
            (|_| {}, "changed nothing"),
            (
                |s| s.write("scripts/build", "x\n"),
                "may not change scripts/build",
            ),
            (
                |s| s.write("sub/.gitattributes", "* filter=x\n"),
                "may not change",
            ),
            (
                |s| s.write("b.txt", &"x\n".repeat(51)),
                "more than the limit",
            ),
            (
                |s| {
                    ["b", "c", "d", "e"]
                        .iter()
                        .for_each(|name| s.write(name, "x\n"))
                },
                "more than the limit",
            ),
            (|s| s.write("b.txt", "a\u{202e}b\n"), "hidden"),
            (|s| s.write("b.bin", "a\0b\n"), "not text"),
            (
                |s| std::fs::write(s.home.path().join("files/b"), b"\xff\xfe\n").unwrap(),
                "not UTF-8",
            ),
            (
                |s| s.write("b.txt", &format!("ghp_{}\n", "a1B2".repeat(9))),
                "credential",
            ),
            (
                |s| symlink("/etc/passwd", s.home.path().join("files/link")).unwrap(),
                "link is a link",
            ),
            (|s| s.write("a\u{200b}.txt", "x\n"), "file name"),
            (|s| s.write("a\rb.txt", "x\n"), "file name"),
            (|s| s.write("AGENTS.md.", "x\n"), "ends in a dot"),
            (|s| s.write("b.js", "// a\rb()\n"), "hidden"),
            (
                |s| s.write("b.txt", &"x".repeat(1024 * 1024 + 1)),
                "b.txt is larger",
            ),
        ];
        for (change, reason) in cases {
            let sample = Sample::new();
            change(&sample);
            let error = format!("{:#}", sample.pack().unwrap_err());
            assert!(error.contains(reason), "{error}");
        }
    }

    #[test]
    fn the_words_of_an_agent_are_made_safe() {
        let none = "The agent left no summary that can be shown.";
        for (text, expected) in [
            (
                "Fixed it.\n\n## Tests\nAll pass, @someone\n",
                "Fixed it.\n\nTests\nAll pass, (at)someone",
            ),
            (
                "Closes #12, see ![x](https://example.org) in C#",
                "Closes no. 12, see ![x](https:// example.org) in C#",
            ),
            (
                "Fixes gh-12 on 字-1, a<<!--!-- b",
                "Fixes gh 12 on 字-1, a<< !--!-- b",
            ),
            ("", none),
            ("a\u{200b}b", none),
        ] {
            assert_eq!(answer(text), expected);
        }
        assert_eq!(answer(&"x".repeat(LINK)), "x".repeat(LINK));
        assert_eq!(answer(&"x ".repeat(LINK)), "x ".repeat(LINK / 4) + "…");
        assert_eq!(answer(&"字".repeat(LINK)), "字".repeat(LINK / 9) + "…");
    }
}
