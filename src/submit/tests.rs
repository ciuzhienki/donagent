use serde_json::{Value, json};
use tempfile::TempDir;

use super::{person as person_of, *};
use crate::{
    change::{sha256, subject},
    job::tests::offering,
    policy::tests::policy,
    verify::tests::{jobs, record, run_facts},
};

const BASE: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const TREE: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
const WORKFLOW: &str = "dddddddddddddddddddddddddddddddddddddddd";
const NOW: u64 = 10_000;

fn someone(login: &str, id: u64) -> Value {
    json!({"__typename": "User", "login": login, "databaseId": id})
}

fn robot() -> Value {
    json!({"__typename": "Bot", "login": "github-actions", "databaseId": 41_898_282})
}

fn issue() -> Value {
    json!({
        "__typename": "Issue", "number": 7, "title": "Fix empty input [Skip CI]", "bodyText": "The parser fails on an empty file.", "state": "OPEN",
        "author": someone("reporter", 4), "authorAssociation": "NONE", "lastEditedAt": null,
        "labels": {"nodes": [{"name": "donagent"}]}, "assignees": {"nodes": []},
        "closedByPullRequestsReferences": {"nodes": []},
        "timelineItems": {"nodes": [{"createdAt": "2026-01-01T12:00:00Z", "actor": someone("maintainer", 5), "label": {"name": "donagent"}}]},
        "comments": {"nodes": []},
    })
}

/// A pull request that the project opened for person 3.
fn pull() -> Value {
    json!({
        "__typename": "PullRequest", "number": 7, "title": "Fix", "bodyText": "", "state": "OPEN",
        "author": robot(), "headRefName": "donagent/3/issue-6-8", "headRefOid": BASE, "headRepository": {"databaseId": 1}, "isCrossRepository": false,
        "labels": {"nodes": []}, "commits": {"nodes": []}, "reviewThreads": {"nodes": []}, "reviews": {"nodes": []}, "comments": {"nodes": []},
    })
}

struct Case {
    home: TempDir,
    policy: Policy,
    record: Value,
    work: Value,
    claims: Value,
    waiting: usize,
    answer: &'static str,
    paths: &'static str,
    withdrawn: &'static str,
}

impl Case {
    fn new() -> Self {
        let mut record = record();
        record["base"] = json!(BASE);
        record["change"] = json!({"tree": TREE, "patch": "a".repeat(64), "files": 1, "lines": 2});
        record["run"]["repository_id"] = json!(1);
        record["task"]["sha256"] = json!(sha256(
            "Fix empty input [Skip CI]\n\nThe parser fails on an empty file."
        ));
        let mut policy = policy();
        policy.submit = true;
        Self {
            home: tempfile::tempdir().unwrap(),
            policy,
            record,
            work: issue(),
            claims: json!([]),
            waiting: 0,
            answer: "Fixed for @all, closes #3 [no ci].",
            paths: "src/a.rs\n",
            withdrawn: "",
        }
    }

    /// The facts for the job that writes and the text of the pull request, or the reason against it.
    fn submit(&self) -> Result<(Value, String), String> {
        let path = |name: &str| self.home.path().join(name);
        let write = |name: &str, text: String| std::fs::write(path(name), text).unwrap();
        write("donagent.toml", toml::to_string(&self.policy).unwrap());
        write("change.9.1.record.json", self.record.to_string());
        write("9.run.json", run_facts().to_string());
        write("9.jobs.json", jobs().to_string());
        write("change.txt", subject(1, BASE, TREE));
        write("change.paths", self.paths.into());
        write("work.json", json!([self.work]).to_string());
        write("claims.json", self.claims.to_string());
        write("branches.txt", String::new());
        write("withdrawn.txt", self.withdrawn.into());
        write("answer.md", self.answer.into());
        run(&Options {
            policy: path("donagent.toml"),
            workflow: WORKFLOW.into(),
            withdrawn: path("withdrawn.txt"),
            proofs: path(""),
            repository_id: 1,
            default_branch: "main".into(),
            work: path("work.json"),
            contributor: Contributor {
                wanted: vec![7],
                actor_id: 3,
                own_id: 1,
                branches: path("branches.txt"),
                waiting: self.waiting,
                claims: Some(path("claims.json")),
                now: NOW,
                rehearse: false,
                guest: false,
                way: Way::Submit,
                closed: false,
            },
            answer: path("answer.md"),
            output: path(""),
        })
        .map_err(|error| error.to_string())?;
        let body = std::fs::read_to_string(path("body.md")).unwrap();
        Ok((read(&path("submission.json")).unwrap(), body))
    }

