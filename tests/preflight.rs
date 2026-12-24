//! Checks the scripts that repeat the tests of a pull request.
#[path = "scripts/again.rs"]
mod again;
mod scripts;

use std::{path::Path, process::Command};

use scripts::{HEAD, ready, script};

fn git(directory: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .args(["-c", "user.name=x", "-c", "user.email=x@localhost", "-C"])
        .arg(directory)
        .args(arguments)
        .output()
        .unwrap();
    assert!(output.status.success(), "{arguments:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

/// Makes a repository that gives out commits without files, as GitHub does.
fn serve(project: &Path) {
    std::fs::create_dir_all(project).unwrap();
    git(project, &["init", "--quiet", "--initial-branch=main"]);
    git(project, &["config", "uploadpack.allowFilter", "true"]);
    git(
        project,
        &["config", "uploadpack.allowAnySHA1InWant", "true"],
    );
}

/// Commits files, and returns the commit.
fn save(project: &Path, files: &[(&str, &str)]) -> String {
    for (name, text) in files {
        std::fs::write(project.join(name), text).unwrap();
    }
    git(project, &["add", "--all"]);
    git(project, &["commit", "--quiet", "--no-verify", "-m", "x"]);
    git(project, &["rev-parse", "HEAD"])
}

/// Puts the program into the directory of a run, with a policy that names the tests.
fn program(run: &Path) {
    std::fs::create_dir_all(run.join("bin")).unwrap();
    std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_donagent"), run.join("bin/donagent")).unwrap();
    let policy = format!(
        "tests = [\"tests/\"]\n[environment]\nimage = \"a@sha256:{}\"\ntest = \"true\"\n",
        "a".repeat(64)
    );
    std::fs::write(run.join("donagent.toml"), policy).unwrap();
    std::fs::write(run.join("plan.json"), "{\"digest\": \"d\"}").unwrap();
}

#[test]
fn a_repeated_test_gets_the_files_of_the_merge() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let project = home.join("example/sample.git");
    serve(&project);
    std::fs::write(project.join(".gitignore"), "cache\n").unwrap();
    std::fs::write(project.join("a.txt"), "one\n").unwrap();
    git(&project, &["add", "--all"]);
    git(&project, &["commit", "--quiet", "--no-verify", "-m", "x"]);
    let run = home.join("run");
    std::fs::create_dir(&run).unwrap();
    git(
        home,
        &[
            "clone",
            "--quiet",
            "--no-hardlinks",
            "example/sample.git",
            "run/files",
        ],
    );
    std::fs::rename(run.join("files/.git"), run.join("base.git")).unwrap();
    program(&run);
    std::fs::remove_file(project.join("a.txt")).unwrap();
    std::fs::write(project.join("b.txt"), "two\n").unwrap();
    git(&project, &["add", "--all"]);
    git(&project, &["commit", "--quiet", "--no-verify", "-m", "y"]);
    let commit = git(&project, &["rev-parse", "HEAD"]);
    // The branch below moves on, and the files of the merge are in no commit.
    git(&project, &["checkout", "--quiet", "HEAD~"]);
    std::fs::write(project.join("c.txt"), "three\n").unwrap();
    git(&project, &["add", "--all"]);
    git(&project, &["commit", "--quiet", "--no-verify", "-m", "z"]);
    std::fs::remove_dir_all(run.join("base.git")).unwrap();
    std::fs::remove_dir_all(run.join("files")).unwrap();
    git(
        home,
        &["clone", "--quiet", "example/sample.git", "run/files"],
    );
    std::fs::rename(run.join("files/.git"), run.join("base.git")).unwrap();

    let facts = [("WORKFLOW_SHA", HEAD)];
    let change = |arguments: &[&str]| script(home, "preflight/change", arguments, "", &facts);
    std::fs::write(run.join("files/cache"), "").unwrap();
    let output = change(&["run"]);
    assert!(output.status.success() && output.stdout.is_empty());
    let output = change(&["run", &commit]);
    assert!(output.status.success(), "{output:?}");
    let there = |name: &str| run.join("files").join(name).exists();
    assert!(there("b.txt") && there("c.txt") && there("cache") && !there("a.txt"));
    let printed = String::from_utf8(output.stdout).unwrap();
    let hash = printed.trim().strip_prefix("snapshot=").unwrap();
    assert_eq!(hash.len(), 64);
}

#[test]
fn the_words_about_a_policy_need_no_labels() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let run = home.join("run");
    program(&run);
    serve(&run.join("files"));
    save(
        &run.join("files"),
        &[("a.txt", "a"), ("Makefile", "all:\n")],
    );
    let labels = "*repos/other/project/labels*) printf 'bug\\nhelp wanted\\n' ;;\n";
    for (cases, there, branch) in [(labels, true, ""), ("", false, "new-rules")] {
        let arguments = ["run", "other/project", branch];
        let output = script(home, "preflight/explain", &arguments, cases, &[]);
        assert!(output.status.success(), "{output:?}");
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(
            text.contains("- **Files:** 1 of 2. Open as a whole: `a.txt`.\n"),
            "{text}"
        );
        assert!(text.contains("`tests` has no file for `tests/`."), "{text}");
        assert_eq!(text.contains("has no label `donagent`,"), there, "{text}");
        let trial = text.starts_with("These are the rules of `new-rules`, which only count once");
        assert_eq!(trial, !branch.is_empty(), "{text}");
    }
}

