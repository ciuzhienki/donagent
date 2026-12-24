use serde_json::{Value, json};
use tempfile::TempDir;

use super::*;
use crate::policy::tests::{policy, simple};

mod feedback;

const ME: u64 = 3;
/// The time of the last commit of the pull request.
const LAST: &str = "2026-01-02T12:00:00Z";
const LATER: &str = "2026-01-02T13:00:00Z";
const EARLIER: &str = "2026-01-02T11:00:00Z";

fn person(login: &str, id: u64) -> Value {
    json!({"__typename": "User", "login": login, "databaseId": id})
}

/// An issue of someone else that a maintainer offered at noon.
fn issue(number: u64) -> Value {
    json!({
        "__typename": "Issue", "number": number, "title": "Fix empty input", "bodyText": "The parser fails on an empty file.", "state": "OPEN",
        "author": person("reporter", 4), "authorAssociation": "NONE", "lastEditedAt": "2026-01-01T11:00:00Z",
        "labels": {"nodes": [{"name": "bug"}, {"name": "donagent"}]},
        "assignees": {"nodes": []}, "closedByPullRequestsReferences": {"nodes": []},
        "timelineItems": {"nodes": [
            {"createdAt": "2026-01-01T10:00:00Z", "actor": person("reporter", 4)},
            {"createdAt": "2026-01-01T11:30:00Z", "actor": person("triager", 6), "label": {"name": "bug"}},
            {"createdAt": "2026-01-01T12:00:00Z", "actor": person("maintainer", 5), "label": {"name": "donagent"}},
        ]},
    })
}

fn thread(login: &str, id: u64, association: &str) -> Value {
    json!({
        "isResolved": false, "isOutdated": false, "path": "src/a.rs", "line": 7,
        "comments": {"nodes": [{"author": person(login, id), "authorAssociation": association, "bodyText": "Use a constant.", "publishedAt": EARLIER}]},
    })
}

/// A pull request of the contributor with one open thread of a maintainer.
fn pull(number: u64) -> Value {
    json!({
        "__typename": "PullRequest", "number": number, "title": "Fix empty input", "bodyText": "Summary\nReturns early.", "state": "OPEN",
        "author": person("me", ME), "headRefName": "donagent/issue-7-1", "headRefOid": "c".repeat(40), "headRepository": {"databaseId": 2}, "labels": {"nodes": []},
        "commits": {"nodes": [{"commit": {"oid": "c".repeat(40), "committedDate": LAST}}]},
        "reviewThreads": {"nodes": [thread("maintainer", 5, "MEMBER")]}, "reviews": {"nodes": []}, "comments": {"nodes": []},
    })
}

struct Setup {
    policy: Policy,
    model: &'static str,
    home: TempDir,
    contributor: Contributor,
}

impl Setup {
    fn new(wanted: &[u64]) -> Self {
        let home = tempfile::tempdir().unwrap();
        let branches = home.path().join("branches.txt");
        std::fs::write(&branches, "").unwrap();
        Self {
            policy: policy(),
            model: "gemini-4-neon",
            contributor: Contributor {
                wanted: wanted.to_vec(),
                actor_id: ME,
                own_id: 2,
                branches,
                waiting: 0,
                claims: None,
                now: 0,
                rehearse: false,
                guest: false,
                submit: false,
            },
            home,
        }
    }

    /// Asks for claims of three hours, and sets those that there are, each as an issue, a person, a start, and an end.
    fn claim(&mut self, all: &[(u64, u64, u64, u64)]) {
        let all: Vec<_> = (1..)
            .zip(all)
            .map(|(id, (issue, holder, from, until))| {
                json!({"id": id, "issue": issue, "holder": holder, "from": from, "until": until})
            })
            .collect();
        let path = self.home.path().join("claims.json");
        std::fs::write(&path, json!(all).to_string()).unwrap();
        self.contributor.claims = Some(path);
        self.policy.claim = Some(3);
    }

    fn branch(&self, line: &str) {
        std::fs::write(self.home.path().join("branches.txt"), format!("{line}\n")).unwrap();
    }

