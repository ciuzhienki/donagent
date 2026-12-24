//! What a run does for the project that a contributor names.
use std::path::Path;

use serde_json::{Value, json};

use crate::{
    git, program,
    scripts::{HEAD, ready, script},
    write,
};

/// Gives the scripts the programs of a run, and what GitHub says about the event.
fn prepare(home: &Path) {
    std::fs::create_dir_all(home.join("run/bin")).unwrap();
    let donagent = env!("CARGO_BIN_EXE_donagent");
    std::os::unix::fs::symlink(donagent, home.join("run/bin/donagent")).unwrap();
    event(home, false);
}

fn event(home: &Path, private: bool) {
    let event = json!({"repository": {"private": private}});
    write(&home.join("event.json"), &event.to_string());
}

#[test]
fn a_project_without_rules_gets_some_to_start_from() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    prepare(home);
    let project = home.join("other/project.git");
    write(&project.join("go.mod"), "module x\n\ngo 1.26\n");
    git(&project, &["init", "--quiet", "--initial-branch=main"]);
    git(&project, &["add", "--all"]);
    git(&project, &["commit", "--quiet", "--no-verify", "-m", "x"]);
    let commit = git(&project, &["rev-parse", "HEAD"]);
    let digest = "b".repeat(64);
    let docker = format!("#!/bin/sh\n[ \"$1\" != image ] || echo golang@sha256:{digest}\n");
    program(&home.join("docker"), &docker);
    let cases = format!(
        "*'api repos/you/runs --jq .parent'*) echo you/runs ;;\n\
         *'api repos/you/runs --jq'*) echo you/runs 2 main you/runs 2 ;;\n\
         *'api repos/other/project --jq'*) echo other/project 9 main other/project 9 ;;\n\
         *'api repos/other/project/commits/main'*) echo {commit} ;;\n"
    );
    let plan = |project: &str| {
        let facts = [
            ("GITHUB_REPOSITORY", "you/runs"),
            ("GITHUB_REF_NAME", "main"),
            ("PROJECT", project),
            ("WORK", "7"),
            ("ANSWER", ""),
            ("REHEARSE", "false"),
            ("GITHUB_EVENT_PATH", "event.json"),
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
fn a_run_pushes_only_to_a_fork_that_the_contributor_names() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    prepare(home);
    let work: Value = serde_json::from_str(include_str!("../rehearsal/work.json")).unwrap();
    let mut issue = work[1].clone();
    let offer = issue["timelineItems"]["nodes"][0].clone();
    let mut other = offer.clone();
    other["label"]["name"] = json!("compute");
    issue["labels"]["nodes"] = json!([{"name": "donagent"}, {"name": "compute"}]);
    issue["timelineItems"]["nodes"] = json!([offer, other]);
    let named = json!({"data": {"repository": {"issueOrPullRequest": issue}}});
    write(&home.join("named.json"), &named.to_string());
    let policy = |submit: bool| {
        let digest = "b".repeat(64);
        let text = format!(
            "submit = {submit}\n[environment]\nimage = \"sample@sha256:{digest}\"\ntest = \"make test\"\n[jobs.count]\nlabel = \"compute\"\npaths = [\"count.txt\"]\nrun = \"make count\"\ncheck = \"make check\"\nelsewhere = true\n"
        );
        write(&home.join("donagent.toml"), &text);
    };
    let [newest, shared] = ["d", "e"].map(|digit| digit.repeat(40));
    let cases = format!(
        "*'api repos/you/project --jq .parent'*) echo other/project ;;\n\
         *'api repos/you/runs --jq .parent'*) echo you/runs ;;\n\
         *'api repos/other/project --jq .default_branch'*) echo main ;;\n\
         *'api repos/other/project --jq'*) echo other/project 9 main third/project 8 ;;\n\
         *'api repos/you/project --jq'*) echo you/project 5 main other/project 9 ;;\n\
         *'repos/other/project/commits/main'*) echo {newest} ;;\n\
         *'repos/other/project/compare/main...you:project:main'*) echo {shared} ;;\n\
         *'repos/other/project/contents/.github/donagent.toml?ref='*) cat donagent.toml ;;\n\
         *'operationName=Named'*) cat named.json ;;\n\
         *'operationName=Waiting'*|*matching-refs*|*'actions/runs?event='*) ;;\n"
    );
    let plan = |runs: &str, project: &str, answer: &str| -> Result<Value, String> {
        let (agent, model) = if answer.is_empty() {
            ("claude", "claude-opus-5-6")
        } else {
            ("compute", "count")
        };
        let facts = [
            ("GITHUB_REPOSITORY", runs),
            ("GITHUB_REF_NAME", "main"),
            ("GITHUB_EVENT_PATH", "event.json"),
            ("GITHUB_EVENT_NAME", "workflow_dispatch"),
            ("GITHUB_ACTOR", "you"),
            ("GITHUB_ACTOR_ID", "3"),
            ("WORKFLOW_SHA", HEAD),
            ("PROJECT", project),
            ("ANSWER", answer),
            ("AGENT", agent),
            ("MODEL", model),
            ("WORK", "7"),
            ("PROVIDER", ""),
            ("EFFORT", "low"),
            ("TOKENS", "100000"),
            ("DAILY_TOKENS", "100000"),
            ("KEEP", "5"),
            ("REHEARSE", "false"),
        ];
        let output = script(home, "contribute/plan", &["run"], &cases, &facts);
        if !output.status.success() {
            return Err(String::from_utf8(output.stderr).unwrap());
        }
        let text = std::fs::read_to_string(home.join("run/plan.json")).unwrap();
        Ok(serde_json::from_str(&text).unwrap())
    };
    for (submit, runs, project, answer, way, fork, base) in [
        (
            false,
            "you/runs",
            "other/project",
            "",
            "send",
            "other/project",
            &newest,
        ),
        (
            true,
            "you/runs",
            "https://github.com/other/project",
            "",
            "submit",
            "other/project",
            &newest,
        ),
        // A fork that runs its own copy of the workflow stands for the project.
        (
            false,
            "you/project",
            "",
            "",
            "send",
            "other/project",
            &newest,
        ),
        // Even where the project opens pull requests, people can go through their fork.
        (
            true,
            "you/runs",
            "you/project",
            "",
            "push",
            "you/project",
            &shared,
        ),
        (
            true,
            "you/runs",
            "other/project",
            "found",
            "send",
            "you/project",
            &shared,
        ),
        (
            false,
            "you/runs",
            "you/project",
            "found",
            "send",
            "you/project",
            &shared,
        ),
        (
            true,
            "you/project",
            "",
            "found",
            "send",
            "you/project",
            &shared,
        ),
    ] {
        policy(submit);
        let made = plan(runs, project, answer).unwrap();
        let found = (&made["way"], &made["fork"], &made["base"]);
        assert_eq!(
            found,
            (&json!(way), &json!(fork), &json!(base)),
            "{runs} {project} {answer}"
        );
        assert_eq!(
            made["repository"],
            json!({"name": "other/project", "id": 9})
        );
    }

    event(home, true);
    let problem = plan("you/runs", "other/project", "").unwrap_err();
    assert!(problem.contains("you/runs is private"), "{problem}");
}
