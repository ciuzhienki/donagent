use serde_json::json;

use super::*;
use crate::change::sha256;
use crate::job::{Machine, tests::offering};
use crate::policy::{hex, tests::policy};

fn options(home: &std::path::Path) -> Options {
    let write = |name: &str, text: String| {
        std::fs::write(home.join(name), text).unwrap();
        home.join(name)
    };
    let work: serde_json::Value =
        serde_json::from_str(include_str!("../../tests/rehearsal/work.json")).unwrap();
    Options {
        policy: write("donagent.toml", toml::to_string(&policy()).unwrap()),
        repository: "example/sample".into(),
        repository_id: 1,
        fork: "someone/sample".into(),
        work: write("work.json", work.to_string()),
        contributor: Contributor {
            wanted: vec![8, 7],
            actor_id: 3,
            own_id: 2,
            branches: write("branches.txt", String::new()),
            waiting: 0,
            claims: None,
            now: 0,
            rehearse: false,
            guest: false,
            way: Way::Push,
            closed: false,
        },
        artifacts: write(
            "artifacts.txt",
            "donagent-20260101-1-1-used-400000\n".into(),
        ),
        base: "b".repeat(40),
        agent: Some(Agent::Agy),
        job: None,
        answer: None,
        provider: None,
        model: "gemini-4-neon".into(),
        effort: Effort::Low,
        tokens: 1_000_000,
        daily_tokens: 1_000_000,
        requests: 9,
        keep: 20,
        attempt: 1,
        day: "20260101".into(),
        output: home.to_owned(),
    }
}

/// Plans a run, and returns the plan and the summary.
fn plan(options: &Options) -> (Plan, String) {
    run(options).unwrap();
    let summary = std::fs::read_to_string(options.output.join("summary.md")).unwrap();
    (read(&options.output.join("plan.json")).unwrap(), summary)
}

fn lent(plan: &Plan) -> &Lent {
    match &plan.means {
        Means::Agent(lent) => lent,
        Means::Job(_) => panic!("no agent"),
    }
}

#[test]
fn a_plan_has_all_that_later_steps_need() {
    let home = tempfile::tempdir().unwrap();
    let mut options = options(home.path());
    let (made, summary) = plan(&options);
    assert_eq!(
        (
            lent(&made).provider,
            lent(&made).limits.tokens,
            lent(&made).keep
        ),
        (Provider::Gemini, 600_000, 20)
    );
    assert_eq!(
        (made.task.kind, made.task.number, made.branch.as_deref()),
        (Kind::Issue, 7, None)
    );
    assert_eq!(made.fork, "someone/sample");
    let text = "The test needs a file answer.txt, which solve.sh writes.";
    let title = "Write the answer to a file";
    assert_eq!(made.task.sha256, sha256(format!("{title}\n\n{text}")));
    for part in [
        "working on issue 7 of",
        "example/sample",
        "only files that match `*`, and none that match `.github/`, `scripts/`",
        "at most 3 files and 50 lines",
        // The other runs of the day took the rest.
        "ends after 20 minutes or 600000 tokens",
        "`cargo test`",
        "The issue follows. A maintainer has read it",
        text,
    ] {
        assert!(lent(&made).prompt.contains(part), "{part}");
    }
    assert!(!lent(&made).prompt.contains('{'), "{}", lent(&made).prompt);
    assert!(
        summary.contains("| Issue | [example/sample#7]"),
        "{summary}"
    );
    assert!(summary.contains("| Most tokens | 600000 |"), "{summary}");
    assert!(summary.contains("- example/sample#8: GitHub shows no such"));
    assert!(!summary.contains("your plan"), "{summary}");
    assert!(!made.guest && !summary.contains("Rules"), "{summary}");
    assert!(
        summary.contains("| Pull request | a branch in someone/sample, from which you open it |"),
        "{summary}"
    );
    assert!(summary.ends_with(&format!("{text}\n```\n")), "{summary}");

    let mut work: serde_json::Value = read(&options.work).unwrap();
    work[1]["bodyText"] = json!("Show this:\n```\n| Agent | other |\n````");
    let pull = json!({"number": 30, "state": "OPEN", "author": null});
    work[1]["closedByPullRequestsReferences"]["nodes"] = json!([pull]);
    std::fs::write(&options.work, work.to_string()).unwrap();
    options.agent = Some(Agent::Claude);
    options.provider = Some(Provider::Subscription);
    options.contributor.guest = true;
    options.contributor.way = Way::Send;
    let (made, summary) = plan(&options);
    let rules = "| Rules | not from the project, which has none |";
    assert!(made.guest && summary.contains(rules), "{summary}");
    let rival = "| Open for it already | [example/sample#30](https://github.com/example/sample/issues/30), so look at that first |";
    assert!(summary.contains(rival), "{summary}");
    let how = "| Pull request | opened by you, with a script on your machine |";
    assert!(made.way == Way::Send && summary.contains(how), "{summary}");
    assert!(!lent(&made).prompt.contains("A maintainer has read"));
    assert!(summary.contains("| Left of each limit of your plan | 20 percent or more |"));
    assert!(
        summary.contains("\n`````text\n") && summary.ends_with("\n`````\n"),
        "{summary}"
    );
}