    fn choose(&self, items: &[Value]) -> Result<(Work, Vec<(u64, String)>)> {
        let items = items.iter().cloned().map(serde_json::from_value);
        let items: Vec<Item> = items.collect::<Result<_, _>>().unwrap();
        let artifacts = std::fs::read_to_string(self.home.path().join("tried.txt"));
        let artifacts = artifacts.unwrap_or_default();
        let tried = |task: &str| artifacts.contains(task);
        self.contributor
            .choose(&items, &self.policy, self.model, tried)
    }

    /// The number of the work, or the reasons why there is none.
    fn pick(&self, items: &[Value]) -> Result<u64, String> {
        let work = self.choose(items).map(|(work, _)| work.number);
        work.map_err(|error| error.to_string())
    }
}

#[test]
fn weaker_models_find_only_work_with_the_label() {
    let mut setup = Setup::new(&[]);
    setup.policy.simple = Some(simple("easy"));
    let mut easy = issue(8);
    let labels = easy["labels"]["nodes"].as_array_mut().unwrap();
    labels.push(json!({"name": "easy"}));
    let items = [issue(7), easy, pull(9)];
    assert_eq!(setup.pick(&items), Ok(9));
    setup.model = "z-ai/glm-5.3";
    let (work, skipped) = setup.choose(&items).unwrap();
    assert!(work.number == 8 && work.simple);
    assert!(skipped[0].0 == 9 && skipped[0].1.contains("label `easy`"));
    let mut own = pull(9);
    own["labels"]["nodes"] = json!([{"name": "easy"}]);
    assert_eq!(setup.pick(&[own]), Ok(9));
    // An offer is needed as for any other issue.
    let mut other = issue(8);
    other["labels"]["nodes"] = json!([{"name": "easy"}]);
    assert!(setup.pick(&[other]).unwrap_err().contains("no label"));
}

#[test]
fn new_issues_wait_while_a_contributor_has_enough_open() {
    let mut setup = Setup::new(&[]);
    setup.contributor.waiting = 2;
    assert_eq!(setup.pick(&[issue(7)]), Ok(7), "no limit");
    setup.policy.limits.pulls = Some(3);
    assert_eq!(setup.pick(&[issue(7)]), Ok(7), "below the limit");
    setup.policy.limits.pulls = Some(2);
    // Their own pull requests still get answers.
    assert_eq!(setup.pick(&[issue(7), pull(9)]), Ok(9));
    let reasons = setup.pick(&[issue(7), issue(8)]).unwrap_err();
    assert_eq!(reasons.matches("2 open pull requests").count(), 1);
    setup.contributor.wanted = vec![7, 9];
    let (work, skipped) = setup.choose(&[issue(7), pull(9)]).unwrap();
    assert_eq!((work.number, skipped[0].0), (9, 7));
    assert!(skipped[0].1.contains("wait for a review"));
    setup.contributor.rehearse = true;
    assert_eq!(setup.pick(&[issue(7)]), Ok(7), "a rehearsal");
}

#[test]
fn a_run_needs_a_claim_that_lasts() {
    let solved = json!([{"number": 30, "state": "OPEN", "author": person("x", 8)}]);
    let mut waiting = issue(7);
    waiting["closedByPullRequestsReferences"]["nodes"] = solved;
    let mut assigned = issue(7);
    assigned["assignees"]["nodes"] = json!([person("me", ME)]);
    // The agent and the tests may need 40 minutes.
    for (claims, item, now, reason) in [
        (&[][..], issue(7), 0, Some("nobody has claimed")),
        (&[(7, 8, 0, 9000)][..], issue(7), 0, Some("someone else")),
        (&[(7, ME, 0, 9000)][..], issue(7), 6600, None),
        (
            &[(7, ME, 0, 9000)][..],
            issue(7),
            6601,
            Some("ends in 39 minutes"),
        ),
        (
            &[(7, ME, 0, 9000)][..],
            issue(7),
            9000,
            Some("nobody has claimed"),
        ),
        (&[(7, ME, 0, 9000)][..], waiting, 0, None),
        (&[][..], assigned, 0, None),
        (&[][..], pull(7), 0, None),
    ] {
        let mut setup = Setup::new(&[]);
        setup.claim(claims);
        setup.contributor.now = now;
        match (setup.pick(std::slice::from_ref(&item)), reason) {
            (Ok(number), None) => assert_eq!(number, 7),
            (Err(error), Some(reason)) => assert!(error.contains(reason), "{error}"),
            (result, _) => panic!("{result:?} instead of {reason:?}"),
        }
        setup.contributor.rehearse = true;
        assert_eq!(setup.pick(&[item]), Ok(7), "a rehearsal");
    }
    let mut setup = Setup::new(&[]);
    setup.policy.claim = Some(3);
    assert!(setup.pick(&[issue(7)]).unwrap_err().contains("missing"));
}

