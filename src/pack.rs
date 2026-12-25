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
    paths::refusal,
    policy::Policy,
    text,
};

mod nested;
mod words;

pub use words::{answer, named, shown};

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
            .env("GIT_LITERAL_PATHSPECS", "1")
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

    /// The files of the base with some of those that the agent left. A new index makes Git read each of them again, whatever dates the agent gave them.
    fn tree(&self, paths: &[&str]) -> Result<String> {
        self.run(&["read-tree", self.base])?;
        self.run(&[&["add", "--all", "--"], paths].concat())?;
        Ok(self.text(&["write-tree"])?.trim().to_owned())
    }

    /// The files that a tree changes, in the order of their names.
    fn files(&self, tree: &str) -> Result<Vec<File>> {
        let raw = self.diff(&["--raw", "-z"], tree)?;
        let counts = self.diff(&["--numstat", "--text", "-z"], tree)?;
        let mut raw = raw.split_terminator('\0');
        let mut counts = counts.split_terminator('\0');
        let mut files = Vec::new();
        while let (Some(entry), Some(path)) = (raw.next(), raw.next()) {
            let mut count = counts.next().unwrap_or_default().splitn(3, '\t');
            let (new, old) = (count.next(), count.next());
            ensure!(
                count.next() == Some(path),
                "Git lists other files each time"
            );
            // Git gives no number for what is not text.
            let number = |count: Option<&str>| count?.parse::<u64>().ok();
            files.push(File {
                path: path.to_owned(),
                mode: entry.split(' ').nth(1).unwrap_or_default().to_owned(),
                lines: number(new)
                    .zip(number(old))
                    .map(|(new, old)| new.saturating_add(old)),
            });
        }
        Ok(files)
    }
}

/// A file that a run changed.
struct File {
    path: String,
    /// What Git takes it for now.
    mode: String,
    /// The lines that are new or gone, if it is text.
    lines: Option<u64>,
}

impl File {
    /// Fails if people could take the name for another one.
    fn named(&self) -> Result<()> {
        let path = &self.path;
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
        Ok(())
    }

    /// Counts the lines, or says why this file cannot be a part of the change. A job may only change its own paths.
    fn count(&self, policy: &Policy, job: Option<&[String]>, directory: &Path) -> Result<u64> {
        let Self { path, mode, .. } = self;
        if let Some(reason) = refusal(policy, path, job.is_some()) {
            bail!(reason);
        }
        ensure!(
            job.is_none_or(|paths| job::holds(paths, path)),
            "{path} is not among the paths of the job"
        );
        ensure!(
            matches!(mode.as_str(), "100644" | "100755" | "000000"),
            "{path} is a link or a repository, not a file"
        );
        ensure!(
            mode == "000000" || directory.join(path).symlink_metadata()?.len() <= LARGEST_FILE,
            "{path} is larger than {LARGEST_FILE} bytes"
        );
        self.lines.with_context(|| format!("{path} is not text"))
    }
}

/// What a run made of the files.
#[derive(Debug)]
struct Packed {
    patch: String,
    change: Change,
    /// The files that an agent changed as well, but may not, so they stay as they were.
    left: Vec<String>,
}

fn pack(policy: &Policy, job: Option<&[String]>, git: &Git) -> Result<Packed> {
    nested::clear(git.files)?;
    let limits = policy.limits;
    let mut tree = git.tree(&["."])?;
    let mut files = git.files(&tree)?;
    ensure!(!files.is_empty(), "the run changed nothing");
    files.iter().try_for_each(File::named)?;
    let mut left = Vec::new();
    // An agent may have touched more than it needs, and the tests tell whether the rest works alone. A job knows its paths, so there it is a mistake.
    if job.is_none() {
        let good = |file: &File| file.count(policy, job, git.files).is_ok();
        let (open, closed): (Vec<_>, Vec<_>) = files.iter().partition(|file| good(file));
        if let Some(first) = closed.first() {
            if open.is_empty() {
                first.count(policy, job, git.files)?;
            }
            ensure!(
                open.len() <= limits.files,
                "the change has {} files, more than the limit of {}",
                open.len(),
                limits.files
            );
            let open: Vec<_> = open.iter().map(|file| file.path.as_str()).collect();
            left = closed.iter().map(|file| file.path.clone()).collect();
            tree = git.tree(&open)?;
            files = git.files(&tree)?;
        }
    }
    let mut lines: u64 = 0;
    for file in &files {
        lines = lines.saturating_add(file.count(policy, job, git.files)?);
    }
    let files = files.len();
    ensure!(
        files <= limits.files && lines <= limits.lines,
        "the change has {files} files and {lines} lines, more than the limit of {} files and {} lines",
        limits.files,
        limits.lines
    );
    let patch = git.diff(&["--patch", "--text", "--full-index"], &tree)?;
    let mut file = "";
    for line in patch.lines() {
        // No line of a file starts like this here, since each has a sign before it.
        if let Some(names) = line.strip_prefix("diff --git ") {
            file = names.rsplit_once(" b/").map_or(names, |(_, name)| name);
        }
        let Some(line) = line.strip_prefix('+') else {
            continue;
        };
        if let Some(c) = text::unseen(line) {
            bail!("{file} gets the hidden character U+{:04X}", u32::from(c));
        }
        if let Some(start) = text::secret(line) {
            bail!("{file} gets something like a credential, with {start} in it");
        }
    }
    let change = Change {
        tree,
        patch: sha256(&patch),
        files,
        lines,
    };
    Ok(Packed {
        patch,
        change,
        left,
    })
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
    let words = std::fs::read(&options.answer)?;
    let words = String::from_utf8_lossy(&words);
    let say = |left: &[String]| std::fs::write(output.join("answer.md"), answer(&words, left));
    // The words come first, since they may say why there is no change.
    say(&[])?;
    let paths = match &plan.means {
        Means::Agent(_) => None,
        Means::Job(job) => Some(job.paths.as_slice()),
    };
    let packed = pack(&plan.policy, paths, &git)?;
    say(&packed.left)?;
    std::fs::write(output.join("change.patch"), packed.patch)?;
    std::fs::write(
        output.join("change.json"),
        serde_json::to_string(&packed.change)?,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests;
