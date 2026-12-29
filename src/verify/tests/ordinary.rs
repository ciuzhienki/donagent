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
fn a_record_of_a_version_with_a_flaw_never_counts() {
    for kept in [false, true] {
        let (mut own, mut name) = (record(), artifact(1));
        own["run"]["repository_id"] = json!(1);
        if !kept {
            (own, name) = (attested(&record()), format!("{COMMIT}.attested.json"));
        }
        // The policy lists the version, Intake runs from it, or any would do.
        for (listed, grades) in [(true, false), (false, true), (false, false)] {
            let mut case = Case::new();
            case.policy.evidence = Evidence::Recorded;
            case.policy.workflows = listed.then(|| WORKFLOW_COMMIT.into()).into_iter().collect();
            case.workflow = grades.then(|| WORKFLOW_COMMIT.into());
            case.write(&name, &own);
            case.withdraw(&format!("# A word\n{COMMIT} another flaw\n"));
            assert_eq!(case.grade().0 == "success", kept || listed || grades);
            case.withdraw(&format!("{WORKFLOW_COMMIT} anyone can forge its records\n"));
            let (state, description, comment) = case.grade();
            assert_eq!(state, "failure", "{description}");
            let reason = "was withdrawn: anyone can forge its records`";
            assert!(comment.contains(reason), "{comment}");
        }
    }
}

#[test]
fn a_signature_that_does_not_hold_is_named() {
    let mut case = Case::new();
    std::fs::write(case.home.path().join(format!("{COMMIT}.refused")), "").unwrap();
    // The branch and the labels say nothing about an agent, but the signature does.
    for evidence in [Evidence::Reported, Evidence::Attested] {
        case.policy.evidence = evidence;
        let (state, description, _) = case.grade();
        assert_eq!(state, "failure");
        assert!(
            description.contains("GitHub has a signature"),
            "{description}"
        );
    }
    // The same change can have a good one as well.
    case.workflow = Some(WORKFLOW_COMMIT.into());
    case.write(&format!("{COMMIT}.attested.json"), &attested(&record()));
    assert_eq!(case.grade().0, "success");
}

#[test]
fn a_pull_request_without_records_is_like_any_other() {
    let mut case = Case::new();
    let (state, description, _) = case.grade();
    assert_eq!(state, "success");
    assert!(description.contains("like any other"));
    let status: Value = read(&case.home.path().join("status.json")).unwrap();
    assert_eq!(status["submitted"], false);
    assert_eq!(status["attested"], false);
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
fn merge_modes_check_the_route_and_the_evidence_independently() {
    use crate::policy::Merge;
    for (mode, via, signed, eligible) in [
        (Merge::Never, true, true, false),
        (Merge::Donagent, false, true, false),
        (Merge::Donagent, true, false, false),
        (Merge::Donagent, true, true, true),
        (Merge::Always, false, false, true),
        (Merge::Always, true, false, false),
        (Merge::Always, false, true, true),
    ] {
        let mut case = Case::new();
        case.policy.duty.review = true;
        case.policy.duty.request_review = true;
        case.policy.duty.review_models = vec!["claude-opus-5-6+".into()];
        case.policy.duty.merge = mode;
        if via {
            let mut answer = pull();
            let pr = &mut answer["data"]["repository"]["pullRequest"];
            pr["author"] = json!({"__typename":"Bot","login":"github-actions","databaseId":9});
            pr["isCrossRepository"] = json!(false);
            pr["headRefName"] = json!("donagent/3/issue-7-9");
            case.write("pull.json", &answer);
        }
        if signed {
            case.policy.workflows = vec![WORKFLOW_COMMIT.into()];
            case.write(&format!("{COMMIT}.attested.json"), &attested(&record()));
        }
        case.grade();
        let status: Value = read(&case.home.path().join("status.json")).unwrap();
        assert_eq!(status["eligible"], eligible, "{mode:?} {via} {signed}");
    }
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
        let result = case.grade();
        let status: Value = read(&case.home.path().join("status.json")).unwrap();
        assert_eq!(
            status["submitted"],
            !crossing && branch.starts_with("donagent/")
        );
        assert_eq!(status["attested"], result.0 == "success");
        result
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
