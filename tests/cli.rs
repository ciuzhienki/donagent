//! Walks through a contribution with the commands that the workflow runs, but without a container.
#![allow(clippy::indexing_slicing, clippy::unwrap_used)]

use std::{
    os::unix::fs::PermissionsExt as _,
    path::Path,
    process::{Command, Output},
};

use serde_json::{Value, json};

#[path = "scripts/again.rs"]
mod again;

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/rehearsal");

fn donagent(home: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_donagent"))
        .args(arguments)
        .current_dir(home)
        .output()
        .unwrap()
}

/// Runs a command that must succeed, and returns what it prints.
fn works(home: &Path, arguments: &[&str]) -> String {
    let output = donagent(home, arguments);
    assert!(
        output.status.success(),
        "{arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn git(directory: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(directory)
        .args(arguments)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn read(path: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

#[test]
fn a_change_goes_from_the_issue_to_the_graded_pull_request() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let files = home.join("files");
    std::fs::create_dir(&files).unwrap();
    std::fs::write(files.join("README.md"), "# Sample\n").unwrap();
    git(&files, &["init", "--quiet"]);
    git(&files, &["add", "--all"]);
    git(
        &files,
        &[
            "-c",
            "user.name=x",
            "-c",
            "user.email=x@localhost",
            "commit",
            "--quiet",
            "--no-verify",
            "-m",
            "x",
        ],
    );
    let base = git(&files, &["rev-parse", "HEAD"]);
    std::fs::rename(files.join(".git"), home.join("base.git")).unwrap();

    let marker = works(home, &["marker", "20260101", "1-1", "used", "250000"]);
    std::fs::write(home.join("artifacts.txt"), marker).unwrap();
    std::fs::write(home.join("branches.txt"), "").unwrap();
    let (policy, work) = (
        format!("{FIXTURES}/donagent.toml"),
        format!("{FIXTURES}/work.json"),
    );
    assert!(works(home, &["policy", &policy]).contains(r#""label":"donagent""#));
    works(
        home,
        &[
            "plan",
            "--policy",
            &policy,
            "--repository=example/sample",
            "--repository-id=1",
            "--work",
            &work,
            "--actor-id=3",
            "--own-id=2",
            "--fork=someone/sample",
            "--branches=branches.txt",
            "--artifacts",
            "artifacts.txt",
            "--base",
            &base,
            "--agent",
            "codex",
            "--model",
            "gpt-5.5-codex",
            "--tokens",
            "300000",
            "--daily-tokens",
            "500000",
            "--day",
            "20260101",
            "--output",
            ".",
        ],
    );
    assert_eq!(read(&home.join("plan.json"))["limits"]["tokens"], 250_000);

    std::fs::write(files.join("answer.txt"), "solved\n").unwrap();
    std::fs::write(home.join("words.txt"), "Wrote the answer.\n").unwrap();
    works(
        home,
        &[
            "pack",
            "--plan",
            "plan.json",
            "--git",
            "base.git",
            "--files",
            "files",
            "--answer",
            "words.txt",
            "--output",
            ".",
        ],
    );
    assert_eq!(
        std::fs::read_to_string(home.join("answer.md")).unwrap(),
        "Wrote the answer."
    );

    let ledger = json!({
        "provider": "openai", "host": "api.openai.com", "sent_effort":"high", "simulated": false, "limits": {"tokens": 250_000, "requests": 300},
        "tokens": 1500, "requests": 1, "refused": 0, "failed": 0, "unmetered": 0,
        "models": [{"requested": "gpt-5.5-codex", "served": "gpt-5.5-codex", "requests": 1, "input": 1000, "cached": 0, "output": 500, "reasoning": 0}],
    });
    std::fs::write(home.join("ledger.json"), ledger.to_string()).unwrap();
    works(
        home,
        &[
            "record",
            "--files",
            ".",
            "--passed",
            "true",
            "--repository-id",
            "1",
            "--run-id",
            "9",
            "--attempt",
            "1",
            "--actor",
            "someone",
            "--actor-id",
            "3",
            "--workflow",
            &base,
        ],
    );

    // The pull request, as GitHub would describe it after someone committed the same files.
    let commit = "c".repeat(40);
    let tree = read(&home.join("change.json"))["tree"].clone();
    let pull = json!({"data": {"repository": {"databaseId": 1, "defaultBranchRef": {"name": "main"}, "pullRequest": {
        "headRefOid": commit, "headRefName": "topic", "labels": {"nodes": []}, "author": {"databaseId": 3},
        "commits": {"totalCount": 1, "nodes": [{"commit": {"oid": commit, "tree": {"oid": tree}, "parents": {"nodes": [{"oid": base, "tree": {"oid": "s"}}]}}}]},
    }}}});
    std::fs::write(home.join("pull.json"), pull.to_string()).unwrap();
    let subjects = works(home, &["subjects", "--pull", "pull.json", "--output", "."]);
    assert_eq!(subjects.split_once(' ').unwrap().0, commit);
    let (subject, change) = (format!("{commit}.txt"), "change.txt");
    assert_eq!(
        std::fs::read(home.join(subject)).unwrap(),
        std::fs::read(home.join(change)).unwrap()
    );

    std::fs::copy(
        home.join("record.json"),
        home.join(format!("{commit}.9.1.record.json")),
    )
    .unwrap();
    let run = json!({
        "id": 9, "event": "workflow_dispatch", "head_branch": "main", "html_url": "https://github.com/example/sample/actions/runs/9",
        "actor": {"id": 3}, "repository": {"id": 1}, "head_repository": {"id": 1},
        "referenced_workflows": [{"path": "ciuzhienki/donagent/.github/workflows/contribute.yml", "sha": base}],
    });
    std::fs::write(home.join("9.run.json"), run.to_string()).unwrap();
    let jobs = json!({"total_count": 1, "jobs": [{"conclusion": "success", "runner_group_id": 0}]});
    std::fs::write(home.join("9.jobs.json"), jobs.to_string()).unwrap();
    std::fs::write(home.join(format!("{commit}.paths")), "answer.txt\n").unwrap();
    works(
        home,
        &[
            "verify",
            "--policy",
            &policy,
            "--pull",
            "pull.json",
            "--proofs",
            ".",
            "--withdrawn",
            "/dev/null",
            "--output",
            ".",
        ],
    );
    let status = read(&home.join("status.json"));
    assert_eq!(
        status["status"]["description"],
        "recorded: gpt-5.5-codex, 1500 tokens, tests passed"
    );
}

#[test]
fn a_replaced_artifact_is_refused() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let restore = |directory: &str, file: &str, hash: &str| {
        Command::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/scripts/contribute/restore"
        ))
        .args([directory, file, hash])
        .envs([("PLAN", "{}"), ("CHANGE", "[]"), ("ANSWER", "\"a\"")])
        .current_dir(home)
        .output()
        .unwrap()
        .status
        .success()
    };
    std::fs::create_dir(home.join("got")).unwrap();
    std::fs::write(home.join("got/change.patch"), "abc").unwrap();
    std::fs::write(home.join("got/plan.json"), "planted").unwrap();
    let hash = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    assert!(restore("run", "got/change.patch", hash));
    let text = |name: &str| std::fs::read_to_string(home.join(name)).unwrap();
    for (name, content) in [
        ("run/change.patch", "abc"),
        ("run/plan.json", "{}\n"),
        ("run/change.json", "[]\n"),
        ("run/answer.json", "\"a\"\n"),
    ] {
        assert_eq!(text(name), content, "{name}");
    }
    for (directory, file, hash) in [
        ("run", "got/change.patch", hash),
        ("other", "got/change.patch", &hash.replace('b', "c")),
        ("empty", "got/change.patch", ""),
        ("lost", "got/programs.tar", hash),
        ("odd", "got/plan.json", hash),
    ] {
        assert!(!restore(directory, file, hash), "{directory}");
    }
}

#[test]
fn text_and_boards_are_checked_from_files() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    std::fs::write(
        home.join("event.json"),
        r#"{"issue": {"title": "todo", "body": ""}}"#,
    )
    .unwrap();
    let policy = format!("{FIXTURES}/donagent.toml");
    works(home, &["check", "--policy", &policy, "event.json"]);
    let text = std::fs::read_to_string(&policy).unwrap();
    std::fs::write(home.join("strict.toml"), format!("text = true\n{text}")).unwrap();
    let output = donagent(home, &["check", "--policy", "strict.toml", "event.json"]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).starts_with("donagent: please use a title"));
    let page = json!({"data": {"repository": {
        "nameWithOwner": "example/sample", "visibility": "PUBLIC", "defaultBranchRef": {"name": "main"}, "pullRequests": {"nodes": []},
    }}});
    std::fs::write(home.join("pulls.json"), json!([page]).to_string()).unwrap();
    let board = works(home, &["board", "--policy", &policy, "pulls.json"]);
    let (first, _) = board.split_once("## Contributors").unwrap();
    assert!(first.contains("bash join --dry-run") && first.contains("Job `solve`"));
    assert!(board.contains("No recorded work yet") && board.contains("example/sample/issues"));
}

