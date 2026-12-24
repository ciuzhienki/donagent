//! Checks the scripts that judge open pull requests again after the policy has changed.
use std::{
    os::unix::fs::PermissionsExt as _,
    path::Path,
    process::{Command, Output},
};

const HEAD: &str = "cccccccccccccccccccccccccccccccccccccccc";

/// Whether jq is there. The image in which agents work has none. Their changes cannot reach these scripts, and CI has it.
fn ready() -> bool {
    let found = Command::new("jq").arg("--version").output().is_ok();
    assert!(found || std::env::var_os("CI").is_none(), "jq is missing");
    found
}

/// Runs a script with a stand-in for the program of GitHub, whose cases a test chooses.
fn script(
    home: &Path,
    name: &str,
    arguments: &[&str],
    cases: &str,
    facts: &[(&str, &str)],
) -> Output {
    let program = home.join("gh");
    let text = format!(
        "#!/bin/sh\ncase \"$*\" in\n{cases}*--method*) echo \"$*\" >>calls.txt ;;\n*) echo \"HTTP 404: $*\" >&2; exit 1 ;;\nesac\n"
    );
    std::fs::write(&program, text).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(home.join("calls.txt"), "").unwrap();
    let path = format!("{}:{}", home.display(), std::env::var("PATH").unwrap());
    Command::new(format!("{}/scripts/{name}", env!("CARGO_MANIFEST_DIR")))
        .args(arguments)
        .env("PATH", path)
        .env("GITHUB_REPOSITORY", "example/sample")
        .env("GITHUB_SHA", HEAD)
        .env("GITHUB_RUN_ID", "1")
        .env("GITHUB_SERVER_URL", format!("file://{}", home.display()))
        .envs(facts.iter().copied())
        .current_dir(home)
        .output()
        .unwrap()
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

/// Puts the program into the directory of a run, with a policy that names the tests.
fn program(run: &Path) {
    std::fs::create_dir_all(run.join("bin")).unwrap();
    std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_donagent"), run.join("bin/donagent")).unwrap();
    let policy = format!(
        "tests = [\"tests/\"]\n[environment]\nimage = \"a@sha256:{}\"\ntest = \"true\"\n",
        "a".repeat(64)
    );
    std::fs::write(run.join("donagent.toml"), policy).unwrap();
}

#[test]
fn every_open_pull_request_gets_a_new_grade() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let list = "*pulls?state=open*) printf '7 a\\n8 b\\n' ;;\n";
    let held = script(home, "regrade", &["--hold"], list, &[]);
    assert!(held.status.success(), "{held:?}");
    let calls = std::fs::read_to_string(home.join("calls.txt")).unwrap();
    for commit in ["a", "b"] {
        let call = format!("statuses/{commit} -f state=pending -f context=donagent/evidence");
        assert!(calls.contains(&call), "{calls}");
    }

    // One without a new grade does not keep the others from theirs, and the run fails.
    std::fs::create_dir_all(home.join("run/bin")).unwrap();
    std::fs::write(home.join("run/donagent.toml"), "").unwrap();
    let graded = script(home, "regrade", &["run"], list, &[]);
    assert!(!graded.status.success());
    let error = String::from_utf8(graded.stderr).unwrap();
    assert!(error.contains("no new grade for 7 8"), "{error}");

    let none = "*pulls?state=open*) ;;\n";
    assert!(
        script(home, "regrade", &["run"], none, &[])
            .status
            .success()
    );
}

#[test]
fn a_grade_under_an_older_policy_is_replaced() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    std::fs::create_dir_all(home.join("run/bin")).unwrap();
    std::os::unix::fs::symlink(
        env!("CARGO_BIN_EXE_donagent"),
        home.join("run/bin/donagent"),
    )
    .unwrap();
    let image = format!("a@sha256:{}", "a".repeat(64));
    let policy =
        |more: &str| format!("{more}\n[environment]\nimage = \"{image}\"\ntest = \"true\"\n");
    std::fs::write(home.join("run/donagent.toml"), policy("")).unwrap();
    std::fs::write(home.join("now.toml"), policy("ordinary = false")).unwrap();
    let pull = serde_json::json!({"data": {"repository": {"databaseId": 1, "visibility": "PUBLIC", "defaultBranchRef": {"name": "main"}, "pullRequest": {
        "headRefOid": HEAD, "headRefName": "topic", "labels": {"nodes": []}, "author": {"databaseId": 3},
        "commits": {"totalCount": 1, "nodes": [{"commit": {"oid": HEAD, "tree": {"oid": "t"}, "parents": {"nodes": [{"oid": "b", "tree": {"oid": "s"}}]}}}]},
    }}}});
    std::fs::write(home.join("pull.json"), pull.to_string()).unwrap();
    let cases = "*graphql*) cat pull.json ;;\n*donagent.toml*) cat now.toml ;;\n*comments*) cat comments.json ;;\n*--input*) cat >>calls.txt ;;\n*/statuses?*) ;;\n";
    let facts = [("WORKFLOW_SHA", HEAD)];
    let old = "<!-- donagent evidence -->\nrecorded: m, 5 tokens, tests passed\n<!-- donagent runs [{\"run\":1}] -->\n\n| Commit |\n| --- |\n| old |\n\n- more\n\n## Changes to tests\n\n| more |\n";
    let comments =
        serde_json::json!([[{"id": 1, "user": {"login": "github-actions[bot]"}, "body": old}]]);
    std::fs::write(home.join("comments.json"), comments.to_string()).unwrap();
    let output = script(home, "intake", &["run", "7"], cases, &facts);
    assert!(output.status.success(), "{output:?}");
    let calls = std::fs::read_to_string(home.join("calls.txt")).unwrap();
    let last = calls.rfind("\"failure\"").unwrap();
    assert!(calls.find("\"success\"").unwrap() < last, "{calls}");

    // What an earlier grade found stays, however often the next ones find nothing.
    for _ in 0..2 {
        let comment = std::fs::read_to_string(home.join("run/comment.md")).unwrap();
        assert!(comment.contains("nothing proves it"), "{comment}");
        let (_, earlier) = comment.split_once("## Earlier evidence\n").unwrap();
        assert!(
            earlier.contains("| old |") && !earlier.contains("more"),
            "{earlier}"
        );
        let comments = serde_json::json!([[{"id": 1, "user": {"login": "github-actions[bot]"}, "body": comment}]]);
        std::fs::write(home.join("comments.json"), comments.to_string()).unwrap();
        assert!(
            script(home, "intake", &["run", "7"], cases, &facts)
                .status
                .success()
        );
    }
}