#[test]
fn an_issue_goes_to_one_person_at_a_time() {
    const DAY: u64 = crate::claim::WAIT;
    let mut taken = issue(7);
    taken["assignees"]["nodes"] = json!([person("other", 8)]);
    let mut mine = issue(7);
    mine["assignees"]["nodes"] = json!([person("me", ME)]);
    let mut plain = issue(7);
    plain["labels"]["nodes"] = json!([]);
    for (claims, item, now, reason) in [
        (&[][..], issue(7), 5, None),
        (&[(7, 8, 0, 90)][..], issue(7), 89, Some("someone else has")),
        (&[(7, 8, 0, 90)][..], issue(7), 90, None),
        (
            &[(7, ME, 0, 90)][..],
            issue(7),
            89,
            Some("you have claimed"),
        ),
        (&[(7, ME, 0, 90)][..], issue(7), 90, Some("others go first")),
        (&[(7, ME, 0, 90)][..], issue(7), 90 + DAY, None),
        (
            &[(8, ME, 0, 90)][..],
            issue(7),
            89,
            Some("claim on issue 8"),
        ),
        (&[(8, ME, 0, 90)][..], issue(7), 90, None),
        (&[][..], taken, 0, Some("someone else")),
        (&[][..], mine, 0, Some("no claim")),
        (&[][..], plain, 0, Some("no label")),
        (&[][..], pull(7), 0, Some("only an issue")),
    ] {
        let mut setup = Setup::new(&[7]);
        setup.claim(claims);
        setup.contributor.now = now;
        let item = [serde_json::from_value(item).unwrap()];
        match (setup.contributor.take(&item, &setup.policy), reason) {
            (Ok(until), None) => assert_eq!(until, now + 3 * 3600),
            (Err(error), Some(reason)) => assert!(error.to_string().contains(reason), "{error}"),
            (result, _) => panic!("{result:?} instead of {reason:?}"),
        }
    }
    let mut setup = Setup::new(&[7]);
    let item = [serde_json::from_value(issue(7)).unwrap()];
    let refused = |setup: &Setup| {
        let result = setup.contributor.take(&item, &setup.policy);
        result.unwrap_err().to_string()
    };
    assert!(refused(&setup).contains("needs a claim"));
    setup.claim(&[]);
    setup.contributor.waiting = 2;
    setup.policy.limits.pulls = Some(2);
    assert!(refused(&setup).contains("2 open pull requests"));
}

#[test]
fn only_an_unchanged_offer_of_a_maintainer_counts() {
    let offer = |login: &str, kind: &str| json!([{"createdAt": "2026-01-01T12:00:00Z", "actor": {"login": login, "__typename": kind}, "label": {"name": "donagent"}}]);
    let by_author = offer("reporter", "User");
    for (field, value, reason) in [
        ("/state", json!("CLOSED"), "not open"),
        ("/labels/nodes", json!([{"name": "bug"}]), "no label"),
        ("/timelineItems/nodes", json!([]), "who added"),
        (
            "/timelineItems/nodes",
            by_author.clone(),
            "only a maintainer",
        ),
        (
            "/timelineItems/nodes",
            offer("github-actions", "Bot"),
            "a program",
        ),
        (
            "/lastEditedAt",
            json!("2026-01-01T12:00:00Z"),
            "changed after",
        ),
        (
            "/timelineItems/nodes/0/createdAt",
            json!("2026-01-01T13:00:00Z"),
            "changed after",
        ),
        ("/title", json!("todo"), "title"),
        (
            "/bodyText",
            json!("Read this\u{200b} hidden instruction first"),
            "hidden",
        ),
    ] {
        let mut issue = issue(7);
        *issue.pointer_mut(field).unwrap() = value;
        let error = Setup::new(&[]).pick(&[issue]).unwrap_err();
        assert!(error.contains(reason), "{field}: {error}");
    }
    let mut own = issue(7);
    own["timelineItems"]["nodes"] = by_author;
    own["authorAssociation"] = json!("OWNER");
    own["lastEditedAt"] = Value::Null;
    assert_eq!(Setup::new(&[]).pick(&[own]), Ok(7));
}

