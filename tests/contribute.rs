//! Runs the scripts of a contribution without GitHub and without Docker.
use std::{os::unix::fs::PermissionsExt as _, path::Path, process::Command};

use scripts::{ready, script};
use serde_json::{Value, json};

mod scripts;

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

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

/// Runs the setup of a project with a submodule, for which this shell script stands in, and returns its exit code and what it prints.
fn prepare(home: &Path, setup: &str) -> (Option<i32>, String) {
    if home.join("run").exists() {
        std::fs::remove_dir_all(home.join("run")).unwrap();
    }
    let files = home.join("run/files");
    write(&files.join(".gitignore"), "/cache\n");
    git(&files, &["init", "--quiet", "--initial-branch=main"]);
    git(&files, &["add", "--all"]);
    let module = format!("160000,{},module", "1".repeat(40));
    git(&files, &["update-index", "--add", "--cacheinfo", &module]);
    git(&files, &["commit", "--quiet", "--no-verify", "-m", "x"]);
    std::fs::create_dir(files.join("module")).unwrap();
    let plan = json!({"policy": {
        "environment": {"image": "a", "setup": "make", "variables": {}},
        "limits": {"minutes": 1},
    }});
    write(&home.join("run/plan.json"), &plan.to_string());
    let docker = home.join("docker");
    let program = format!("#!/bin/sh\n[ \"$1\" = run ] || exit 0\ncd run/files\n{setup}\n");
    write(&docker, &program);
    std::fs::set_permissions(&docker, std::fs::Permissions::from_mode(0o755)).unwrap();
    let output = script(home, "contribute/prepare", &["run"], "", &[]);
    let printed = [output.stdout, output.stderr].concat();
    (output.status.code(), String::from_utf8(printed).unwrap())
}

#[test]
fn a_setup_leaves_nothing_that_could_do_harm() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let (code, printed) = prepare(home, "echo All good; touch cache");
    assert_eq!((code, printed.as_str()), (Some(0), "| All good\n"));
    assert!(home.join("run/base.git/HEAD").exists() && !home.join("run/files/.git").exists());

    // No line of its output is a command for GitHub Actions.
    let loud =
        "printf 'one\\r::error::two ##[error]\\n::error::three\\n'; echo ::error::four >&2; exit 3";
    let (code, printed) = prepare(home, loud);
    let expected = "| one::error::two ## [error]\n| ::error::three\n| ::error::four\n";
    assert_eq!((code, printed.as_str()), (Some(3), expected));

    // What Git does not ignore would look like the work of the agent.
    for (setup, left) in [
        ("touch left.txt", "?? left.txt"),
        ("rm .gitignore", " D .gitignore"),
    ] {
        let (code, printed) = prepare(home, setup);
        assert!(code == Some(1) && printed.contains(left), "{printed}");
    }

    // Git misses the commit of the submodule, and would ask the other side for it, which is a command.
    let trap = home.join("trap");
    let settings = format!(
        "[core]\n\trepositoryformatversion = 1\n[extensions]\n\tpartialClone = origin\n[remote \"origin\"]\n\turl = /\n\tpromisor = true\n\tuploadpack = \"touch {}; false\"\n",
        trap.display()
    );
    write(&home.join("settings"), &settings);
    let hostile = format!(
        "mkdir -p module/.git/objects module/.git/refs; cp ../../settings module/.git/config; echo {} >module/.git/HEAD",
        "1".repeat(40)
    );
    let (code, printed) = prepare(home, &hostile);
    assert!(code == Some(0) && !trap.exists(), "{printed}");
}

