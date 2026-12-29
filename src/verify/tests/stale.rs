//! A policy can change after a run, and then old evidence has to fit the new rules.
use super::*;
use crate::job::tests::offering;

fn graded() -> Case {
    let mut case = Case::new();
    case.policy.workflows = vec![WORKFLOW_COMMIT.into()];
    case.policy.evidence = Evidence::Attested;
    case.workflow = Some(WORKFLOW_COMMIT.into());
    case.write(&format!("{COMMIT}.attested.json"), &attested(&record()));
    case
}

#[test]
fn a_new_policy_refuses_old_work_but_keeps_its_evidence() {
    type Case = (fn(&mut Policy), &'static str);
    let changes: [Case; 6] = [
        (
            |policy| policy.efforts = vec![crate::gate::Effort::Medium],
            "does not accept high effort",
        ),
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
        assert!(comment.contains("- **Origin:** GitHub signed"), "{comment}");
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
    let environment = case.policy.environment(Some("search")).unwrap();
    answer["tests"]["environment"] = json!(environment.digest().unwrap());
    case.policy.jobs.get_mut("search").unwrap().machines.clear();
    case.write(&format!("{COMMIT}.attested.json"), &attested(&answer));
    case.changes(COMMIT, "answers/1.txt\n");
    assert_eq!(case.grade().0, "success");
    case.policy.jobs.get_mut("search").unwrap().paths = vec!["best.txt".into()];
    assert!(case.grade().1.contains("answers/1.txt is not among"));
}

/// The merge of the pull request with a commit of the branch below.
fn merge(base: &str) -> Value {
    json!({"base": base, "head": COMMIT, "tree": "merged"})
}

/// The status that Preflight leaves for a merge in an environment.
pub fn retest(state: &str, alone: &str, merge: &Value, environment: &str) -> Value {
    let merge: Merge = serde_json::from_value(merge.clone()).unwrap();
    let snapshot = merge.snapshot(environment, WORKFLOW_COMMIT);
    json!({"state": state, "description": format!("Tests: {state}, changed tests alone: {alone}, snapshot: {snapshot}")})
}

#[test]
fn repeated_tests_count_for_one_snapshot_only() {
    let mut case = graded();
    let old = case.policy.environment.digest().unwrap();
    assert_eq!(case.grade().0, "success");
    case.policy.environment.setup = "cargo fetch --locked".into();
    let digest = case.policy.environment.digest().unwrap();
    assert_ne!(digest, old);
    assert!(case.grade().1.contains("environment has changed"));

    let (first, second) = (merge("first"), merge("second"));
    for (state, tested, hash, now, passes) in [
        ("success", &first, &digest, Some(&first), true),
        ("success", &first, &old, Some(&first), false),
        // The branch below has moved on, or there are conflicts with it now.
        ("success", &first, &digest, Some(&second), false),
        ("success", &first, &digest, None, false),
        ("failure", &first, &digest, Some(&first), false),
        ("pending", &first, &digest, Some(&first), false),
    ] {
        case.write("tests.json", &retest(state, "unknown", tested, hash));
        case.write("merge.json", now.unwrap_or(&Value::Null));
        let (found, reason, _) = case.grade();
        assert_eq!(found == "success", passes, "{state} {hash} {reason}");
    }
    // A version of Preflight that no longer counts may have had a flaw, also if someone starts it again now.
    case.write("merge.json", &first);
    case.write("tests.json", &retest("success", "unknown", &first, &digest));
    for (workflow, state) in [
        (Some(WORKFLOW_COMMIT), "success"),
        (Some(COMMIT), "failure"),
        (None, "failure"),
    ] {
        case.workflow = workflow.map(Into::into);
        assert_eq!(case.grade().0, state);
    }
    case.workflow = Some(WORKFLOW_COMMIT.into());
    for description in [json!(null), json!("snapshot:"), json!("old words")] {
        case.write("merge.json", &first);
        case.write(
            "tests.json",
            &json!({"state": "success", "description": description}),
        );
        assert_eq!(case.grade().0, "failure");
    }
}

#[test]
fn a_new_failure_counts_even_if_the_record_is_still_good() {
    let case = graded();
    let digest = case.policy.environment.digest().unwrap();
    let (first, second) = (merge("first"), merge("second"));
    case.write("tests.json", &retest("failure", "unknown", &first, &digest));
    // A push to the branch below does not turn a failure into a success.
    for now in [&first, &second] {
        case.write("merge.json", now);
        let (state, description, comment) = case.grade();
        assert_eq!(state, "failure");
        assert!(description.contains("failed when Preflight ran them again"));
        assert!(comment.contains("- **Origin:** GitHub signed"), "{comment}");
    }
    case.write("tests.json", &retest("success", "unknown", &first, &digest));
    assert_eq!(case.grade().0, "success");
    // The same holds for work without a record.
    std::fs::remove_file(case.home.path().join(format!("{COMMIT}.attested.json"))).unwrap();
    assert_eq!(case.grade().0, "success");
    case.write("tests.json", &retest("failure", "unknown", &first, &digest));
    assert_eq!(case.grade().0, "failure");
}

#[test]
fn an_older_record_does_not_tell_its_environment() {
    let case = graded();
    let mut older = record();
    older["tests"]
        .as_object_mut()
        .unwrap()
        .remove("environment");
    case.write(&format!("{COMMIT}.attested.json"), &attested(&older));
    let (state, _, comment) = case.grade();
    assert_eq!(state, "failure");
    assert!(comment.contains("- **Origin:** GitHub signed") && comment.contains("with Preflight"));
}
