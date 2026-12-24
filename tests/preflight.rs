//! Checks the scripts that repeat the tests of a pull request.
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
    assert!(change(&["run"]).status.success());
    // What the setup leaves without a rule to ignore it would look like the work of an agent.
    std::fs::write(run.join("files/left.txt"), "").unwrap();
    let output = change(&["run", &commit]);
    assert!(!output.status.success());
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("left.txt")
    );
    std::fs::remove_file(run.join("files/left.txt")).unwrap();
    let output = change(&["run", &commit]);
    assert!(output.status.success(), "{output:?}");
    let there = |name: &str| run.join("files").join(name).exists();
    assert!(there("b.txt") && there("c.txt") && there("cache") && !there("a.txt"));
    let printed = String::from_utf8(output.stdout).unwrap();
    let hash = printed.trim().strip_prefix("snapshot=").unwrap();
    assert_eq!(hash.len(), 64);
}

#[test]
fn a_setup_runs_no_command_through_a_submodule() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let project = home.join("example/sample.git");
    serve(&project);
    let module = "1111111111111111111111111111111111111111";
    let entry = format!("160000,{module},module");
    save(&project, &[("a.txt", "one\n")]);
    git(&project, &["update-index", "--add", "--cacheinfo", &entry]);
    git(&project, &["commit", "--quiet", "--no-verify", "-m", "y"]);
    let run = home.join("run");
    program(&run);
    git(
        home,
        &["clone", "--quiet", "example/sample.git", "run/files"],
    );
    std::fs::rename(run.join("files/.git"), run.join("base.git")).unwrap();
    // Git misses the commit of the submodule, and would ask the other side for it.
    let place = run.join("files/module/.git");
    for name in ["objects", "refs"] {
        std::fs::create_dir_all(place.join(name)).unwrap();
    }
    std::fs::write(place.join("HEAD"), module).unwrap();
    let settings = "[core]\n\trepositoryformatversion = 1\n[extensions]\n\tpartialClone = origin\n[remote \"origin\"]\n\turl = /\n\tpromisor = true\n";
    let command = format!(
        "\tuploadpack = \"touch {}; false\"\n",
        home.join("trap").display()
    );
    std::fs::write(place.join("config"), format!("{settings}{command}")).unwrap();
    let output = script(home, "preflight/change", &["run"], "", &[]);
    assert!(
        output.status.success() && !home.join("trap").exists(),
        "{output:?}"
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
    for (main, alone, expected) in [
        ("true", "true", "passed"),
        ("true", "false", "failed"),
        ("false", "", "broken"),
        ("true", "", "unknown"),
        ("", "", "unknown"),
    ] {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        // It stops where it would grade, since there is no pull request.
        let facts = [
            ("HEAD", HEAD),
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