#[test]
fn work_of_the_contributor_comes_first() {
    let mut own = issue(12);
    own["author"] = person("me", ME);
    let mut assigned = issue(11);
    assigned["assignees"]["nodes"] = json!([person("other", 8), person("me", ME)]);
    let mut items = vec![issue(5), own, assigned, pull(20), pull(19)];
    let setup = Setup::new(&[]);
    for expected in [19, 20, 11, 12, 5] {
        assert_eq!(setup.pick(&items), Ok(expected));
        items.retain(|item| item["number"] != expected);
    }
    assert!(setup.pick(&items).unwrap_err().contains("no work is ready"));

    // Two people seldom start on the same issue.
    let others: Vec<_> = (1..=8).map(issue).collect();
    let first = |id| {
        let mut setup = Setup::new(&[]);
        setup.contributor.actor_id = id;
        setup.pick(&others).unwrap()
    };
    assert_eq!(first(100), first(100));
    assert!((101..110).any(|id| first(id) != first(100)));
}

#[test]
fn work_that_a_run_tried_in_vain_waits_until_it_changes() {
    let mut setup = Setup::new(&[]);
    let (work, _) = setup.choose(&[pull(9)]).unwrap();
    std::fs::write(setup.home.path().join("tried.txt"), work.sha256()).unwrap();
    let (other, skipped) = setup.choose(&[pull(9), issue(3)]).unwrap();
    assert_eq!(other.number, 3);
    assert!(
        matches!(&skipped[..], [(9, reason)] if reason.contains("name its number")),
        "{skipped:?}"
    );
    let mut answered = pull(9);
    let mut reply = answered["reviewThreads"]["nodes"][0]["comments"]["nodes"][0].clone();
    reply["bodyText"] = json!("In the tests too.");
    answered["reviewThreads"]["nodes"][0]["comments"]["nodes"]
        .as_array_mut()
        .unwrap()
        .push(reply);
    assert_eq!(setup.pick(&[answered]), Ok(9));
    setup.contributor.wanted = vec![9];
    assert_eq!(setup.pick(&[pull(9)]), Ok(9));
}

#[test]
fn named_work_is_taken_in_its_order() {
    let mut closed = pull(3);
    closed["state"] = json!("MERGED");
    let items = [issue(1), issue(2), closed];
    let setup = Setup::new(&[3, 9, 2, 1]);
    let (work, skipped) = setup.choose(&items).unwrap();
    assert_eq!((work.number, work.kind, work.head), (2, Kind::Issue, None));
    assert_eq!(
        skipped,
        [
            (3, "the pull request is not open".to_owned()),
            (9, "GitHub shows no such issue or pull request".to_owned())
        ]
    );
    let error = Setup::new(&[3, 9]).pick(&items).unwrap_err();
    assert!(
        error.contains("\n- 3: the pull request is not open\n- 9: GitHub"),
        "{error}"
    );
}

