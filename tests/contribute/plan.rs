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
fn a_project_without_rules_gets_some_for_the_run() {
    if !ready() {
        return;
    }
    let mut sample = Sample::new();
    sample.work = "https://github.com/other/project/issues/7";
    let home = sample.home.path().to_owned();
    let project = home.join("other/project.git");
    write(&project.join("go.mod"), "module x\n\ngo 1.26\n");
    git(&project, &["init", "--quiet", "--initial-branch=main"]);
    let commit = |project: &Path| {
        git(project, &["add", "--all"]);
        git(project, &["commit", "--quiet", "--no-verify", "-m", "x"]);
        git(project, &["rev-parse", "HEAD"])
    };
    let digest = "b".repeat(64);
    let docker = format!("#!/bin/sh\n[ \"$1\" != buildx ] || echo sha256:{digest}\n");
    program(&home.join("docker"), &docker);
    // Its maintainers know no label for agents.
    let named = std::fs::read_to_string(home.join("named.json")).unwrap();
    write(
        &home.join("named.json"),
        &named.replace("donagent", "Help Wanted"),
    );
    let usual = sample.cases.clone();
    let cases = |commit: &str| {
        format!(
            "*'repos/other/project/commits/main'*) echo {commit} ;;\n\
             *'api repos/you/runs --jq def'*) echo you/runs 2 all main you/runs 2 all ;;\n\
             *'operationName=Named'*' talk=50'*) cat named.json ;;\n\
             *guides.graphql*) echo '{{\"data\": {{\"repository\": {{}}}}}}' ;;\n{usual}"
        )
    };
    sample.cases = cases(&commit(&project));
    let made = sample.plan("you/runs", "", "").unwrap();
    assert_eq!(
        (&made["guest"], &made["way"]),
        (&json!(true), &json!("send"))
    );
    let image = format!("golang:1@sha256:{digest}");
    assert_eq!(made["policy"]["environment"]["image"], json!(image));
    let summary = std::fs::read_to_string(home.join("run/summary.md")).unwrap();
    let headings: Vec<_> = summary
        .lines()
        .filter(|line| line.starts_with("## "))
        .collect();
    let expected = [
        "## Planned run",
        "## What the project says about AI",
        "## Rules of this run",
        "## Task",
    ];
    assert_eq!(headings, expected);
    let link = "/you/runs/new/main?filename=.github%2Fdonagent%2Fother%2Fproject.toml&value=";
    assert!(summary.contains(link) && !summary.contains("If You Maintain"));

    // The repository for the runs is no project itself.
    sample.work = "7";
    let problem = sample.plan("you/runs", "", "").unwrap_err();
    assert!(problem.contains("enter the project"), "{problem}");
    // Some projects give nothing away.
    std::fs::remove_dir_all(home.join("run/files")).unwrap();
    std::fs::rename(project.join("go.mod"), project.join("x")).unwrap();
    sample.cases = cases(&commit(&project));
    let problem = sample.plan("you/runs", "other/project", "").unwrap_err();
    let parts = [
        "nothing in the root",
        "keep them in you/runs as .github/donagent/other/project.toml",
    ];
    assert!(parts.iter().all(|part| problem.contains(part)), "{problem}");
}

/// What GitHub knows about a project with an issue for agents and for machines, and about a fork of it.
struct Sample {
    home: tempfile::TempDir,
    cases: String,
    /// What the contributor writes into the form as the work.
    work: &'static str,
}

/// The newest commit of the project, and the newest one that the fork has as well.
const COMMITS: [&str; 2] = [
    "dddddddddddddddddddddddddddddddddddddddd",
    "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee",
];