    fn refuses(&self, reason: &str) {
        let found = self.submit().unwrap_err();
        assert!(found.contains(reason), "{found}");
    }
}

#[test]
fn a_run_on_an_issue_becomes_a_pull_request() {
    let (submission, body) = Case::new().submit().unwrap();
    assert_eq!(
        (&submission["pulls"], &submission["single"]),
        (&json!(3), &json!(true))
    );
    assert_eq!(submission["branch"], "donagent/3/issue-7-9");
    assert_eq!(submission["title"], "Fix empty input (skip ci)");
    assert_eq!(submission["base"], BASE);
    for part in [
        "Fixed for (at)all, closes no. 3 (no ci).",
        "passed in [the run](https://github.com/example/sample/actions/runs/9).",
        "\n\n## Use of AI\n\nAgy 1.6.2 with gemini-4-neon wrote this change and its summary. @someone lent the quota",
        "Closes #7\n",
    ] {
        assert!(body.contains(part), "{body}");
    }
}

#[test]
fn an_answer_to_a_job_says_nothing_of_ai() {
    let mut case = Case::new();
    let mut record = jobs::answer("github", Some(90));
    for field in ["base", "change", "task", "run"] {
        record[field] = case.record[field].clone();
    }
    case.record = record;
    case.policy = offering();
    case.policy.require_label = false;
    case.policy.submit = true;
    case.paths = "best.txt\n";
    case.refuses("no label");
    let label = json!({"name": "compute"});
    case.work["labels"]["nodes"] = json!([label]);
    case.work["timelineItems"]["nodes"][0]["label"] = label;
    let (submission, body) = case.submit().unwrap();
    assert_eq!(submission["single"], json!(false));
    let end = " of the job search. @someone lent the machine, and asked for this pull request.\n\nThis is an answer for #7.\n";
    assert!(body.ends_with(end) && !body.contains("AI"), "{body}");
}

#[test]
fn the_agent_can_name_the_change() {
    for (work, answer, title) in [
        (
            issue(),
            "Title: Parse empty input for @all [no ci]\n\nFixed.",
            "Parse empty input for (at)all (no ci)",
        ),
        (pull(), "Title: Use a constant\n\nFixed.", "Use a constant"),
        // Nobody could tell what this one does.
        (issue(), "Title: x\n\nFixed.", "Fix empty input (skip ci)"),
    ] {
        let mut case = Case::new();
        if work["__typename"] == "PullRequest" {
            case.record["task"]["kind"] = json!("pull");
        }
        (case.work, case.answer) = (work, answer);
        let (submission, body) = case.submit().unwrap();
        assert_eq!(submission["title"], title);
        assert!(
            body.contains("Fixed.") && !body.contains("Title:"),
            "{body}"
        );
    }
}

#[test]
fn a_run_on_a_pull_request_adds_to_it() {
    let mut case = Case::new();
    case.work = pull();
    case.record["task"]["kind"] = json!("pull");
    // The limit is only for new pull requests.
    case.policy.limits.pulls = 1;
    case.waiting = 1;
    let (submission, _) = case.submit().unwrap();
    assert_eq!(submission["branch"], "donagent/3/issue-6-8");
    case.work["headRefOid"] = json!(TREE);
    case.refuses("has other commits");
    // Only the branch of a workflow in the project tells whose work it is.
    for (field, value) in [
        ("author", someone("other", 6)),
        ("isCrossRepository", json!(true)),
        ("headRefName", json!("donagent/4/issue-6-8")),
    ] {
        case.work = pull();
        case.work[field] = value;
        case.refuses("only its author");
    }
    // Anyone can open a pull request from the main branch, and then be its author.
    case.work = pull();
    case.work["author"] = someone("me", 3);
    for branch in ["main", "donagent/3/issue-6-8"] {
        case.work["headRefName"] = json!(branch);
        case.refuses("did not open this pull request for you");
    }
}

