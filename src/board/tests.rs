use serde_json::{Value, json};

use super::*;
use crate::{
    job::tests::offering,
    policy::tests::{policy, simple},
    record::RUNS,
};

/// A pull request with one comment, whose author and editor are programs or people.
fn pull(number: u64, author: &str, state: &str, comment: Value) -> Value {
    json!({
        "baseRefName": "main", "number": number, "title": "Fix | it `now`", "url": format!("https://github.com/e/s/pull/{number}"), "state": state,
        "author": {"login": author}, "headRepository": {"nameWithOwner": format!("{author}/s")}, "comments": {"nodes": [
            {"body": "Hello", "author": null, "editor": null}, comment,
        ]},
    })
}

/// The comment about runs, each with its number and attempt, its evidence, and its tokens.
fn comment(text: &str, runs: &[([u64; 2], Evidence, u64)]) -> Value {
    let program = json!({"__typename": "Bot", "login": "github-actions"});
    let runs: Vec<_> = runs
        .iter()
        .map(|&([run, attempt], evidence, tokens)| Source {
            run,
            attempt,
            evidence,
            tokens,
            place: (run == 50).then(|| "spender/runs".into()),
            job: (run == 50).then(|| "search".into()),
            seconds: (run == 50).then_some(61),
            by: None,
        })
        .collect();
    let body = format!("{MARK}{text}\n{RUNS}{} -->\n\n| Commit |", json!(runs));
    json!({"body": body, "author": program, "editor": null})
}

fn page(nodes: &[Value]) -> Page {
    let page = json!({"data": {"repository": {
        "nameWithOwner": "e/s", "defaultBranchRef": {"name": "main"}, "pullRequests": {"nodes": nodes},
    }}});
    serde_json::from_value(page).unwrap()
}

#[test]
fn people_see_what_can_help() {
    let mut policy = policy();
    policy.label = "for agents".into();
    let text = offer(&policy).unwrap();
    for part in [
        "Claude 2.",
        "`gemini-4-*`, `gpt-5.5-codex`",
        "issues with `for agents`",
    ] {
        assert!(text.contains(part), "{text}");
    }
    policy.simple = Some(simple("easy"));
    let text = offer(&policy).unwrap();
    assert!(text.contains("`gpt-5.5-codex`; with the label `easy` also `z-ai/glm-5.3`\n"));
    (policy.open, policy.models, policy.simple) = (false, Vec::new(), None);
    let text = offer(&policy).unwrap();
    assert!(text.contains("Models: any\n") && text.contains("Work: none"));

    let mut policy = offering();
    let text = offer(&policy).unwrap();
    assert!(text.contains("| `lab` | `someone` | `aarch64` | A maintainer"));
    policy.providers = vec![Provider::OpenRouter];
    let text = offer(&policy).unwrap();
    assert!(text.contains("- Providers: openrouter\n"));
}

#[test]
fn the_first_step_depends_on_the_work_and_who_can_see_it() {
    let mut repository = page(&[]).data.repository;
    let mut policy = offering();
    policy.label = "for agents".into();
    policy.submit = true;
    for visibility in [None, Some("PRIVATE"), Some("INTERNAL")] {
        repository.visibility = visibility.map(String::from);
        let text = invitation(&repository, &policy).unwrap();
        assert!(text.contains("under `work`") && text.contains("`compute` in Actions"));
        assert!(
            !text.contains("join")
                && !text.contains("compute.md")
                && !text.contains("/donagent submit")
        );
    }
    repository.visibility = Some("PUBLIC".into());
    policy.claim = Some(3);
    let text = invitation(&repository, &policy).unwrap();
    for part in [
        "](https://github.com/e/s/issues?q=is%3Aissue+is%3Aopen+label%3A%22for+agents%22)",
        "/donagent take",
        "/donagent submit",
        "bash join --dry-run LINK",
        "Jobs need no claim or model key",
        "label%3A%22compute%22)",
        "from GitHub, `lab`, any other machine.",
        "compute.md#compute-an-answer",
    ] {
        assert!(text.contains(part), "{text}");
    }
    policy.require_label = false;
    let text = invitation(&repository, &policy).unwrap();
    assert!(text.contains("is%3Aissue+is%3Aopen)") && text.contains("label%3A%22compute%22)"));
    assert!(offer(&policy).unwrap().contains("without a required label"));
    policy.claim = None;
    policy.submit = false;
    let job = policy.jobs.get_mut("search").unwrap();
    job.run.clear();
    job.elsewhere = false;
    let text = invitation(&repository, &policy).unwrap();
    assert!(!text.contains("/donagent take") && !text.contains("any other machine"));
    assert!(
        text.contains("Job `search` accepts answers from `lab`.") && text.contains("signed answer")
    );
    assert!(text.contains("follow the run summary") && !text.contains("/donagent submit"));
    policy.open = false;
    assert!(invitation(&repository, &policy).unwrap().is_empty());
}

