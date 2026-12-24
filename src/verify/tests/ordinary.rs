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

#[test]
fn a_workflow_can_open_the_pull_request_for_a_person() {
    let robot = json!({"__typename": "Bot", "login": "github-actions", "databaseId": 9});
    let submitted = |branch: &str, crossing: bool| {
        let mut case = Case::new();
        case.policy.workflows = vec![WORKFLOW_COMMIT.into()];
        case.write(&format!("{COMMIT}.attested.json"), &attested(&record()));
        let mut answer = pull();
        let pull = &mut answer["data"]["repository"]["pullRequest"];
        pull["author"] = robot.clone();
        pull["headRefName"] = json!(branch);
        pull["isCrossRepository"] = json!(crossing);
        case.write("pull.json", &answer);
        case.grade()
    };
    let (state, description, comment) = submitted("donagent/3/issue-7-9", false);
    assert_eq!(state, "success", "{description}");
    assert_eq!(sources(&comment)[0].by.as_deref(), Some("someone"));
    // The work of someone else, a name that tells nothing, and the branch of a fork, which anyone can name.
    for (branch, crossing) in [
        ("donagent/4/issue-7-9", false),
        ("topic", false),
        ("donagent/3/issue-7-9", true),
    ] {
        let (state, description, _) = submitted(branch, crossing);
        assert_eq!(state, "failure");
        assert!(description.contains("who did not open"), "{description}");
    }
}

#[test]
fn the_words_of_a_stranger_are_no_markup() {
    let mut case = Case::new();
    case.workflow = Some(WORKFLOW_COMMIT.into());
    // Anyone can sign a record that makes no sense, and the reason against it repeats their words.
    let mut record = record();
    record["change"] = json!("[x](//y) @a");
    case.write(&format!("{COMMIT}.attested.json"), &attested(&record));
    let (state, _, comment) = case.grade();
    assert_eq!(state, "failure");
    let line = comment.lines().nth(1).unwrap();
    assert!(
        line.starts_with("Not accepted: `") && line.ends_with('`'),
        "{line}"
    );
    assert_eq!(line.matches('`').count(), 2, "{line}");
}
