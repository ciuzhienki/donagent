//! Follow a prepared answer all the way from an issue link to a branch on a local Git remote.
use std::{collections::HashMap, fs, process::Command};

use super::*;
use crate::{send, start};

fn fork(home: &Path) -> String {
    let files = home.join("run/files");
    write(&files.join("check"), "test \"$(cat count.txt)\" = 7\n");
    git(&files, &["init", "--quiet", "--initial-branch=main"]);
    git(&files, &["add", "check"]);
    git(&files, &["commit", "--quiet", "-m", "Start"]);
    let base = git(&files, &["rev-parse", "HEAD"]);
    git(
        home,
        &[
            "clone",
            "--quiet",
            "--bare",
            "run/files",
            "github/other/project.git",
        ],
    );
    fs::rename(files.join(".git"), home.join("run/base.git")).unwrap();
    git(
        home,
        &["clone", "--quiet", "github/other/project.git", "work"],
    );
    let work = home.join("work");
    git(&work, &["checkout", "-qb", "answer"]);
    write(&work.join("count.txt"), "7\n");
    write(&work.join("notes"), "Keep this outside the answer.\n");
    git(&work, &["add", "."]);
    git(&work, &["commit", "--quiet", "-m", "Found one"]);
    git(
        home,
        &[
            "clone",
            "--quiet",
            "--bare",
            "work",
            "github/you/project.git",
        ],
    );
    base
}

#[test]
fn a_contributor_sends_only_the_answer_to_the_issue_they_chose() {
    contribute(false);
}

#[test]
fn a_contributor_can_sign_the_answer_with_a_registered_machine() {
    if Command::new("ssh-keygen").arg("-?").output().is_err() {
        assert!(std::env::var_os("CI").is_none(), "ssh-keygen is missing");
        return;
    }
    contribute(true);
}

/// A fresh key in the temporary directory, used only to sign a commit on the test machine.
fn register(home: &Path, rules: &str) -> String {
    let created = Command::new("ssh-keygen")
        .current_dir(home)
        .args(["-q", "-t", "ed25519", "-N", "", "-C", "", "-f", "key"])
        .output()
        .unwrap();
    assert!(created.status.success(), "{created:?}");
    let public = fs::read_to_string(home.join("key.pub")).unwrap();
    let job = rules.replace("elsewhere = true", "machines = ['lab']");
    format!(
        "{job}\n[machines.lab]\nowner='you'\nid=3\nkey='{}'\n",
        public.trim()
    )
}