impl Sample {
    fn new() -> Self {
        let home = tempfile::tempdir().unwrap();
        prepare(home.path());
        let work: Value = serde_json::from_str(include_str!("../rehearsal/work.json")).unwrap();
        let mut issue = work[1].clone();
        let offer = issue["timelineItems"]["nodes"][0].clone();
        let mut other = offer.clone();
        other["label"]["name"] = json!("compute");
        issue["labels"]["nodes"] = json!([{"name": "donagent"}, {"name": "compute"}]);
        issue["timelineItems"]["nodes"] = json!([offer, other]);
        let named = json!({"data": {"repository": {"issueOrPullRequest": issue}}});
        write(&home.path().join("named.json"), &named.to_string());
        let [newest, shared] = COMMITS;
        let cases = format!(
            "*'api repos/you/project --jq .parent'*) echo other/project ;;\n\
             *'api repos/you/runs --jq .parent'*) echo you/runs ;;\n\
             *'api repos/other/project --jq .default_branch'*) echo main ;;\n\
             *'api repos/other/project --jq'*|*'api repos/older/name --jq'*) jq --raw-output \"$4\" project.json ;;\n\
             *'api repos/you/project --jq'*) jq --raw-output \"$4\" fork.json ;;\n\
             *'repos/other/project/commits/main'*) echo {newest} ;;\n\
             *'repos/other/project/compare/main...you:project:main'*) echo {shared} ;;\n\
             *'repos/other/project/contents/.github/donagent.toml?ref='*) [ ! -e donagent.toml ] && echo 'HTTP 404' >&2 && exit 1; cat donagent.toml ;;\n\
             *'operationName=Named'*' talk=0'*) cat named.json ;;\n\
             *'operationName=Waiting'*|*matching-refs*|*'actions/runs?event='*) ;;\n"
        );
        let work = "7";
        let sample = Self { home, cases, work };
        sample.settings(&json!({}));
        sample
    }

    /// Writes what else GitHub says about the project.
    fn settings(&self, more: &Value) {
        let mut project = json!({"full_name": "other/project", "id": 9, "default_branch": "main"});
        for (name, value) in more.as_object().unwrap() {
            project[name] = value.clone();
        }
        let fork = json!({"full_name": "you/project", "id": 5, "default_branch": "main", "parent": project});
        for (name, value) in [("project.json", &project), ("fork.json", &fork)] {
            write(&self.home.path().join(name), &value.to_string());
        }
    }

    fn policy(&self, submit: bool) {
        let digest = "b".repeat(64);
        let text = format!(
            "submit = {submit}\n[environment]\nimage = \"sample@sha256:{digest}\"\ntest = \"make test\"\n[jobs.count]\nlabel = \"compute\"\npaths = [\"count.txt\"]\nrun = \"make count\"\ncheck = \"make check\"\nelsewhere = true\n"
        );
        write(&self.home.path().join("donagent.toml"), &text);
    }

    fn plan(&self, runs: &str, project: &str, answer: &str) -> Result<Value, String> {
        self.request(runs, project, answer, "")
    }

    fn request(
        &self,
        runs: &str,
        project: &str,
        answer: &str,
        provider: &str,
    ) -> Result<Value, String> {
        let (agent, model) = if answer.is_empty() && provider.is_empty() {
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
            ("WORK", self.work),
            ("PROVIDER", provider),
            ("EFFORT", "high"),
            ("TOKENS", "100000"),
            ("DAILY_TOKENS", "100000"),
            ("KEEP", "5"),
            ("REHEARSE", "false"),
        ];
        let home = self.home.path();
        let output = script(home, "contribute/plan", &["run"], &self.cases, &facts);
        if !output.status.success() {
            return Err(String::from_utf8(output.stderr).unwrap());
        }
        let text = std::fs::read_to_string(home.join("run/plan.json")).unwrap();
        Ok(serde_json::from_str(&text).unwrap())
    }
}

#[test]
fn automatic_search_finds_ordinary_issues_without_a_label() {
    if !ready() {
        return;
    }
    let mut sample = Sample::new();
    sample.work = "";
    sample.policy(true);
    let home = sample.home.path();
    let path = home.join("donagent.toml");
    let policy = std::fs::read_to_string(&path).unwrap();
    write(&path, &format!("require_label = false\n{policy}"));
    sample.cases += r#"
        *'operationName=Found'*'is:issue label:'*) exit 1 ;;
        *'operationName=Found'*'is:issue no:assignee -linked:pr'*)
          jq '{data:{search:{nodes:[.data.repository.issueOrPullRequest | .labels.nodes=[] | .timelineItems.nodes=[]]}}}' named.json ;;
        *'operationName=Found'*) echo '{"data":{"search":{"nodes":[]}}}' ;;
    "#;
    let made = sample.plan("you/runs", "other/project", "").unwrap();
    assert_eq!(made["task"]["number"], 7);
    let summary = std::fs::read_to_string(home.join("run/summary.md")).unwrap();
    assert!(summary.contains("You can start without maintainer approval"));
}