#[test]
fn the_board_only_offers_a_paid_worker_in_a_public_project() {
    use crate::job::tee;
    let mut repository = page(&[]).data.repository;
    let mut policy = offering();
    let job = policy.jobs.get_mut("search").unwrap();
    job.paths = vec!["best.txt".into()];
    job.run.clear();
    job.machines.clear();
    job.elsewhere = false;
    job.tee = Some(tee::Policy {
        command: "sh solve".into(),
        phala: None,
        gcp: Some(tee::Pins {
            os: "a".repeat(64),
            kms: "b".repeat(64),
            compose: "c".repeat(64),
            measurement: "d".repeat(64),
        }),
    });
    let text = invitation(&repository, &policy).unwrap();
    assert!(!text.contains("computing time") && !text.contains("TDX"));
    repository.visibility = Some("PUBLIC".into());
    let text = invitation(&repository, &policy).unwrap();
    assert!(text.contains("GCP TDX") && text.contains("cost") && text.contains("docs/tdx.md"));
    assert!(!text.contains("Phala") && !text.contains("compute.md"));
}

#[test]
fn people_with_equal_work_share_a_rank() {
    let text = "attested: m-1, 5 tokens, tests passed";
    let work = |run| comment(text, &[([run, 1], Evidence::Attested, 5)]);
    let recorded = comment(
        "recorded: m-1, 5 tokens, tests passed",
        &[([4, 1], Evidence::Recorded, 5)],
    );
    let pages = [page(&[
        pull(1, "ann", "MERGED", work(1)),
        pull(2, "bob", "MERGED", work(2)),
        pull(3, "cat", "MERGED", recorded),
        // More signed runs without a merge do not help.
        pull(5, "cat", "CLOSED", work(5)),
        pull(6, "dan", "OPEN", work(6)),
    ])];
    let text = board(&pages, None).unwrap();
    for row in ["| 1 | [ann]", "| 1 | [bob]", "| 3 | [cat]", "| 4 | [dan]"] {
        assert!(text.contains(row), "{text}");
    }
}

#[test]
fn merged_work_ranks_above_spent_tokens() {
    let text = "attested: m-1, 100 tokens, tests passed";
    let signed = comment(text, &[([40, 1], Evidence::Attested, 100)]);
    let person = json!({"__typename": "User", "login": "github-actions"});
    let (mut forged, mut edited, mut quoted) = (signed.clone(), signed.clone(), signed.clone());
    forged["author"] = person.clone();
    edited["editor"] = person;
    quoted["body"] = json!(format!("> {MARK}{text}"));
    let mut updated = signed.clone();
    updated["editor"] = signed["author"].clone();
    let large = comment(
        "attested: m-1, 9000000 tokens, tests passed",
        &[([50, 1], Evidence::Attested, 9_000_000)],
    );
    let part = comment(
        "recorded for 1 of 2 commits: m-2, 50 tokens, tests passed",
        &[([30, 1], Evidence::Recorded, 50)],
    );
    // This one goes on with the run of another, which was closed, in a second attempt.
    let again = comment(
        "attested: m-1, 107 tokens, tests passed",
        &[
            ([40, 1], Evidence::Attested, 100),
            ([40, 2], Evidence::Attested, 7),
        ],
    );
    let failed = comment(
        "Not accepted: the tests failed",
        &[([70, 1], Evidence::Attested, 9)],
    );
    let mut inner = pull(8, "helper", "MERGED", again.clone());
    inner["baseRefName"] = json!("topic");
    let mut alone = pull(5, "spender", "OPEN", large);
    alone["headRepository"] = Value::Null;
    let pages = [
        page(&[
            pull(9, "helper", "MERGED", again),
            inner,
            alone,
            pull(4, "helper", "CLOSED", updated),
            pull(3, "helper", "CLOSED", part),
        ]),
        page(&[
            pull(2, "forger", "MERGED", forged),
            pull(1, "editor", "MERGED", edited),
            pull(6, "quoter", "MERGED", quoted),
            pull(7, "failed", "OPEN", failed),
        ]),
    ];
    let text = board(&pages, None).unwrap();
    let rows: Vec<_> = text
        .lines()
        .filter(|line| line.starts_with("| ") && line.contains("](https://"))
        .collect();
    assert_eq!(
        rows,
        [
            "| 1 | [helper](https://github.com/helper) | 1 | 0 | [2 of 3](https://github.com/helper/s/actions/workflows/donagent.yml) | `m-1, m-2` | 157 | 0 |",
            "| 2 | [spender](https://github.com/spender) | 0 | 1 | [1 of 1](https://github.com/spender/runs/actions/workflows/donagent.yml) | `m-1` | 9,000,000 | 1, 2 min on GitHub |",
            "| [#9](https://github.com/e/s/pull/9) `Fix \\| it  now ` | helper | merged | `m-1` | 107 | attested |",
            "| [#5](https://github.com/e/s/pull/5) `Fix \\| it  now ` | spender | open | `m-1` | 9,000,000 | attested |",
            "| [#4](https://github.com/e/s/pull/4) `Fix \\| it  now ` | helper | closed | `m-1` | 100 | attested |",
            "| [#3](https://github.com/e/s/pull/3) `Fix \\| it  now ` | helper | closed | `m-2` | 50 | recorded, 1 of 2 commits |",
        ]
    );
    assert!(board(&[], None).unwrap().contains("No recorded work yet"));
}