fn contribute(known: bool) {
    if !ready() {
        return;
    }
    let mut sample = Sample::new();
    let home = sample.home.path();
    let run = home.join("run");
    let read = |name: &str| fs::read_to_string(run.join(name)).unwrap();
    start::project(home, start::ISSUE);
    let (ok, text, call) = start::join(
        home,
        &[start::ISSUE, "runs"],
        "6\ncount\nanswer\ny\n",
        start::READY,
    );
    assert!(ok, "{text} {call}");
    let fields: HashMap<_, _> = call
        .trim()
        .split(" -f ")
        .skip(1)
        .map(|word| word.split_once('=').unwrap())
        .collect();
    assert_eq!(fields["agent"], "compute");
    assert_eq!(fields["model"], "count");
    assert_eq!(fields["provider"], "usual");
    assert_eq!(fields["work"], sample.work);
    // Use the real common commit of these two repositories for the plan.
    let base = fork(home);
    sample.cases = sample.cases.replace(COMMITS[1], &base);
    sample.settings(&json!({}));
    sample.policy(false);
    let rules = home.join("donagent.toml");
    let mut policy = fs::read_to_string(&rules)
        .unwrap()
        .replace("make check", "bash check");
    if known {
        policy = register(home, &policy);
    }
    write(&rules, &policy);
    let plan = sample
        .plan("you/runs", fields["project"], fields["answer"])
        .unwrap();
    assert_eq!(plan["base"], base);
    assert_eq!(plan["way"], "send");

    let server = format!("file://{}/github", home.display());
    let step = |name, facts: &[(&str, &str)]| {
        let result = script(home, name, &["run"], "", facts);
        assert!(result.status.success(), "{name} {result:?}");
        String::from_utf8(result.stdout).unwrap()
    };
    let source = [("GITHUB_SERVER_URL", server.as_str())];
    if known {
        let unsigned = script(home, "contribute/compute", &["run"], "", &source);
        assert!(!unsigned.status.success() && !run.join("files/count.txt").exists());
        assert!(
            String::from_utf8(unsigned.stdout)
                .unwrap()
                .contains("has signed commit")
        );
        let work = home.join("work");
        let key = format!("user.signingKey={}", home.join("key").display());
        git(
            &work,
            &[
                "-c",
                "gpg.format=ssh",
                "-c",
                &key,
                "commit",
                "--quiet",
                "--allow-empty",
                "--gpg-sign",
                "-m",
                "Confirm this answer",
            ],
        );
        git(
            &work,
            &["push", "--quiet", "../github/you/project.git", "answer"],
        );
    }
    step("contribute/compute", &source);
    assert_eq!(read("files/count.txt"), "7\n");
    assert!(!run.join("files/notes").exists());
    let pack = Command::new(run.join("bin/donagent"))
        .current_dir(&run)
        .args([
            "pack",
            "--plan",
            "plan.json",
            "--git",
            "base.git",
            "--files",
            "files",
            "--answer",
            "answer.txt",
            "--output",
            ".",
        ])
        .output()
        .unwrap();
    assert!(pack.status.success(), "{pack:?}");
    // The sample check is fixed here. Run it locally in place of the container.
    program(
        &home.join("docker"),
        r#"#!/usr/bin/env bash
[[ $1 == run ]] || exit 0
[[ $* == *'--network none '* && ${!#} == 'bash check' ]] || exit 1
cd run/files && bash check
"#,
    );
    let checked = step("contribute/test", &[]);
    assert_eq!(checked, "passed=true\n");
    let facts = [
        ("PASSED", checked.trim().strip_prefix("passed=").unwrap()),
        ("WORKFLOW_SHA", HEAD),
        ("WORKFLOW_REPOSITORY", "ciuzhienki/donagent"),
        ("GITHUB_REPOSITORY_ID", "8"),
        ("GITHUB_REPOSITORY", "you/runs"),
        ("GITHUB_RUN_ID", "5"),
        ("GITHUB_ACTOR", "you"),
        ("GITHUB_ACTOR_ID", "3"),
        ("GITHUB_SERVER_URL", "https://github.com"),
        ("PROOF", "https://github.com/you/runs/attestations/1"),
    ];
    if known {
        let mut different = plan.clone();
        different["signers"] = json!({});
        write(&run.join("plan.json"), &different.to_string());
        let refused = script(home, "contribute/record", &["run"], "", &facts);
        assert!(!refused.status.success() && !run.join("record.json").exists());
        write(&run.join("plan.json"), &plan.to_string());
    }
    step("contribute/record", &facts);
    let record: Value = serde_json::from_str(&read("record.json")).unwrap();
    assert_eq!(record["machine"], "elsewhere");
    assert!(record["seconds"].is_null());
    if known {
        assert_eq!(record["signer"]["name"], "lab");
        assert_eq!(record["signer"]["key"], plan["signers"]["lab"]);
    } else {
        assert!(record["signer"].is_null());
    }
    write(
        &run.join("answer.json"),
        &json!(read("answer.md")).to_string(),
    );
    let next = step("contribute/publish", &facts);
    assert!(next.contains(&format!("bash send {}", send::RUN)), "{next}");

    // The attestation service is a stand-in. Its subject, predicate, and the patch are the actual outputs.
    write(&home.join("subject.txt"), &read("change.txt"));
    send::proof::from_record(home, &record);
    let publish =
        |args: &[&str], input| send::to(home, "other/project", "you/project", args, input);
    program(&home.join("sleep"), "#!/bin/sh\nexit 0\n");
    let (ok, preview, calls) = publish(&[send::RUN, "--dry-run"], "");
    assert!(
        ok && calls.is_empty() && preview.contains("count.txt"),
        "{preview} {calls}"
    );
    let (ok, sent, calls) = publish(&[send::RUN], "yes\n");
    assert!(
        ok && calls.contains("pr|create|--repo|other/project|"),
        "{sent} {calls}"
    );
    let remote = home.join("github/you/project.git");
    assert_eq!(
        git(&remote, &["rev-parse", "donagent/issue-7-5^{tree}"]),
        record["change"]["tree"]
    );
    assert_eq!(
        git(
            &remote,
            &["diff", "--name-only", &base, "donagent/issue-7-5"]
        ),
        "count.txt"
    );
}