#[test]
fn a_run_pushes_only_to_a_fork_that_the_contributor_names() {
    if !ready() {
        return;
    }
    let sample = Sample::new();
    // The project is a fork itself, but one of someone else, and so nothing about its parent matters.
    let parent = json!({"full_name": "third/project", "id": 8, "has_pull_requests": false});
    sample.settings(&json!({"parent": parent}));
    let [newest, shared] = COMMITS;
    let project = "other/project";
    let link = "https://github.com/other/project";
    for (submit, runs, asked, answer, way, fork, base) in [
        (false, "you/runs", project, "", "send", project, newest),
        (true, "you/runs", link, "", "submit", project, newest),
        // A fork that runs its own copy of the workflow stands for the project.
        (false, "you/project", "", "", "send", project, newest),
        // Even where the project opens pull requests, people can go through their fork.
        (
            true,
            "you/runs",
            "you/project",
            "",
            "push",
            "you/project",
            shared,
        ),
        (
            true,
            "you/runs",
            project,
            "found",
            "send",
            "you/project",
            shared,
        ),
        (
            false,
            "you/runs",
            "you/project",
            "found",
            "send",
            "you/project",
            shared,
        ),
        (
            true,
            "you/project",
            "",
            "found",
            "send",
            "you/project",
            shared,
        ),
    ] {
        sample.policy(submit);
        let made = sample.plan(runs, asked, answer).unwrap();
        let found = (&made["way"], &made["fork"], &made["base"]);
        assert_eq!(
            found,
            (&json!(way), &json!(fork), &json!(base)),
            "{runs} {asked} {answer}"
        );
        assert_eq!(made["repository"], json!({"name": project, "id": 9}));
        let summary = std::fs::read_to_string(sample.home.path().join("run/summary.md")).unwrap();
        assert_eq!(summary.contains("`/donagent submit`"), way == "submit");
        assert_eq!(summary.contains("run `send`"), way == "send");
        assert_eq!(summary.contains("| Fork token |"), way == "push");
    }

    event(sample.home.path(), true);
    let problem = sample.plan("you/runs", project, "").unwrap_err();
    assert!(problem.contains("you/runs is private"), "{problem}");
}

#[test]
fn a_link_names_the_work_and_its_project() {
    if !ready() {
        return;
    }
    let mut sample = Sample::new();
    sample.policy(true);
    for (asked, work, expected) in [
        (
            "",
            "https://github.com/other/project/issues/7",
            Ok("submit"),
        ),
        ("", "Other/project#7, github", Err("or by their links")),
        ("", "other/project#7, #8", Ok("submit")),
        (
            "other/project",
            "https://github.com/other/project/pull/7/files#x https://github.com/Other/Project/issues/8?y",
            Ok("submit"),
        ),
        ("you/project", "other/project#7", Ok("push")),
        ("https://github.com/older/name.git", "7", Ok("submit")),
        (
            "you/project",
            "you/project#7",
            Err("work of you/project, but the project is other/project"),
        ),
        (
            "",
            "other/project#7 third/project#7",
            Err("only one project"),
        ),
        ("", "third/..#7", Err("name the project as in owner/name")),
        ("other/project", "7;8", Err("or by their links")),
    ] {
        sample.work = work;
        match (sample.plan("you/runs", asked, ""), expected) {
            (Ok(made), Ok(way)) => {
                assert_eq!(made["way"], json!(way), "{asked} {work}");
                assert_eq!(made["repository"]["name"], json!("other/project"));
            }
            (Err(problem), Err(reason)) => assert!(problem.contains(reason), "{problem}"),
            (found, _) => panic!("{asked} {work}: {found:?}"),
        }
    }
}