#[test]
fn a_repeated_test_gets_the_files_of_the_merge() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let project = home.join("example/sample.git");
    std::fs::create_dir_all(&project).unwrap();
    git(&project, &["init", "--quiet", "--initial-branch=main"]);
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

    let change = |arguments: &[&str]| script(home, "preflight/change", arguments, "", &[]);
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
    assert!(there("b.txt") && there("cache") && !there("a.txt"));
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
    git(&project, &["init", "--quiet", "--initial-branch=main"]);
    let save = |files: &[(&str, &str)]| {
        for (name, text) in files {
            std::fs::write(project.join(name), text).unwrap();
        }
        git(&project, &["add", "--all"]);
        git(&project, &["commit", "--quiet", "--no-verify", "-m", "x"]);
        git(&project, &["rev-parse", "HEAD"])
    };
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
        let output = script(home, "preflight/change", arguments, "", &[]);
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    let text = |name: &str| std::fs::read_to_string(run.join("files").join(name)).ok();
    for (commit, expected) in [(&both, "tests=true\n"), (&code, ""), (&tests, "")] {
        assert_eq!(change(&["run", commit]), expected);
    }
    assert_eq!(change(&["run", &both, "--tests"]), "");
    let found = ["a.txt", "tests/a.txt", "tests/b.txt", "tests/*\n.txt"].map(text);
    let found = found.each_ref().map(Option::as_deref);
    assert_eq!(found, [Some("old"), Some("new"), None, Some("new")]);
    change(&["run", &tests, "--tests"]);
    assert_eq!(text("tests/a.txt").as_deref(), Some("new"));
}

#[test]
fn a_report_tells_what_the_tests_did_alone() {
    if !ready() {
        return;
    }
    let digest = "a".repeat(64);
    for (before, expected) in [
        ("", None),
        ("true", Some("passed")),
        ("false", Some("failed")),
    ] {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        // It stops where it would grade, since there is no policy.
        let facts = [
            ("HEAD", HEAD),
            ("DIGEST", digest.as_str()),
            ("PASSED", "true"),
            ("BEFORE", before),
        ];
        std::fs::create_dir(home.join("run")).unwrap();
        script(home, "preflight/report", &["run", "7"], "", &facts);
        let calls = std::fs::read_to_string(home.join("calls.txt")).unwrap();
        assert!(calls.contains("state=success -f context=donagent/tests"));
        let found = calls.lines().find(|call| call.contains("donagent/before"));
        assert_eq!(found.is_some(), expected.is_some(), "{calls}");
        if let (Some(found), Some(expected)) = (found, expected) {
            let end = format!("the changed tests {expected} -f target_url");
            assert!(found.contains("state=success") && found.contains(&end));
        }
    }
}

#[test]
fn only_an_approved_version_passes() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let other = "d".repeat(40);
    let intake = |pin: &str| {
        format!(
            "*intake.yml*) echo '    uses: ciuzhienki/donagent/.github/workflows/intake.yml@{pin} # x' ;;\n"
        )
    };
    for (cases, listed, passes) in [
        (intake(HEAD), "", true),
        (intake(&other), "", false),
        (intake(&other), HEAD, true),
        // A branch could mean any commit, and without Intake nobody asks.
        (intake("main"), "", true),
        (String::new(), "", true),
        (
            "*intake.yml*) echo 'HTTP 500' >&2; exit 1 ;;\n".into(),
            "",
            false,
        ),
    ] {
        let listed: Vec<_> = [listed]
            .into_iter()
            .filter(|name| !name.is_empty())
            .collect();
        let policy = serde_json::json!({"workflows": listed}).to_string();
        std::fs::write(home.join("policy.json"), policy).unwrap();
        let arguments = ["example/sample", "main", HEAD, "policy.json"];
        let output = script(home, "approved", &arguments, &cases, &[]);
        assert_eq!(output.status.success(), passes, "{cases}: {output:?}");
    }
}
