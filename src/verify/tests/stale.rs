//! A policy can change after a run, and then old evidence has to fit the new rules.
use super::*;
use crate::job::tests::offering;

fn graded() -> Case {
    let mut case = Case::new();
    case.policy.workflows = vec![WORKFLOW_COMMIT.into()];
    case.policy.evidence = Evidence::Attested;
    case.write(&format!("{COMMIT}.attested.json"), &attested(&record()));
    case
}

#[test]
fn a_new_policy_refuses_old_work_but_keeps_its_evidence() {
    type Case = (fn(&mut Policy), &'static str);
    let changes: [Case; 5] = [
        (|policy| policy.limits.files = 1, ""),
        (|policy| policy.limits.lines = 1, "1 files and 2 lines"),
        (
            |policy| policy.deny.push("src/a.rs".into()),
            "agents may not change src/a.rs",
        ),
        (
            |policy| policy.models = vec!["gpt-5.5-codex".into()],
            "gemini-4-neon is not accepted here",
        ),
        (
            |policy| policy.environment.test = "cargo test --all".into(),
            "repeat the tests with Preflight",
        ),
    ];
    for (change, reason) in changes {
        let mut case = graded();
        change(&mut case.policy);
        let (state, description, comment) = case.grade();
        let expected = if reason.is_empty() {
            "success"
        } else {
            "failure"
        };
        assert_eq!(state, expected, "{description}");
        assert!(comment.contains(reason), "{comment}");
        assert!(comment.contains("- **Origin:** proven"), "{comment}");
        let first = comment.strip_prefix(MARK).unwrap().lines().next().unwrap();
        let summary: Summary = first.parse().unwrap();
        assert_eq!(summary.evidence, Evidence::Attested);
    }

    // What is wrong with the origin is wrong under any policy, and nothing counts.
    let case = graded();
    let mut other = record();
    other["run"]["actor_id"] = json!(4);
    case.write(&format!("{COMMIT}.attested.json"), &attested(&other));
    let (state, _, comment) = case.grade();
    assert_eq!(state, "failure");
    assert!(comment.contains("- **Origin:** not to be trusted\n  - "));
    assert!(comment.contains("- **Policy:** the change fits"));
    assert!(comment.starts_with(&format!("{MARK}Not accepted")));
}

#[test]
fn a_change_needs_a_list_of_all_its_files() {
    let case = graded();
    for (paths, state) in [("", "failure"), ("src/a.rs\nsrc/b.rs\n", "success")] {
        case.changes(COMMIT, paths);
        assert_eq!(case.grade().0, state, "{paths}");
    }
    std::fs::remove_file(case.home.path().join(format!("{COMMIT}.paths"))).unwrap();
    assert!(case.grade().1.contains("nobody could tell"));

    let mut case = graded();
    case.policy.jobs = offering().jobs;
    let mut answer = record();
    for field in ["agent", "version", "effort", "use"] {
        answer.as_object_mut().unwrap().remove(field);
    }
    answer["job"] = json!("search");
    answer["machine"] = json!("github");
    answer["seconds"] = json!(1);
    answer["rehearsal"] = json!(false);
    answer["tests"]["command"] = json!("sh check.sh");
    case.policy.jobs.get_mut("search").unwrap().machines.clear();
    case.write(&format!("{COMMIT}.attested.json"), &attested(&answer));
    case.changes(COMMIT, "answers/1.txt\n");
    assert_eq!(case.grade().0, "success");
    case.policy.jobs.get_mut("search").unwrap().paths = vec!["best.txt".into()];
    assert!(case.grade().1.contains("answers/1.txt is not among"));
}

#[test]
fn repeated_tests_count_for_the_environment_of_today_only() {
    let mut case = graded();
    let old = case.policy.environment.digest().unwrap();
    // Newer records have the hash, which also covers the setup and the variables.
    let mut known = record();
    known["tests"]["environment"] = json!(old);
    case.write(&format!("{COMMIT}.attested.json"), &attested(&known));
    assert_eq!(case.grade().0, "success");
    case.policy.environment.setup = "cargo fetch --locked".into();
    let digest = case.policy.environment.digest().unwrap();
    assert_ne!(digest, old);
    assert!(case.grade().1.contains("another environment"));

    for (state, hash, passes) in [
        ("success", &digest, true),
        ("success", &old, false),
        ("failure", &digest, false),
        ("pending", &digest, false),
    ] {
        let description = format!("The tests ran again in the environment {hash}");
        case.write(
            "tests.json",
            &json!({"state": state, "description": description}),
        );
        assert_eq!(case.grade().0 == "success", passes, "{state} {hash}");
    }
    case.write(
        "tests.json",
        &json!({"state": "success", "description": null}),
    );
    assert_eq!(case.grade().0, "failure");
}