#[test]
fn whoever_brings_the_rules_reads_first_what_the_project_says_about_ai() {
    if !ready() {
        return;
    }
    let mut sample = Sample::new();
    sample.policy(true);
    let home = sample.home.path().to_owned();
    let summary = |sample: &Sample| {
        let made = sample.plan("you/runs", "other/project", "").unwrap();
        assert_eq!(made["way"], json!("send"));
        assert!(!made["prompt"].to_string().contains("Ask us first"));
        std::fs::read_to_string(home.join("run/summary.md")).unwrap()
    };
    // The policy moves from the project to the contributor.
    std::fs::rename(home.join("donagent.toml"), home.join("rules.toml")).unwrap();
    sample.cases = format!(
        "*'repos/you/runs/contents/.github/donagent/other/project.toml?ref='*) cat rules.toml ;;\n\
         *'operationName=Named'*' talk=50'*) cat named.json ;;\n\
         *guides.graphql*' owner=other '*' name=project'*) cat guides.json ;;\n{}",
        sample.cases
    );
    let guides = json!({"data": {"repository": {"policy": {"text": "Ask us first."}}}});
    write(&home.join("guides.json"), &guides.to_string());
    let text = summary(&sample);
    let (plan, rest) = text
        .split_once("\n## What the project says about AI\n")
        .unwrap();
    let (guides, task) = rest.split_once("\n## Task\n").unwrap();
    assert!(plan.starts_with("## Planned run\n"));
    assert!(plan.contains("The project has no Donagent policy"));
    assert!(guides.contains("\nAsk us first.\n"), "{guides}");
    assert!(!task.contains("Ask us first."));

    // A run does not depend on them.
    std::fs::remove_file(home.join("guides.json")).unwrap();
    let text = summary(&sample);
    assert!(text.contains("did not show the guides") && text.starts_with("## Planned run\n"));
}

#[test]
fn no_run_starts_where_nobody_could_open_the_pull_request() {
    if !ready() {
        return;
    }
    let sample = Sample::new();
    let project = "other/project";
    let few = json!({"pull_request_creation_policy": "collaborators_only"});
    let none = json!({"has_pull_requests": false, "pull_request_creation_policy": "all"});
    let closed = "the project lets only its collaborators open pull requests";
    for (settings, submit, runs, asked, answer, expected) in [
        (&few, false, "you/runs", project, "", Err(closed)),
        // The project opens it, but an answer from elsewhere and a fork of one's own go another way.
        (&few, true, "you/runs", project, "", Ok("submit")),
        (&few, true, "you/runs", project, "found", Err(closed)),
        (&few, true, "you/runs", "you/project", "", Err(closed)),
        // Only a collaborator can start a run in the project.
        (&few, false, project, "", "", Ok("send")),
        (
            &none,
            true,
            "you/runs",
            project,
            "",
            Err("other/project takes no pull requests"),
        ),
        // A setting of the future may shut people out as well.
        (
            &json!({"pull_request_creation_policy": "x"}),
            false,
            "you/runs",
            project,
            "",
            Err(closed),
        ),
    ] {
        sample.settings(settings);
        sample.policy(submit);
        match (sample.plan(runs, asked, answer), expected) {
            (Ok(made), Ok(way)) => assert_eq!(made["way"], json!(way), "{settings} {runs}"),
            (Err(problem), Err(reason)) => assert!(problem.contains(reason), "{problem}"),
            (found, _) => panic!("{settings} {submit} {runs} {asked} {answer}: {found:?}"),
        }
    }
    // Rules for a project that nobody can help are of no use.
    sample.settings(&few);
    std::fs::remove_file(sample.home.path().join("donagent.toml")).unwrap();
    let problem = sample.plan("you/runs", project, "").unwrap_err();
    assert!(problem.contains("lets only its collaborators"), "{problem}");
    assert!(!sample.home.path().join("run/files").exists());
}

mod answer;
mod tdx;