#[test]
fn rules_on_a_branch_can_be_tried_before_they_count() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let run = home.join("run");
    program(&run);
    std::fs::rename(run.join("donagent.toml"), home.join("policy.toml")).unwrap();
    let cases = "*donagent.toml*) cat policy.toml ;;\n*pulls/7*) echo open main new ;;\n*commits/main*) echo last ;;\n*repos/example/sample\\ --jq*) echo example/sample main ;;\n*repos/other/project\\ --jq*) echo other/project main ;;\n";
    for (project, number, reference, base, trial) in [
        ("", "", "refs/heads/new-rules", HEAD, "new-rules"),
        (
            "example/sample/",
            "",
            "refs/heads/new-rules",
            HEAD,
            "new-rules",
        ),
        ("", "", "refs/pull/7/merge", HEAD, "7/merge"),
        ("", "", "refs/heads/main", "last", ""),
        // The rules that count decide about a pull request, and so do those of any other project.
        ("", "7", "refs/heads/new-rules", "last", ""),
        ("other/project", "", "refs/heads/new-rules", "last", ""),
    ] {
        let name = reference.strip_prefix("refs/heads/");
        let name = name.or_else(|| reference.strip_prefix("refs/pull/"));
        let facts = [
            ("PROJECT", project),
            ("NUMBER", number),
            ("JOB", ""),
            ("WORKFLOW_SHA", HEAD),
            ("GITHUB_REF", reference),
            ("GITHUB_REF_NAME", name.unwrap()),
        ];
        let output = script(home, "preflight/plan", &["run"], cases, &facts);
        assert!(output.status.success(), "{output:?}");
        let printed = String::from_utf8(output.stdout).unwrap();
        let expected = format!("\nbase={base}\ntrial={trial}\nrules=own\n");
        assert!(printed.contains(&expected), "{reference}: {printed}");
    }
}

#[test]
fn a_trigger_that_github_blocks_is_named() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let file = |name: &str, trigger: &str| {
        format!("*contents/.github/workflows/{name}.yml) printf 'on:\\n  {trigger}:\\n' ;;\n")
    };
    let intake = file("intake", "pull_request_target");
    let public = "*repos/other/project\\ --jq*) echo public ;;\n";
    let last = |conclusion: &str| {
        format!("*yml/runs\\?event=pull_request_target*) echo {conclusion} ;;\n")
    };
    let blocked = "GitHub blocked `intake.yml` for the last pull request";
    let never = "No pull request has started `intake.yml` yet";
    let form = "workflow_dispatch";
    for (cases, event, expected) in [
        ([public, &intake, &last("startup_failure")], "push", blocked),
        ([public, &intake, &last("startup_failure")], form, blocked),
        ([public, &intake, &last("none")], form, never),
        // Nobody can know more before the first pull request.
        ([public, &intake, &last("none")], "push", ""),
        ([public, &intake, &last("success")], form, ""),
        // One that is on its way was not blocked.
        ([public, &intake, &last("")], form, ""),
        (
            [public, &file("intake", "schedule"), &last("none")],
            form,
            "",
        ),
        // A private project can use the trigger. Without an answer, there is no advice.
        (
            [
                &public.replace("echo public", "echo private"),
                &intake,
                &last("none"),
            ],
            form,
            "",
        ),
        (["", &intake, &last("none")], form, ""),
        ([public, &intake, ""], form, ""),
        ([public, "", &last("none")], form, ""),
    ] {
        let cases = cases.concat();
        let facts = [("GITHUB_EVENT_NAME", event)];
        let output = script(home, "preflight/starts", &["other/project"], &cases, &facts);
        assert!(output.status.success(), "{output:?}");
        let text = String::from_utf8(output.stdout).unwrap();
        assert_eq!(text.is_empty(), expected.is_empty(), "{cases}{text}");
        assert!(text.contains(expected), "{cases}{text}");
        let log = String::from_utf8(output.stderr).unwrap();
        let warned = log.contains("::warning::GitHub blocked intake.yml");
        assert_eq!(warned, expected == blocked, "{log}");
    }
    // Whoever only wants the check of the evidence has the other file.
    let cases = [
        public,
        &file("evidence", "pull_request_target"),
        &last("startup_failure"),
    ]
    .concat();
    let output = script(home, "preflight/starts", &["other/project"], &cases, &[]);
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(
        text.contains("blocked `evidence.yml`") && !text.contains("intake"),
        "{text}"
    );
}