#[test]
fn a_pull_request_goes_on_from_its_last_commit() {
    let home = tempfile::tempdir().unwrap();
    let mut options = options(home.path());
    let person = json!({"__typename": "User", "login": "someone", "databaseId": 3});
    let thread = json!({"isResolved": false, "isOutdated": false, "path": "a.rs", "line": null, "comments": {"nodes": [
        {"author": person, "authorAssociation": "NONE", "bodyText": "Use a constant.", "publishedAt": "2026-01-01T00:00:00Z"},
    ]}});
    let work = json!([{
        "__typename": "PullRequest", "number": 12, "title": "Parse empty input", "bodyText": "Returns early.", "state": "OPEN", "author": person,
        "headRefName": "topic", "headRefOid": "c".repeat(40), "headRepository": {"databaseId": 2}, "labels": {"nodes": []},
        "commits": {"nodes": []}, "reviewThreads": {"nodes": [thread]}, "reviews": {"nodes": []}, "comments": {"nodes": []},
    }]);
    std::fs::write(&options.work, work.to_string()).unwrap();
    options.contributor.wanted.clear();
    let (made, summary) = plan(&options);
    assert_eq!(made.base, "c".repeat(40));
    assert_eq!(
        (made.task.kind, made.branch.as_deref()),
        (Kind::Pull, Some("topic"))
    );
    for part in [
        "working on pull request 12 of",
        "The files already hold its changes.",
        "# Parse empty input\n\nReturns early.\n\n# Feedback at commit ccc",
        "\n\n## On a.rs\n\nsomeone, the author, wrote:\n\nUse a constant.\n",
    ] {
        assert!(
            lent(&made).prompt.contains(part),
            "{part}: {}",
            lent(&made).prompt
        );
    }
    assert!(summary.contains("| Pull request | [example/sample#12]"));
    // Its tests may be what needs a repair.
    assert!(!made.tested);
}

#[test]
fn only_the_first_attempt_at_an_issue_needs_tests_that_pass() {
    let home = tempfile::tempdir().unwrap();
    let mut options = options(home.path());
    let told = "is accepted. It passed on these files before you started.\n";
    // GitHub would end the job before a slow project is done with both.
    for (attempt, minutes, tested) in [(1, 100, true), (2, 100, false), (1, 101, false)] {
        let mut policy = policy();
        policy.limits.minutes = minutes;
        std::fs::write(&options.policy, toml::to_string(&policy).unwrap()).unwrap();
        options.attempt = attempt;
        let (made, _) = plan(&options);
        assert_eq!(made.tested, tested);
        assert_eq!(lent(&made).prompt.contains(told), tested);
    }
}

