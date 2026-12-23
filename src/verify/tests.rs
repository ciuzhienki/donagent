use serde_json::Value;
use tempfile::TempDir;

use super::*;
use crate::{policy::tests::policy, record::sources};

mod models;

const COMMIT: &str = "cccccccccccccccccccccccccccccccccccccccc";
const WORKFLOW_COMMIT: &str = "dddddddddddddddddddddddddddddddddddddddd";

fn record() -> Value {
    json!({
        "repository": {"name": "example/sample", "id": 1}, "base": "b", "task": {"kind": "issue", "number": 7, "sha256": "h"},
        "change": {"tree": "t", "patch": "p", "files": 1, "lines": 2},
        "agent": "agy", "version": "1.6.2", "effort": "low",
        "use": {
            "provider": "gemini", "host": "h", "simulated": false, "limits": {"tokens": 9000, "requests": 9},
            "tokens": 1200, "requests": 2, "refused": 0, "failed": 0, "unmetered": 0,
            "models": [{"requested": "gemini-4-neon", "served": "gemini-4-neon-001", "requests": 2, "input": 1000, "cached": 100, "output": 200, "reasoning": 50}],
        },
        "tests": {"command": "cargo test", "image": "i", "passed": true}, "guest": false,
        "run": {"repository_id": 5, "run_id": 9, "attempt": 1, "actor": "someone", "actor_id": 3, "workflow": WORKFLOW_COMMIT},
    })
}

fn attested(record: &Value) -> Value {
    json!([{"attestation": {}, "verificationResult": {
        "signature": {"certificate": {
            "buildSignerDigest": WORKFLOW_COMMIT, "runnerEnvironment": "github-hosted", "sourceRepositoryIdentifier": "5",
            "runInvocationURI": "https://github.com/someone/sample/actions/runs/9/attempts/1",
        }},
        "statement": {"predicateType": KIND, "predicate": record},
    }}])
}

fn run_facts() -> Value {
    json!({
        "id": 9, "event": "workflow_dispatch", "head_branch": "main", "html_url": "https://github.com/example/sample/actions/runs/9",
        "actor": {"id": 3}, "repository": {"id": 1}, "head_repository": {"id": 1},
        "referenced_workflows": [{"path": "ciuzhienki/donagent/.github/workflows/contribute.yml@refs/heads/main", "sha": WORKFLOW_COMMIT}],
    })
}

/// The jobs of a run whose last one never started, and whose second attempt took over the first job.
fn jobs() -> Value {
    json!({"total_count": 3, "jobs": [
        {"conclusion": "success", "runner_id": 1_000_000_001, "runner_group_id": 0},
        {"conclusion": "skipped", "runner_id": null, "runner_group_id": null},
        {"conclusion": "success", "runner_id": 1_000_000_001, "runner_group_id": null},
    ]})
}

/// The name of the file for a record that an artifact of run 9 held.
fn artifact(number: u64) -> String {
    format!("{COMMIT}.9.{number}.record.json")
}

fn pull() -> Value {
    json!({"data": {"repository": {
        "databaseId": 1, "defaultBranchRef": {"name": "main"},
        "pullRequest": {"headRefOid": COMMIT, "author": {"databaseId": 3}, "commits": {
            "totalCount": 1, "nodes": [{"commit": {"oid": COMMIT, "tree": {"oid": "t"}, "parents": {"nodes": [{"oid": "b", "tree": {"oid": "s"}}]}}}],
        }},
    }}})
}

struct Case {
    home: TempDir,
    policy: Policy,
    workflow: Option<String>,
}

impl Case {
    fn new() -> Self {
        let case = Self {
            home: tempfile::tempdir().unwrap(),
            policy: policy(),
            workflow: None,
        };
        case.write("pull.json", &pull());
        case.write("9.run.json", &run_facts());
        case.write("9.jobs.json", &jobs());
        case
    }

    fn write(&self, name: &str, value: &Value) {
        std::fs::write(self.home.path().join(name), value.to_string()).unwrap();
    }

    /// The state, the description, and the comment.
    fn grade(&self) -> (String, String, String) {
        let path = |name: &str| self.home.path().join(name);
        std::fs::write(
            path("donagent.toml"),
            toml::to_string(&self.policy).unwrap(),
        )
        .unwrap();
        run(&Options {
            policy: path("donagent.toml"),
            pull: path("pull.json"),
            proofs: path(""),
            workflow: self.workflow.clone(),
            output: path(""),
        })
        .unwrap();
        let status: Value = read(&path("status.json")).unwrap();
        assert_eq!(status["sha"], COMMIT);
        let text = |field: &str| status["status"][field].as_str().unwrap().to_owned();
        (
            text("state"),
            text("description"),
            std::fs::read_to_string(path("comment.md")).unwrap(),
        )
    }
}