#[test]
fn only_the_tests_of_a_change_can_replace_files() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let project = home.join("example/sample.git");
    std::fs::create_dir_all(project.join("tests")).unwrap();
    serve(&project);
    let save = |files: &[(&str, &str)]| save(&project, files);
    let base = save(&[
        ("a.txt", "old"),
        ("tests/a.txt", "old"),
        ("tests/b.txt", "old"),
    ]);
    std::fs::remove_file(project.join("tests/b.txt")).unwrap();
    // A name with special characters is still only a name.
    let both = save(&[
        ("a.txt", "new"),
        ("tests/a.txt", "new"),
        ("tests/*\n.txt", "new"),
    ]);
    git(&project, &["checkout", "--quiet", &base]);
    let code = save(&[("a.txt", "new")]);
    git(&project, &["checkout", "--quiet", &base]);
    let tests = save(&[("tests/a.txt", "new")]);
    git(&project, &["checkout", "--quiet", &base]);

    let run = home.join("run");
    program(&run);
    let change = |arguments: &[&str]| {
        for name in ["files", "base.git"] {
            if run.join(name).exists() {
                std::fs::remove_dir_all(run.join(name)).unwrap();
            }
        }
        git(
            home,
            &["clone", "--quiet", "example/sample.git", "run/files"],
        );
        std::fs::rename(run.join("files/.git"), run.join("base.git")).unwrap();
        // What the tests of the branch below leave does not stay.
        if arguments.len() == 3 {
            std::fs::write(run.join("files/left.txt"), "").unwrap();
        }
        let facts = [("WORKFLOW_SHA", HEAD)];
        let output = script(home, "preflight/change", arguments, "", &facts);
        assert!(output.status.success(), "{output:?}");
        let printed = String::from_utf8(output.stdout).unwrap();
        let (snapshot, rest) = printed.split_once('\n').unwrap();
        assert!(snapshot.starts_with("snapshot="));
        rest.to_owned()
    };
    let text = |name: &str| std::fs::read_to_string(run.join("files").join(name)).ok();
    for (commit, expected) in [(&both, "tests=true\n"), (&code, ""), (&tests, "")] {
        assert_eq!(change(&["run", commit]), expected);
    }
    assert_eq!(change(&["run", &both, "--tests"]), "");
    let found = ["a.txt", "tests/a.txt", "tests/b.txt", "tests/*\n.txt"].map(text);
    let found = found.each_ref().map(Option::as_deref);
    assert_eq!(found, [Some("old"), Some("new"), None, Some("new")]);
    assert_eq!(text("left.txt"), None);
    change(&["run", &tests, "--tests"]);
    assert_eq!(text("tests/a.txt").as_deref(), Some("new"));
}