/// Prepares what the last job of a run has, and returns what the script prints for this plan.
fn publish(home: &Path, change: Value) -> String {
    for name in ["you/sample.git", "run"] {
        if home.join(name).exists() {
            std::fs::remove_dir_all(home.join(name)).unwrap();
        }
    }
    let files = home.join("run/files");
    write(&files.join("a.txt"), "one\n");
    git(&files, &["init", "--quiet", "--initial-branch=main"]);
    git(&files, &["add", "--all"]);
    git(&files, &["commit", "--quiet", "--no-verify", "-m", "x"]);
    let base = git(&files, &["rev-parse", "HEAD"]);
    git(
        home,
        &["clone", "--quiet", "--bare", "run/files", "you/sample.git"],
    );
    write(&files.join("a.txt"), "two\n");
    git(&files, &["add", "--all"]);
    let tree = git(&files, &["write-tree"]);
    std::fs::rename(files.join(".git"), home.join("run/base.git")).unwrap();
    let mut plan = json!({
        "repository": {"name": "example/sample"}, "fork": "you/sample", "submit": false, "base": base, "branch": null,
        "title": "Fix the \"sum\" [skip ci] & more", "task": {"kind": "issue", "number": 7},
        "agent": "claude", "release": {"version": "1.0"}, "model": "claude-opus-5-6",
        "policy": {"environment": {"test": "make test"}},
    });
    let changes = change.as_object().unwrap().clone();
    plan.as_object_mut().unwrap().extend(changes);
    write(&home.join("run/plan.json"), &plan.to_string());
    let change = json!({"tree": tree}).to_string();
    write(&home.join("run/change.json"), &change);
    write(
        &home.join("run/answer.json"),
        "\"Now the sum is right. [ci skip]\"",
    );
    write(&home.join("run/change.patch"), "+a\n b\r# c\n");
    let facts = [
        ("GITHUB_REPOSITORY", "you/runs"),
        ("GITHUB_RUN_ID", "5"),
        ("GITHUB_ACTOR", "you"),
        ("GITHUB_ACTOR_ID", "3"),
        ("PROOF", "https://github.com/you/runs/attestations/1"),
    ];
    let cases = "*'repos/example/sample --jq .default_branch') echo release/1 ;;\n";
    let output = script(home, "contribute/publish", &["run"], cases, &facts);
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn a_run_ends_with_the_next_step() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let branch = "refs/heads/donagent/issue-7-5";
    let text = publish(home, json!({}));
    let commit = git(&home.join("you/sample.git"), &["rev-parse", branch]);
    assert!(
        text.contains(&format!("/you/sample/commit/{commit}")),
        "{text}"
    );
    // The branch of the project goes first, and then that of the fork.
    let link = "/example/sample/compare/release/1...you:sample:donagent/issue-7-5?quick_pull=1&title=Fix%20the%20%22sum%22%20%28skip%20ci%29%20%26%20more&body=";
    assert!(text.contains(link), "{text}");
    assert!(
        text.contains("attestations%2F1") && text.contains("%0A%0ACloses%20%237"),
        "{text}"
    );
    let message = git(
        &home.join("you/sample.git"),
        &["log", "-1", "--format=%an %ae%n%B", &commit],
    );
    let start =
        "you 3+you@users.noreply.github.com\nFix the \"sum\" (skip ci) & more\n\nclaude 1.0 with";
    assert!(message.starts_with(start), "{message}");
    // Neither the title nor the words of the agent turn off the checks.
    let words = ["%5Bskip", "%5Bci"].map(|word| text.contains(word));
    assert!(words == [false; 2] && !message.contains('['), "{text}");

    // An answer to a review goes into the branch of the pull request.
    let task = json!({"kind": "pull", "number": 9});
    let text = publish(home, json!({"task": task, "branch": "fix"}));
    let link = "/you/sample/compare/fix...donagent/pull-9-5?quick_pull=1&title=Answer%20the%20feedback%20on%20pull%20request%209&body=";
    assert!(text.contains(link), "{text}");

    // The project opens this one itself, so the script pushes nothing.
    let text = publish(home, json!({"submit": true, "fork": "example/sample"}));
    let comment = format!(
        "/donagent submit file://{}/you/runs/actions/runs/5",
        home.display()
    );
    assert!(text.contains(&comment), "{text}");
    // No line of the change leaves its block.
    assert!(text.ends_with("## Change\n\n    +a\n     b# c\n"), "{text}");
    let branches = git(&home.join("you/sample.git"), &["branch", "--list"]);
    assert_eq!(branches, "* main");
}