#[test]
fn signed_and_kept_records_are_graded() {
    let mut case = Case::new();
    case.policy.workflows = vec![WORKFLOW_COMMIT.into()];
    case.policy.evidence = Evidence::Attested;
    case.write(&format!("{COMMIT}.attested.json"), &attested(&record()));
    let (state, description, summary) = case.grade();
    assert_eq!(
        (state.as_str(), description.as_str()),
        (
            "success",
            "attested: gemini-4-neon-001, 1200 tokens, tests passed"
        )
    );
    assert!(
        summary.contains(
            "runs/9/attempts/1) | Agy 1.6.2 | `gemini-4-neon-001` | 1000 | 100 | 200 | passed |"
        ),
        "{summary}"
    );
    let run = |evidence| Source {
        run: 9,
        attempt: 1,
        evidence,
        tokens: 1200,
    };
    assert_eq!(sources(&summary), [run(Evidence::Attested)]);

    // Without a list of workflows, nobody can tell which one asked for the signature.
    case.policy.workflows.clear();
    case.policy.evidence = Evidence::Reported;
    let (state, description, summary) = case.grade();
    assert_eq!(
        (state.as_str(), description.as_str()),
        (
            "success",
            "reported: gemini-4-neon-001, 1200 tokens, tests passed"
        )
    );
    assert!(summary.contains("a changed workflow could"), "{summary}");
    assert_eq!(sources(&summary), [run(Evidence::Reported)]);
    case.policy.evidence = Evidence::Recorded;
    assert_eq!(
        case.grade().1,
        "Not accepted: this repository asks for recorded evidence"
    );

    let mut case = Case::new();
    let mut own = record();
    own["run"]["repository_id"] = json!(1);
    // The same change passed only in a second run.
    let mut failed = own.clone();
    failed["tests"]["passed"] = json!(false);
    case.write(&artifact(1), &failed);
    case.write(&artifact(2), &own);
    case.write(&artifact(3), &failed);
    assert_eq!(
        case.grade().1,
        "recorded: gemini-4-neon-001, 1200 tokens, tests passed"
    );
    case.policy.workflows = vec![WORKFLOW_COMMIT.into()];
    case.policy.evidence = Evidence::Attested;
    let (state, description, _) = case.grade();
    assert_eq!(
        (state.as_str(), description.as_str()),
        (
            "failure",
            "Not accepted: this repository asks for attested evidence"
        )
    );
}

#[test]
fn the_commit_that_grades_is_approved_too() {
    let mut case = Case::new();
    case.policy.evidence = Evidence::Attested;
    case.write(&format!("{COMMIT}.attested.json"), &attested(&record()));
    assert_eq!(case.grade().0, "failure");
    case.workflow = Some(WORKFLOW_COMMIT.into());
    let (state, description, _) = case.grade();
    assert_eq!(state, "success", "{description}");
    assert!(description.starts_with("attested: "), "{description}");
    // An older commit counts only if the policy lists it.
    case.workflow = Some(COMMIT.into());
    let (state, description, _) = case.grade();
    assert_eq!(state, "failure");
    assert!(description.contains("is not approved"), "{description}");
    case.policy.workflows = vec![WORKFLOW_COMMIT.into()];
    assert_eq!(case.grade().0, "success");
}

#[test]
fn a_pull_request_without_records_is_like_any_other() {
    let mut case = Case::new();
    let (state, description, _) = case.grade();
    assert_eq!(state, "success");
    assert!(description.contains("like any other"));
    case.policy.evidence = Evidence::Recorded;
    assert_eq!(
        case.grade().1,
        "Not accepted: this repository asks for recorded evidence"
    );
}