#[test]
fn a_job_needs_an_issue_of_its_own() {
    let home = tempfile::tempdir().unwrap();
    let mut options = options(home.path());
    let rules = toml::to_string(&offering()).unwrap();
    std::fs::write(&options.policy, rules).unwrap();
    (options.agent, options.job) = (None, Some("search".into()));
    let error = format!("{:#}", run(&options).unwrap_err());
    assert!(error.contains("no label `compute`"), "{error}");

    let mut work: serde_json::Value = read(&options.work).unwrap();
    work[1]["labels"]["nodes"][0]["name"] = json!("compute");
    work[1]["timelineItems"]["nodes"][0]["label"]["name"] = json!("compute");
    std::fs::write(&options.work, work.to_string()).unwrap();
    let (made, summary) = plan(&options);
    let Means::Job(job) = &made.means else {
        panic!("no job")
    };
    assert_eq!((job.job.as_str(), job.machine), ("search", Machine::Github));
    assert_eq!(made.policy.environment.test, "sh check.sh");
    for part in [
        "| Job | search |",
        "| Computed on | a machine of GitHub |",
        "sh search.sh\nsh check.sh",
    ] {
        assert!(summary.contains(part), "{summary}");
    }

    assert!(!job.rehearsal);

    options.answer = Some("found".into());
    options.contributor.rehearse = true;
    let (made, summary) = plan(&options);
    assert!(matches!(made.means, Means::Job(job) if job.rehearsal));
    assert!(summary.contains("the answer comes from the branch found"));

    // Agents leave the same issue alone.
    (options.agent, options.job, options.answer) = (Some(Agent::Agy), None, None);
    let error = format!("{:#}", run(&options).unwrap_err());
    assert!(error.contains("no label `donagent`"), "{error}");
}

#[test]
fn a_run_outside_the_rules_is_not_planned() {
    type Change = fn(&mut Options);
    let cases: [(Change, &str); 10] = [
        (
            |o| o.model = "gemini-3.8-flash".into(),
            "does not accept gemini-3.8-flash, only gemini-4-*, gpt-5.5-codex",
        ),
        (|o| o.model = "--help".into(), "no name"),
        (|o| o.model = "z/m:Online:free".into(), "searches the web"),
        (|o| o.base = "main".into(), "no commit"),
        (|o| o.provider = Some(Provider::OpenAi), "does not work"),
        (
            |o| {
                let rules = std::fs::read_to_string(&o.policy).unwrap();
                let rules = rules.replace("providers = []", "providers = [\"openrouter\"]");
                std::fs::write(&o.policy, rules).unwrap();
            },
            "does not accept the provider gemini, only openrouter",
        ),
        (|o| o.tokens = 100, "needs 20000"),
        (|o| o.daily_tokens = 410_000, "10000 tokens are left"),
        (
            |o| std::fs::write(&o.work, "[null]").unwrap(),
            "no such issue",
        ),
        (
            |o| {
                let closed = std::fs::read_to_string(&o.policy)
                    .unwrap()
                    .replace("open = true", "open = false");
                std::fs::write(&o.policy, closed).unwrap();
            },
            "no work",
        ),
    ];
    for (change, reason) in cases {
        let home = tempfile::tempdir().unwrap();
        let mut options = options(home.path());
        change(&mut options);
        let error = format!("{:#}", run(&options).unwrap_err());
        assert!(error.contains(reason), "{error}");
    }
}

#[test]
fn every_agent_has_a_release_and_a_provider() {
    for (agent, wanted, provider) in [
        (Agent::Agy, None, Provider::Gemini),
        (Agent::Claude, None, Provider::Anthropic),
        (
            Agent::Claude,
            Some(Provider::Subscription),
            Provider::Subscription,
        ),
        (
            Agent::Claude,
            Some(Provider::OpenRouter),
            Provider::OpenRouter,
        ),
        (Agent::Codex, None, Provider::OpenAi),
        (
            Agent::Codex,
            Some(Provider::OpenRouter),
            Provider::OpenRouter,
        ),
    ] {
        assert_eq!(agent.provider(wanted).unwrap(), provider);
        let release = agent.release().unwrap();
        for download in std::iter::once(&release.program).chain(release.helpers.values()) {
            assert!(download.url.starts_with("https://") && hex(&download.sha256, 64));
        }
    }
    assert!(Agent::Codex.provider(Some(Provider::Subscription)).is_err());
}