#[test]
fn work_that_does_not_fit_is_refused() {
    let change = |path: &str, value: Value| {
        let mut case = Case::new();
        *case.record.pointer_mut(path).unwrap() = value;
        case
    };
    change("/run/actor_id", json!(4)).refuses("another run or person");
    change("/tests/passed", json!(false)).refuses("the tests failed");
    change("/task/number", json!(8)).refuses("write the comment there");
    change("/change/tree", json!("t")).refuses("another change");
    change("/change/patch", json!("../p")).refuses("names no commit");

    let mut case = Case::new();
    case.policy.evidence = Evidence::Attested;
    case.refuses("asks for attested evidence");
    case.policy.open = false;
    case.refuses("takes no work");
    case.policy.submit = false;
    case.refuses("opens no pull requests");

    let mut case = Case::new();
    case.policy.limits.pulls = 1;
    case.waiting = 1;
    case.refuses("you have 1 open");

    let mut case = Case::new();
    case.work["state"] = json!("CLOSED");
    case.refuses("not open");
    case.work = issue();
    // The project opened one for the same person before.
    case.work["closedByPullRequestsReferences"]["nodes"] = json!([
        {"number": 9, "state": "OPEN", "author": robot(), "headRefName": "donagent/3/issue-7-1", "isCrossRepository": false},
    ]);
    case.refuses("your pull request 9 is open");
}

#[test]
fn a_direct_submission_must_match_the_issue_that_the_contributor_saw() {
    let mut case = Case::new();
    case.policy.require_label = false;
    case.work["labels"]["nodes"] = json!([]);
    case.work["timelineItems"]["nodes"] = json!([]);
    assert!(case.submit().is_ok());
    case.work["title"] = json!("Fix a different problem");
    case.refuses("start a new run");
}

#[test]
fn a_new_text_of_the_issue_does_not_waste_the_run() {
    let note = "The issue has changed since the run";
    let mut case = Case::new();
    assert!(!case.submit().unwrap().1.contains(note));
    case.work["bodyText"] = json!("The parser fails on an empty line.");
    let (submission, body) = case.submit().unwrap();
    assert!(body.contains(note), "{body}");
    assert_eq!(submission["tree"], TREE);
    // A maintainer has to offer the new text too.
    case.work["lastEditedAt"] = json!("2026-01-01T13:00:00Z");
    case.refuses("the label must be removed and added again");
    case.work["timelineItems"]["nodes"][0]["createdAt"] = json!("2026-01-01T14:00:00Z");
    assert!(case.submit().unwrap().1.contains(note));
    // What a run on a pull request read is no issue.
    let mut case = Case::new();
    case.work = pull();
    case.record["task"]["kind"] = json!("pull");
    assert!(!case.submit().unwrap().1.contains(note));
}

#[test]
fn a_claim_that_ended_only_matters_if_someone_else_has_one() {
    let mut case = Case::new();
    case.policy.claim = Some(3);
    assert!(case.submit().is_ok());
    let claim = |holder: u64| json!([{"id": 1, "issue": 7, "holder": holder, "from": NOW - 9, "until": NOW + 9}]);
    case.claims = claim(3);
    assert!(case.submit().is_ok());
    case.claims = claim(4);
    case.refuses("someone else has one now");
}

#[test]
fn a_new_policy_judges_the_result_of_an_older_run() {
    let mut case = Case::new();
    case.record["effort"] = json!("low");
    case.refuses("does not accept low effort");
    let mut case = Case::new();
    case.policy.deny.push("src/a.rs".into());
    case.refuses("agents may not change src/a.rs");
    let mut case = Case::new();
    case.withdrawn = concat!("dddddddddddddddddddddddddddddddddddddddd", " it has a flaw");
    case.refuses("was withdrawn: it has a flaw");
    let mut case = Case::new();
    case.policy.limits.lines = 1;
    case.refuses("1 files and 2 lines");
    let mut case = Case::new();
    case.paths = "";
    case.refuses("nobody could tell");
    // The tests can run again on the pull request, without the quota of the contributor.
    let mut case = Case::new();
    case.policy.environment.test = "cargo test --all".into();
    case.submit().unwrap();
}

#[test]
fn only_branches_with_a_number_name_a_person() {
    assert_eq!(person_of("donagent/12/issue-7-9"), Some(12));
    for other in ["donagent/issue-7-9", "donagent/x/y", "topic/12/issue-7-9"] {
        assert_eq!(person_of(other), None);
    }
}