#[test]
fn a_forged_or_foreign_record_is_refused() {
    // Changes to the record, to the facts that GitHub gives about a signature, and to the pull request.
    for (file, field, value, reason) in [
        ("record", "/use/simulated", json!(true), "rehearsal"),
        ("record", "/tests/passed", json!(false), "tests failed"),
        ("record", "/guest", json!(true), "rules of the contributor"),
        (
            "record",
            "/use/models/0/requested",
            json!("gemini-3.8-flash"),
            "gemini-3.8-flash is not accepted",
        ),
        (
            "record",
            "/use/models/0/served",
            json!("gemini-3.8-flash"),
            "gemini-3.8-flash answered instead of gemini-4-neon",
        ),
        ("record", "/use/models", json!([]), "no answer"),
        (
            "record",
            "/run/run_id",
            json!(8),
            "another repository or run",
        ),
        (
            "record",
            "/run/attempt",
            json!(2),
            "another repository or run",
        ),
        ("record", "/change/tree", json!("u"), "another change"),
        ("record", "/base", json!("a"), "another change"),
        ("record", "/repository/id", json!(2), "another change"),
        (
            "record",
            "/run/repository_id",
            json!(6),
            "another repository",
        ),
        (
            "signature",
            "/buildSignerDigest",
            json!(COMMIT),
            "not approved",
        ),
        (
            "signature",
            "/runnerEnvironment",
            json!("self-hosted"),
            "machine",
        ),
        (
            "statement",
            "/predicateType",
            json!("https://slsa.dev/provenance/v1"),
            "something else",
        ),
        ("jobs", "/jobs/0/runner_group_id", json!(1), "machine"),
        ("jobs", "/jobs/1/runner_group_id", json!(1), "machine"),
        ("jobs", "/jobs/0/runner_group_id", Value::Null, "machine"),
        ("jobs", "/jobs/1/conclusion", json!("success"), "machine"),
        ("jobs", "/jobs/2/runner_id", json!(21), "machine"),
        ("jobs", "/jobs/2/runner_id", Value::Null, "machine"),
        ("jobs", "/total_count", json!(4), "too many jobs"),
        ("jobs", "/jobs", Value::Null, "does not list the jobs"),
        (
            "pull",
            "/author",
            json!({"databaseId": 4}),
            "work is from someone",
        ),
        ("pull", "/author", Value::Null, "work is from someone"),
    ] {
        let mut case = Case::new();
        case.policy.workflows = vec![WORKFLOW_COMMIT.into()];
        let (mut record, mut pull, mut jobs) = (record(), pull(), jobs());
        if file == "record" {
            *record.pointer_mut(field).unwrap() = value.clone();
        }
        let mut proof = attested(&record);
        let place = match file {
            "signature" => proof.pointer_mut("/0/verificationResult/signature/certificate"),
            "statement" => proof.pointer_mut("/0/verificationResult/statement"),
            "pull" => pull.pointer_mut("/data/repository/pullRequest"),
            "jobs" => Some(&mut jobs),
            _ => None,
        };
        if let Some(place) = place {
            *place.pointer_mut(field).unwrap() = value;
        }
        case.write("pull.json", &pull);
        case.write("9.jobs.json", &jobs);
        case.write(&format!("{COMMIT}.attested.json"), &proof);
        let (state, description, _) = case.grade();
        assert_eq!(state, "failure", "{file} {field}");
        assert!(
            description.contains(reason),
            "{file} {field}: {description}"
        );
    }
}

#[test]
fn a_kept_record_needs_a_run_from_the_default_branch() {
    for (field, value, reason) in [
        ("/head_repository/id", json!(8), "not from this repository"),
        ("/event", json!("pull_request"), "by hand"),
        ("/head_branch", json!("topic"), "by hand"),
        ("/referenced_workflows", json!([]), "did not use"),
        (
            "/referenced_workflows/0/sha",
            json!(COMMIT),
            "is not approved",
        ),
        ("/id", json!(8), "another run or person"),
        ("/actor/id", json!(8), "another run or person"),
    ] {
        let mut case = Case::new();
        case.policy.workflows = vec![WORKFLOW_COMMIT.into()];
        let (mut own, mut facts) = (record(), run_facts());
        own["run"]["repository_id"] = json!(1);
        *facts.pointer_mut(field).unwrap() = value;
        case.write(&artifact(1), &own);
        case.write("9.run.json", &facts);
        let (state, description, _) = case.grade();
        assert_eq!(state, "failure", "{field}");
        assert!(description.contains(reason), "{field}: {description}");
    }
}

/// A commit and its files.
type Point<'a> = (&'a str, &'a str);

/// Adds commits to the pull request, each with its parents.
fn add(pull: &mut Value, commits: &[(Point, &[Point])]) {
    let list = &mut pull["data"]["repository"]["pullRequest"]["commits"];
    for ((oid, tree), parents) in commits {
        let parent = |(oid, tree): &Point| json!({"oid": oid, "tree": {"oid": tree}});
        let parents: Vec<_> = parents.iter().map(parent).collect();
        let node =
            json!({"commit": {"oid": oid, "tree": {"oid": tree}, "parents": {"nodes": parents}}});
        list["nodes"].as_array_mut().unwrap().push(node);
    }
    list["totalCount"] = json!(list["nodes"].as_array().unwrap().len());
}