#[test]
fn blocked_people_are_shut_out() {
    // The image in which agents work has no jq. Their changes cannot reach this script, and CI has it.
    if Command::new("jq").arg("--version").output().is_err() {
        assert!(std::env::var_os("CI").is_none(), "jq is missing");
        eprintln!("skipped, since jq is missing");
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    // This stands in for the program of GitHub. It writes down each change, and answers the questions from files.
    let program = home.join("gh");
    let script = r#"#!/bin/sh
case "$*" in
*--method*) echo "$*" >>calls.txt ;;
*pulls/12/comments*) cat findings.json ;;
*collaborators/*/permission*) echo '{"permission":"read","user":{"id":7}}' ;;
*donagent-moderation.json*) echo '{}' ;;
*labels=donagent-quality*) echo '[]' ;;
*labels=donagent-blocked*) cat marked.json ;;
*'--state all --label'*) echo '[]' ;;
'pr list'*'--state open'*) echo '[{"number":15,"isCrossRepository":false,"headRefName":"donagent/7/issue-1-2"},{"number":16,"isCrossRepository":true,"headRefName":"donagent/7/issue-1-2"}]' ;;
'api user/7 '*) echo someone ;;
*state=open*) echo '[[{"number":12},{"number":15}]]' ;;
*) exit 1 ;;
esac
"#;
    std::fs::write(&program, script).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", home.display(), std::env::var("PATH").unwrap());
    let codex = "chatgpt-codex-connector[bot]";
    let item = |role: &str| json!({"number": 12, "user": {"login": "someone", "id": 7, "type": "User"}, "author_association": role});
    let opened = |role: &str| json!({"action": "opened", "pull_request": item(role)});
    // A maintainer blocks the person for whom Submit opened a pull request.
    let submitted = |place: u64| {
        json!({"action": "labeled", "pull_request": {
            "number": 12, "user": {"login": "github-actions[bot]", "type": "Bot"}, "author_association": "NONE",
            "head": {"ref": "donagent/7/issue-1-3", "repo": {"id": place}}, "base": {"repo": {"id": 1}},
        }})
    };
    let labeled = |role: &str| json!({"action": "labeled", "issue": item(role)});
    let said = |by: &str, role: &str| json!({"action": "edited", "issue": item(role), "comment": {"user": {"login": by}, "updated_at": "2026-01-01T10:00:00Z"}});
    let finding = |by: &str, title: &str, time: &str| json!([[{"user": {"login": by}, "created_at": time, "body": format!("**<sub>![P0 Badge](https://example.org)</sub>  {title}**\n\nIt leaks a key.")}]]);
    let (block, now) = ("Block the author", "2026-01-01T09:59:57Z");
    let (marked, none) = (json!([{"number": 3}]), json!([]));
    let verdict = finding(codex, block, now);
    // The event, whether an item of the person has the label, the findings, and what gets closed.
    for (event, marked, findings, closed) in [
        (opened("NONE"), &marked, &none, &[12][..]),
        (opened("NONE"), &none, &none, &[]),
        (opened("COLLABORATOR"), &marked, &none, &[]),
        (labeled("CONTRIBUTOR"), &marked, &none, &[12, 15]),
        (submitted(1), &marked, &none, &[12, 15]),
        (submitted(2), &marked, &none, &[]),
        (labeled("OWNER"), &marked, &none, &[]),
        (said(codex, "NONE"), &none, &verdict, &[12, 15]),
        (said(codex, "CONTRIBUTOR"), &none, &verdict, &[]),
        (said("someone", "NONE"), &none, &verdict, &[]),
        (
            said(codex, "NONE"),
            &none,
            &finding("someone", block, now),
            &[],
        ),
        (
            said(codex, "NONE"),
            &none,
            &finding(codex, "Block the author of this cache entry", now),
            &[],
        ),
        // The block that this once brought was lifted since.
        (
            said(codex, "NONE"),
            &none,
            &finding(codex, block, "2026-01-01T09:00:00Z"),
            &[],
        ),
        (json!({"action": "opened"}), &marked, &none, &[]),
    ] {
        std::fs::write(home.join("calls.txt"), "").unwrap();
        for (name, value) in [
            ("event", &event),
            ("marked", marked),
            ("findings", findings),
        ] {
            std::fs::write(home.join(format!("{name}.json")), value.to_string()).unwrap();
        }
        let output = Command::new(concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/block"))
            .envs([
                ("PATH", path.as_str()),
                ("GITHUB_EVENT_PATH", "event.json"),
                ("GITHUB_REPOSITORY", "example/sample"),
            ])
            .current_dir(home)
            .output()
            .unwrap();
        assert!(output.status.success(), "{event}: {output:?}");
        let printed = String::from_utf8(output.stdout).unwrap();
        assert_eq!(
            printed,
            format!("blocked={}\n", !closed.is_empty()),
            "{event}"
        );
        let calls = std::fs::read_to_string(home.join("calls.txt")).unwrap();
        assert!(!calls.contains("issues/16"), "{event}: {calls}");
        for number in [12, 15] {
            for part in [
                format!("issues/{number} -f state=closed"),
                format!("issues/{number}/lock"),
            ] {
                assert_eq!(
                    calls.contains(&part),
                    closed.contains(&number),
                    "{event}: {calls}"
                );
            }
        }
        let labels = !closed.is_empty() && event.get("comment").is_some();
        assert_eq!(
            calls.contains("labels[]=donagent-blocked"),
            labels,
            "{event}: {calls}"
        );
    }
}

#[test]
fn a_project_with_the_other_hash_gets_the_same() {
    again::with_sha_256(&["a_change_goes"]);
}