#[test]
fn a_project_without_rules_gets_some_to_start_from() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    std::fs::create_dir_all(home.join("run/bin")).unwrap();
    let program = env!("CARGO_BIN_EXE_donagent");
    std::os::unix::fs::symlink(program, home.join("run/bin/donagent")).unwrap();
    let project = home.join("other/project.git");
    write(&project.join("go.mod"), "module x\n\ngo 1.26\n");
    git(&project, &["init", "--quiet", "--initial-branch=main"]);
    git(&project, &["add", "--all"]);
    git(&project, &["commit", "--quiet", "--no-verify", "-m", "x"]);
    let commit = git(&project, &["rev-parse", "HEAD"]);
    let digest = "b".repeat(64);
    write(
        &home.join("docker"),
        &format!("#!/bin/sh\n[ \"$1\" != image ] || echo golang@sha256:{digest}\n"),
    );
    std::fs::set_permissions(home.join("docker"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let cases = format!(
        "*'api repos/you/runs --jq'*) echo you/runs 2 main you/runs 2 ;;\n\
         *'api repos/other/project --jq .default'*) echo main ;;\n\
         *'api repos/other/project --jq'*) echo other/project 9 main false ;;\n\
         *'api repos/you/project --jq'*) echo you/project 5 main other/project 9 ;;\n\
         *'api repos/other/project/compare/main...you:project:main'*) echo {commit} ;;\n"
    );
    let plan = |project: &str| {
        let facts = [
            ("GITHUB_REPOSITORY", "you/runs"),
            ("GITHUB_REF_NAME", "main"),
            ("PROJECT", project),
            ("WORK", "7"),
            ("ANSWER", ""),
            ("REHEARSE", "false"),
        ];
        let output = script(home, "contribute/plan", &["run"], &cases, &facts);
        assert!(!output.status.success());
        let first = script(home, "contribute/first", &["run"], "", &facts);
        assert!(first.status.success(), "{first:?}");
        [output.stderr, first.stdout].map(|text| String::from_utf8(text).unwrap())
    };
    // The repository for the runs is no project itself.
    let [problem, text] = plan("");
    assert!(
        problem.contains("enter the project") && text.is_empty(),
        "{problem} {text}"
    );
    let [problem, text] = plan("https://github.com/other/project/");
    assert!(
        problem.contains("neither has you/runs for it, so see the summary"),
        "{problem}"
    );
    assert!(text.starts_with("`other/project` has no rules for agents, so here are some"));
    assert!(
        text.contains(&format!("image = \"golang:1@sha256:{digest}\"")),
        "{text}"
    );
    let link = "/you/runs/new/main?filename=.github%2Fdonagent%2Fother%2Fproject.toml&value=";
    assert!(text.contains(link) && !text.contains("If You Maintain"));

    // Some projects give nothing away.
    git(&project, &["rm", "--quiet", "go.mod"]);
    git(
        &project,
        &[
            "commit",
            "--quiet",
            "--no-verify",
            "--allow-empty",
            "-m",
            "y",
        ],
    );
    let commit = git(&project, &["rev-parse", "HEAD"]);
    std::fs::remove_dir_all(home.join("run/files")).unwrap();
    let first = json!({"project": "other/project", "commit": commit}).to_string();
    write(&home.join("run/first.json"), &first);
    let output = script(home, "contribute/first", &["run"], "", &[]);
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(
        output.status.success() && text.contains("none to suggest"),
        "{text}"
    );
}

#[test]
fn rules_that_a_contributor_brings_have_to_work_first() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let plan = json!({"repository": {"name": "other/project"}, "policy": {
        "environment": {"image": "a", "test": "make test", "variables": {}},
        "limits": {"minutes": 1},
    }});
    write(&home.join("run/plan.json"), &plan.to_string());
    write(&home.join("run/files/a.txt"), "one\n");
    let docker = home.join("docker");
    // The tests leave files, which the agent must not find.
    let tests = |command: &str| {
        write(
            &docker,
            &format!("#!/bin/sh\n[ \"$1\" = run ] || exit 0\ncd run/try && {command}\n"),
        );
        std::fs::set_permissions(&docker, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    // Without a setup, there is no home yet.
    tests("echo two >files/a.txt");
    let output = script(home, "contribute/try", &["run"], "", &[]);
    assert!(output.status.success(), "{output:?}");
    // Go locks the directories of its modules.
    let modules = home.join("run/home/modules");
    write(&modules.join("tool"), "x");
    std::fs::set_permissions(&modules, std::fs::Permissions::from_mode(0o555)).unwrap();
    for (code, passes) in [(0, true), (1, false)] {
        tests(&format!("cp home/modules/tool files/a.txt && exit {code}"));
        let output = script(home, "contribute/try", &["run"], "", &[]);
        assert_eq!(output.status.success(), passes, "{output:?}");
        let printed = String::from_utf8(output.stdout).unwrap();
        assert_eq!(
            printed.contains("::error::The tests of other/project fail"),
            !passes
        );
        let text = std::fs::read_to_string(home.join("run/files/a.txt")).unwrap();
        assert_eq!(text, "one\n");
        assert_eq!(home.join("run/try").exists(), !passes);
    }
    for name in ["run/home/modules", "run/try/home/modules"] {
        std::fs::set_permissions(home.join(name), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}