#[test]
fn a_later_commit_needs_its_own_record() {
    let mut case = Case::new();
    case.policy.workflows = vec![WORKFLOW_COMMIT.into()];
    case.write(&format!("{COMMIT}.attested.json"), &attested(&record()));
    let other = "e".repeat(40);
    let mut pull = pull();
    add(
        &mut pull,
        &[
            ((&other, "u"), &[(COMMIT, "t")]),
            (("f", "v"), &[(COMMIT, "t"), (&other, "u")]),
        ],
    );
    case.write("pull.json", &pull);
    let (state, description, summary) = case.grade();
    assert_eq!(
        (state.as_str(), description.as_str()),
        (
            "success",
            "attested for 1 of 3 commits: gemini-4-neon-001, 1200 tokens, tests passed"
        )
    );
    assert!(summary.contains("| `eeeeeeeeee` | none |"), "{summary}");
    case.policy.evidence = Evidence::Recorded;
    let (state, description, _) = case.grade();
    assert_eq!(
        (state.as_str(), description.as_str()),
        ("failure", "Not accepted: not every commit has a record")
    );

    // A merge has no subject, so nobody can sign for it.
    let output = case.home.path().join("subjects");
    std::fs::create_dir(&output).unwrap();
    subjects(&Subjects {
        pull: case.home.path().join("pull.json"),
        output: output.clone(),
    })
    .unwrap();
    assert_eq!(std::fs::read_dir(&output).unwrap().count(), 2);
    assert_eq!(
        std::fs::read_to_string(output.join(format!("{COMMIT}.txt"))).unwrap(),
        subject(1, "b", "t")
    );

    pull["data"]["repository"]["pullRequest"]["commits"]["totalCount"] = json!(101);
    case.write("pull.json", &pull);
    assert_eq!(
        case.grade().1,
        "Not accepted: the pull request has too many commits to check"
    );
}

#[test]
fn a_second_run_can_go_on_with_a_pull_request() {
    let mut case = Case::new();
    case.policy.workflows = vec![WORKFLOW_COMMIT.into()];
    case.policy.evidence = Evidence::Attested;
    case.write(&format!("{COMMIT}.attested.json"), &attested(&record()));
    let other = "e".repeat(40);
    let mut second = record();
    second["base"] = json!(COMMIT);
    second["change"]["tree"] = json!("u");
    second["run"]["attempt"] = json!(2);
    // Someone started all jobs of the run again, so both changes have its number.
    let proof = attested(&second).to_string();
    let proof = proof.replace("runs/9/attempts/1", "runs/9/attempts/2");
    let proof = serde_json::from_str(&proof).unwrap();
    case.write(&format!("{other}.attested.json"), &proof);
    // The contributor merged the second change into the branch, which adds a commit without files of its own.
    let mut whole = pull();
    let merge: &[Point] = &[(COMMIT, "t"), (&other, "u")];
    add(
        &mut whole,
        &[((&other, "u"), &[(COMMIT, "t")]), (("f", "u"), merge)],
    );
    case.write("pull.json", &whole);
    let (state, description, summary) = case.grade();
    assert_eq!(
        (state.as_str(), description.as_str()),
        (
            "success",
            "attested: gemini-4-neon-001, 2400 tokens, tests passed"
        )
    );
    let runs = sources(&summary).into_iter();
    let runs: Vec<_> = runs.map(|source| (source.run, source.attempt)).collect();
    assert_eq!(runs, [(9, 1), (9, 2)]);
    assert!(!summary.contains("| `f` |"), "{summary}");

    // Merges of two others can hold anything, or undo what one of them did.
    let start: &[Point] = &[("b", "s"), (&other, "u")];
    let later: &[Point] = &[(&other, "u"), ("a", "w")];
    let three: &[Point] = &[(COMMIT, "t"), (&other, "u"), ("a", "w")];
    for (tree, parents, fits) in [
        ("u", start, true),
        ("w", merge, false),
        ("t", merge, false),
        ("s", start, false),
        ("w", later, false),
        ("u", later, false),
        ("u", three, false),
    ] {
        let mut mixed = pull();
        add(
            &mut mixed,
            &[((&other, "u"), &[(COMMIT, "t")]), (("f", tree), parents)],
        );
        case.write("pull.json", &mixed);
        let refused = case.grade().1 == "Not accepted: not every commit has a record";
        assert_eq!(!refused, fits, "{tree} {parents:?}");
    }
}

#[test]
fn a_cell_holds_no_markup() {
    assert_eq!(cell("a`b|c\n<img>"), "`a b\\|c <img>`");
}