#[test]
fn a_merge_can_have_two_last_common_commits() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let project = home.join("example/sample.git");
    serve(&project);
    let lines = |first: &str, last: &str| format!("{first}\n1\n2\n3\n4\n5\n6\n{last}\n");
    let start = save(&project, &[("a.txt", &lines("a", "z"))]);
    let one = save(&project, &[("a.txt", &lines("b", "z"))]);
    git(&project, &["checkout", "--quiet", "--detach", &start]);
    let two = save(&project, &[("a.txt", &lines("a", "y"))]);
    // Each side merges the other, and then goes on with what the other one began.
    let join = |into: &str, other: &str| {
        git(&project, &["checkout", "--quiet", "--detach", into]);
        git(&project, &["merge", "--quiet", "--no-edit", other]);
    };
    join(&one, &two);
    let base = save(&project, &[("a.txt", &lines("c", "y"))]);
    join(&two, &one);
    let head = save(&project, &[("a.txt", &lines("b", "x"))]);
    let common = git(&project, &["merge-base", "--all", &base, &head]);
    assert_eq!(common.lines().count(), 2);

    let directory = home.join("merge.git");
    let facts = [("GIT_DIR", directory.to_str().unwrap())];
    let output = script(home, "merge", &[&base, &head], "", &facts);
    assert!(output.status.success(), "{output:?}");
    let merge: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let file = format!("{}:a.txt", merge["tree"].as_str().unwrap());
    assert_eq!(
        git(&directory, &["show", &file]),
        lines("c", "x").trim_end()
    );
    let other = save(&project, &[("a.txt", &lines("d", "x"))]);
    let output = script(home, "merge", &[&base, &other], "", &facts);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
}

#[test]
fn a_project_with_the_other_hash_gets_the_same() {
    again::with_sha_256(&["a_repeated_test", "only_the_tests", "a_merge"]);
}

#[test]
fn a_second_job_keeps_to_the_commits_of_the_first() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let run = home.join("run");
    program(&run);
    std::fs::rename(run.join("donagent.toml"), home.join("policy.toml")).unwrap();
    let (base, head) = ("a".repeat(40), "b".repeat(40));
    let cases = format!(
        "*donagent.toml?ref={base}*) cat policy.toml ;;\n*pulls/7*) echo open main new ;;\n*commits/main*) echo new ;;\n*sample\\ --jq*) echo example/sample main ;;\n"
    );
    let mut facts = vec![
        ("PROJECT", ""),
        ("NUMBER", "7"),
        ("JOB", ""),
        ("WORKFLOW_SHA", HEAD),
    ];
    // The branch below has another policy by now, or here none.
    assert!(
        !script(home, "preflight/plan", &["run"], &cases, &facts)
            .status
            .success()
    );
    facts.extend([("BASE", base.as_str()), ("HEAD", head.as_str())]);
    let output = script(home, "preflight/plan", &["run"], &cases, &facts);
    assert!(output.status.success(), "{output:?}");
    let printed = String::from_utf8(output.stdout).unwrap();
    assert!(
        printed.contains(&format!("head={head}\n")) && printed.contains(&format!("base={base}\n"))
    );
}

#[test]
fn a_report_replaces_all_that_the_one_before_said() {
    if !ready() {
        return;
    }
    let snapshot = "a".repeat(64);
    // Some projects use SHA-256 for the names of commits.
    let long = "c".repeat(64);
    for (head, main, alone, expected) in [
        (HEAD, "true", "true", "passed"),
        (&long, "true", "false", "failed"),
        (HEAD, "false", "", "broken"),
        (HEAD, "true", "", "unknown"),
        (HEAD, "", "", "unknown"),
    ] {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        // It stops where it would grade, since there is no pull request.
        let facts = [
            ("HEAD", head),
            ("SNAPSHOT", snapshot.as_str()),
            ("WORKFLOW_SHA", HEAD),
            ("PASSED", "true"),
            ("MAIN", main),
            ("ALONE", alone),
        ];
        std::fs::create_dir(home.join("run")).unwrap();
        let main = "*repos/example/sample*--jq*default_branch*) echo main ;;\n";
        script(home, "preflight/report", &["run", "7"], main, &facts);
        let calls = std::fs::read_to_string(home.join("calls.txt")).unwrap();
        let text = format!(
            "state=success -f context=donagent/tests -f description=Tests: success, changed tests alone: {expected}, snapshot: {snapshot} "
        );
        assert!(calls.contains(&text), "{calls}");
        assert_eq!(calls.lines().count(), 1);
        // A version that no longer counts says nothing.
        let old = format!(
            "{main}*intake.yml*) echo 'uses: a/donagent/.github/workflows/intake.yml@{}' ;;\n",
            "d".repeat(40)
        );
        let output = script(home, "preflight/report", &["run", "7"], &old, &facts);
        assert!(!output.status.success());
        assert_eq!(std::fs::read_to_string(home.join("calls.txt")).unwrap(), "");
    }
}