#[test]
fn hidden_accounts_have_no_rows_or_links_even_after_submit_or_a_rename() {
    let mut runs = comment(
        "attested: m-1, 5 tokens, tests passed",
        &[([1, 1], Evidence::Attested, 5)],
    );
    let mut direct = pull(1, "changed-name", "OPEN", runs.clone());
    direct["author"]["databaseId"] = json!(15);
    let text = runs["body"].as_str().unwrap();
    runs["body"] = json!(text.replace("\"run\":1", "\"by\":\"old-name\",\"run\":1"));
    let mut via = pull(2, "bot", "MERGED", runs);
    via["author"] = json!({"__typename":"Bot","login":"github-actions"});
    via["headRefName"] = json!("donagent/15/issue-1-2");
    via["isCrossRepository"] = json!(false);
    let mut other = direct.clone();
    other["author"] = json!({"login":"other", "databaseId":16});
    other["number"] = json!(3);
    other["url"] = json!("https://github.com/e/s/pull/3");
    other["headRepository"] = Value::Null;
    let pages = [page(&[via, direct, other])];
    let named = board(&pages, None).unwrap();
    assert!(
        named.contains("[changed-name](https://github.com/changed-name) | 1 | 1 |"),
        "{named}"
    );
    assert!(!named.contains("old-name"));
    let mut privacy = Privacy {
        all: false,
        hidden: HashSet::from([15]),
    };
    let text = board(&pages, Some(&privacy)).unwrap();
    assert!(text.contains("2 pull requests (1 merged, 1 open)") && text.contains("[other]"));
    assert!(!text.contains("-name") && !text.contains("pull/1") && !text.contains("pull/2"));
    privacy.all = true;
    let text = board(&pages, Some(&privacy)).unwrap();
    assert!(text.contains("3 pull requests") && !text.contains("https://"));
}

#[test]
fn work_that_a_workflow_submitted_counts_for_the_person() {
    let mut runs = comment(
        "attested: m-1, 5 tokens, tests passed",
        &[([1, 1], Evidence::Attested, 5)],
    );
    // The query has to ask for the kind of the author, or the workflow would get the credit.
    let query = include_str!("../../queries/board.graphql");
    assert!(!query.contains("author { login"));
    let robot = json!({"__typename": "Bot", "login": "github-actions"});
    let mut work = pull(1, "x", "MERGED", runs.clone());
    work["author"] = robot.clone();
    // Without a name in the runs, nobody gets the credit.
    assert!(
        !board(&[page(&[work])], None)
            .unwrap()
            .contains("github-actions")
    );
    let text = runs["body"].as_str().unwrap();
    runs["body"] = json!(text.replace("\"run\":1", "\"by\":\"ann\",\"run\":1"));
    let mut work = pull(1, "x", "MERGED", runs);
    work["author"] = robot;
    let text = board(&[page(&[work])], None).unwrap();
    assert!(
        text.contains("| 1 | [ann](https://github.com/ann) | 1 |"),
        "{text}"
    );
    assert!(text.contains("| ann | merged |"), "{text}");
}
