use std::os::unix::fs::symlink;

use tempfile::TempDir;

use super::*;
use crate::policy::tests::policy;

const MODULE: &str = "1111111111111111111111111111111111111111";

struct Sample {
    home: TempDir,
    base: String,
    /// The paths of a job, if the change is the answer to one.
    paths: Option<Vec<String>>,
    policy: Policy,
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
        // The place of a submodule is empty unless the policy asks for its files.
        let module = format!("160000,{MODULE},module");
        git(&["update-index", "--add", "--cacheinfo", &module]);
        std::fs::create_dir(files.join("module")).unwrap();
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
            policy: policy(),
        }
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.home.path().join("files").join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn pack(&self) -> Result<Packed> {
        let git = Git {
            directory: &self.home.path().join("base.git"),
            files: &self.home.path().join("files"),
            index: self.home.path().join("index"),
            base: &self.base,
        };
        pack(&self.policy, self.paths.as_deref(), &git)
    }
}

#[test]
fn a_job_changes_only_its_paths() {
    let mut sample = Sample::new();
    sample.paths = Some(vec!["answers/".into()]);
    sample.write("answers/1.txt", "42\n");
    // The project named the place itself.
    sample.write("answers/.seed", "7\n");
    assert_eq!(sample.pack().unwrap().change.files, 2);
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
    // Only its commit is part of the project.
    sample.write("module/lib.c", "int x;\n");
    // The settings of the agent are not those that Git uses here.
    sample.write(
        ".git/config",
        "[core]\n\tfsmonitor = false\n\tbare = true\n",
    );
    std::fs::remove_file(sample.home.path().join("files/data.txt")).unwrap();
    let Packed { patch, change, .. } = sample.pack().unwrap();
    assert_eq!((change.files, change.lines), (3, 4));
    assert_eq!(change.patch, sha256(&patch));
    assert!(
        patch.contains("+three") && patch.contains("b/src/lib.rs") && !patch.contains("target")
    );
}

#[test]
fn a_repository_in_the_files_runs_no_command() {
    let sample = Sample::new();
    let trap = sample.home.path().join("trap");
    // Git misses the commit of the submodule, and would ask the other side for it.
    sample.write("module/.git/HEAD", MODULE);
    sample.write("module/.git/objects/x", "");
    sample.write("module/.git/refs/x", "");
    let settings = format!(
        "[core]\n\trepositoryformatversion = 1\n[extensions]\n\tpartialClone = origin\n[remote \"origin\"]\n\turl = {}\n\tpromisor = true\n\tuploadpack = \"touch {}; false\"\n",
        sample.home.path().display(),
        trap.display()
    );
    sample.write("module/.git/config", &settings);
    sample.write("a.txt", "one\n");
    let change = sample.pack().map(|packed| packed.change.files);
    assert!(!trap.exists() && matches!(change, Ok(1)), "{change:?}");
}

#[test]
fn attributes_that_nobody_would_see_do_not_count() {
    let mut sample = Sample::new();
    sample.policy.allow.push(".gitignore".into());
    sample.write(".gitignore", "/target/\n.gitattributes\n");
    sample.write(".gitattributes", "* text\n");
    sample.write("a.txt", "one\r\ntwo\r\n");
    let Packed { patch, change, .. } = sample.pack().unwrap();
    assert_eq!(change.files, 2);
    assert!(patch.contains("+two\r\n"), "{patch}");
}

#[test]
fn what_an_agent_may_not_change_stays_as_it_was() {
    let sample = Sample::new();
    let files = sample.home.path().join("files");
    sample.write("a.txt", "one\nthree\n");
    sample.write("b.txt", "new\n");
    sample.write(".npmrc", "x\n");
    sample.write("docs/AGENTS.md", "x\n");
    // To Git, this name could stand for those that are closed.
    sample.write(":(glob)scripts/**", "x\n");
    sample.write("scripts/build", "x\n");
    sample.write("large.txt", &"x".repeat(1024 * 1024 + 1));
    sample.write("shot.png", "a\0b\n");
    std::fs::remove_file(files.join(".gitignore")).unwrap();
    symlink("/etc/passwd", files.join("link")).unwrap();
    let Packed {
        patch,
        change,
        left,
    } = sample.pack().unwrap();
    assert_eq!((change.files, change.lines), (3, 4));
    assert_eq!(change.patch, sha256(&patch));
    assert_eq!(patch.matches("diff --git ").count(), 3);
    assert_eq!(
        left,
        [
            ".gitignore",
            ".npmrc",
            "docs/AGENTS.md",
            "large.txt",
            "link",
            "scripts/build",
            "shot.png"
        ]
    );
    // The project has these files, and nothing else.
    let git = Command::new("git")
        .args(["ls-tree", "-r", "--name-only", &change.tree])
        .env("GIT_DIR", sample.home.path().join("base.git"))
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8(git.stdout).unwrap(),
        ".gitignore\n:(glob)scripts/**\na.txt\nb.txt\ndata.txt\nmodule\n"
    );

    // What is open still has to fit, and cannot take the place of what is closed.
    let mut sample = Sample::new();
    sample.write(".npmrc", "x\n");
    for name in ["b", "c", "d", "e"] {
        sample.write(name, "x\n");
    }
    let error = sample.pack().unwrap_err().to_string();
    assert!(error.contains("4 files, more than the limit"), "{error}");
    sample = Sample::new();
    sample.policy.deny.push("/data.txt/".into());
    std::fs::remove_file(sample.home.path().join("files/data.txt")).unwrap();
    sample.write("data.txt/b", "x\n");
    let error = sample.pack().unwrap_err().to_string();
    assert!(
        error.contains("agents may not change data.txt/b"),
        "{error}"
    );
}

#[test]
fn a_change_outside_the_rules_is_refused() {
    type Case = (fn(&Sample), &'static str);
    let cases: [Case; 17] = [
        (|_| {}, "changed nothing"),
        (|s| s.write(".npmrc", "x\n"), "may not change .npmrc"),
        (
            |s| s.write("docs/CLAUDE.md", "x\n"),
            "may not change docs/CLAUDE.md",
        ),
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
        (
            |s| s.write("b.txt", "a\u{202e}b\n"),
            "b.txt gets the hidden character U+202E",
        ),
        (|s| s.write("b.bin", "a\0b\n"), "not text"),
        (
            |s| std::fs::write(s.home.path().join("files/b"), b"\xff\xfe\n").unwrap(),
            "not UTF-8",
        ),
        (
            |s| s.write("b.txt", &format!("ghp_{}\n", "a1B2".repeat(9))),
            "b.txt gets something like a credential, with ghp_ in it",
        ),
        (
            |s| symlink("/etc/passwd", s.home.path().join("files/link")).unwrap(),
            "link is a link",
        ),
        (|s| s.write("a\u{200b}.txt", "x\n"), "file name"),
        (|s| s.write("a\rb.txt", "x\n"), "file name"),
        (|s| s.write("AGENTS.md.", "x\n"), "ends in a dot"),
        (
            |s| s.write("b.js", "// a\rb()\n"),
            "hidden character U+000D",
        ),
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