#[test]
fn work_that_waits_for_someone_is_left_alone() {
    let solution =
        |state: &str, id| json!([{"number": 30, "state": state, "author": person("x", id)}]);
    // What the issue says, and the reasons for one that nobody named and for one that the contributor named.
    for (field, value, reasons) in [
        (
            "assignees",
            json!([person("other", 8)]),
            [Some("someone else"), Some("someone else")],
        ),
        (
            "closedByPullRequestsReferences",
            solution("OPEN", ME),
            [Some("your pull request 30"), Some("your pull request 30")],
        ),
        (
            "closedByPullRequestsReferences",
            solution("OPEN", 8),
            [Some("pull request 30 is open"), None],
        ),
        (
            "closedByPullRequestsReferences",
            solution("CLOSED", 8),
            [None, None],
        ),
    ] {
        for (wanted, reason) in [&[][..], &[7][..]].into_iter().zip(reasons) {
            let mut issue = issue(7);
            issue[field]["nodes"] = value.clone();
            let mut setup = Setup::new(wanted);
            let picked = setup.pick(&[issue.clone()]);
            match reason {
                Some(reason) => assert!(picked.unwrap_err().contains(reason), "{field}"),
                None => assert_eq!(picked, Ok(7), "{field}"),
            }
            setup.contributor.rehearse = true;
            assert_eq!(setup.pick(&[issue]), Ok(7));
        }
    }
    for (line, item, waits) in [
        ("aaaa donagent/issue-7-123", issue(7), true),
        ("aaaa donagent/issue-71-123", issue(7), false),
        ("aaaa donagent/pull-7-123", pull(7), true),
        // The contributor merged this one.
        (
            "cccccccccccccccccccccccccccccccccccccccc donagent/pull-7-123",
            pull(7),
            false,
        ),
    ] {
        let setup = Setup::new(&[]);
        setup.branch(line);
        let picked = setup.pick(&[item]);
        assert_eq!(
            picked.is_err_and(|error| error.contains("earlier run")),
            waits,
            "{line}"
        );
    }
}

#[test]
fn a_project_without_rules_gets_no_work_that_nobody_wanted() {
    let mut own = issue(8);
    own["author"] = person("me", ME);
    own["labels"]["nodes"] = json!([]);
    let mut waiting = issue(9);
    waiting["assignees"]["nodes"] = json!([person("me", ME)]);
    // An offer to anyone, one without an offer, one of the contributor, and one that waits for them.
    let mut plain = issue(6);
    plain["labels"]["nodes"] = json!([]);
    for (wanted, item, picked) in [
        (&[][..], issue(7), Err("only its number")),
        (&[7][..], issue(7), Ok(7)),
        (&[6][..], plain, Err("no label")),
        (&[][..], own.clone(), Ok(8)),
        (&[][..], waiting, Ok(9)),
        (&[][..], pull(5), Ok(5)),
    ] {
        let mut setup = Setup::new(wanted);
        setup.contributor.guest = true;
        match (setup.pick(&[item]), picked) {
            (Ok(number), Ok(expected)) => assert_eq!(number, expected),
            (Err(error), Err(reason)) => assert!(error.contains(reason), "{error}"),
            (result, _) => panic!("{result:?} instead of {picked:?}"),
        }
    }
    // A project with rules decides about the issues of the contributor too.
    let refused = Setup::new(&[]).pick(&[own]);
    assert!(refused.unwrap_err().contains("no label"));
}

#[test]
fn a_run_goes_on_with_a_pull_request_of_the_contributor_only() {
    for (field, value, reason) in [
        ("/state", json!("CLOSED"), "not open"),
        ("/author", person("other", 8), "only its author"),
        ("/author", Value::Null, "only its author"),
        ("/headRepository/databaseId", json!(1), "branch is not in"),
        ("/headRepository", Value::Null, "branch is not in"),
        ("/reviewThreads/nodes", json!([]), "asks for a change"),
    ] {
        let mut pull = pull(9);
        *pull.pointer_mut(field).unwrap() = value;
        for wanted in [&[][..], &[9][..]] {
            let error = Setup::new(wanted).pick(&[pull.clone()]).unwrap_err();
            assert!(error.contains(reason), "{field}: {error}");
        }
    }
    let mut foreign = pull(9);
    foreign["author"] = person("other", 8);
    foreign["reviewThreads"]["nodes"] = json!([]);
    let mut rehearsal = Setup::new(&[]);
    rehearsal.contributor.rehearse = true;
    assert_eq!(rehearsal.pick(&[foreign]), Ok(9));

    let (work, _) = Setup::new(&[]).choose(&[pull(9)]).unwrap();
    let head = ("c".repeat(40), "donagent/issue-7-1".to_owned());
    assert_eq!((work.kind, work.head), (Kind::Pull, Some(head)));
    assert_eq!(
        work.text,
        "Summary\nReturns early.\n\n# Feedback at commit cccccccccccccccccccccccccccccccccccccccc\n\n## On src/a.rs, line 7\n\nmaintainer, a maintainer, wrote:\n\nUse a constant.\n"
    );
}
