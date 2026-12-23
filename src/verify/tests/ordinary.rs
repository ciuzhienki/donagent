//! What a policy asks of pull requests with and without a record.
use super::*;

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
    assert_eq!(case.grade().0, "success");
    let mut large = pull();
    large["data"]["repository"]["pullRequest"]["commits"]["totalCount"] = json!(101);
    case.write("pull.json", &large);
    assert_eq!(case.grade().0, "success");

    // The branch or the label says that an agent did the work.
    for (field, value) in [
        ("headRefName", json!("donagent/issue-7-1")),
        ("labels", json!({"nodes": [{"name": "donagent"}]})),
    ] {
        let mut work = pull();
        work["data"]["repository"]["pullRequest"][field] = value;
        case.write("pull.json", &work);
        assert_eq!(
            case.grade().1,
            "Not accepted: this repository asks for recorded evidence"
        );
    }
}

#[test]
fn a_project_can_refuse_ordinary_pull_requests() {
    let mut case = Case::new();
    case.policy.ordinary = false;
    let (state, description, _) = case.grade();
    assert_eq!(state, "failure");
    assert!(
        description.contains("only takes work with a record"),
        "{description}"
    );
    case.policy.workflows = vec![WORKFLOW_COMMIT.into()];
    case.write(&format!("{COMMIT}.attested.json"), &attested(&record()));
    assert_eq!(case.grade().0, "success");
}
