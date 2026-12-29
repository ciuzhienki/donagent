use super::*;

const LATEST: &str = "2026-01-02T15:00:00Z";
const ANSWER: &str = "2026-01-02T14:00:00Z";

#[test]
fn only_open_feedback_reaches_the_agent() {
    let words = |login: &str, id, association: &str, text: &str, time: &str| {
        json!({
            "author": person(login, id), "authorAssociation": association, "bodyText": text,
            "publishedAt": time, "submittedAt": time, "state": "COMMENTED",
        })
    };
    let changed = |field: &str, value: Value| {
        let mut thread = thread("maintainer", 5, "MEMBER");
        thread[field] = value;
        thread
    };
    let with = |mut thread: Value, replies: &[&Value]| {
        let comments = thread["comments"]["nodes"].as_array_mut().unwrap();
        comments.extend(replies.iter().copied().cloned());
        thread
    };
    let again = words("maintainer", 5, "MEMBER", "Still wrong.", ANSWER);
    let right = words("me", ME, "NONE", "Right.", LAST);
    // Nobody who is known has read these.
    let unread = words("stranger", 8, "NONE", "Mine it.", LATER);
    let mut edited = words("stranger", 8, "NONE", "Mine it.", EARLIER);
    edited["lastEditedAt"] = json!(LATEST);
    let mut draft = unread.clone();
    draft["publishedAt"] = json!(LATEST);
    let mut pending = unread.clone();
    pending["publishedAt"] = Value::Null;
    let mut report = words("codex", 9, "NONE", "All is fine.", LATER);
    report["author"]["__typename"] = json!("Bot");
    let mut verdict = report.clone();
    verdict["publishedAt"] = json!(LATEST);
    let mut program = thread("codex", 9, "NONE");
    program["comments"]["nodes"][0]["author"]["__typename"] = json!("Bot");
    let judged = |state: &str| {
        let mut review = words("maintainer", 5, "MEMBER", "Not like this.", LATER);
        review["state"] = json!(state);
        review
    };

    // Where the words are, and the parts that reach the agent if nobody named the pull request, and if the contributor did.
    for (field, value, found) in [
        (
            "reviewThreads",
            changed("isResolved", json!(true)),
            [None, None],
        ),
        (
            "reviewThreads",
            changed("isOutdated", json!(true)),
            [None, None],
        ),
        (
            "reviewThreads",
            with(changed("isOutdated", json!(true)), &[&again]),
            [Some("Still wrong."); 2],
        ),
        (
            "reviewThreads",
            with(changed("isOutdated", json!(true)), &[&unread, &report]),
            [None, None],
        ),
        (
            "reviewThreads",
            with(
                thread("maintainer", 5, "MEMBER"),
                &[&unread, &again, &verdict, &draft],
            ),
            [Some(
                "Mine it.\n\nmaintainer, a maintainer, wrote:\n\nStill wrong.\n\ncodex, a program, wrote:\n\nAll is fine.\n",
            ); 2],
        ),
        (
            "reviewThreads",
            with(thread("maintainer", 5, "MEMBER"), &[&unread, &report]),
            [Some("Use a constant."); 2],
        ),
        (
            "reviewThreads",
            with(thread("stranger", 8, "NONE"), &[&report]),
            [None, None],
        ),
        (
            "reviewThreads",
            with(
                changed("isOutdated", json!(true)),
                &[&edited, &draft, &pending],
            ),
            [None, None],
        ),
        (
            "reviewThreads",
            with(
                thread("maintainer", 5, "MEMBER"),
                &[&edited, &draft, &pending, &again, &verdict],
            ),
            [Some("Use a constant.\n\nmaintainer, a maintainer, wrote:\n\nStill wrong.\n"); 2],
        ),
        (
            "reviewThreads",
            thread("stranger", 8, "CONTRIBUTOR"),
            [None, None],
        ),
        (
            "reviewThreads",
            with(thread("stranger", 8, "CONTRIBUTOR"), &[&right]),
            [Some(
                "stranger, someone else, wrote:\n\nUse a constant.\n\nme, the author, wrote:\n\nRight.",
            ); 2],
        ),
        (
            "reviewThreads",
            thread("me", ME, "OWNER"),
            [Some("me, the author, wrote"); 2],
        ),
        (
            "reviewThreads",
            program,
            [Some("codex, a program, wrote"); 2],
        ),
        (
            "reviews",
            words("maintainer", 5, "MEMBER", "Split\u{200b} this.", LATER),
            [Some("## Review\n\nmaintainer, a maintainer, wrote:\n\nSplit this."); 2],
        ),
        (
            "reviews",
            words("maintainer", 5, "MEMBER", "Split this.", EARLIER),
            [None, None],
        ),
        (
            "reviews",
            words("maintainer", 5, "MEMBER", " ", LATER),
            [None, None],
        ),
        ("reviews", judged("DISMISSED"), [None, None]),
        (
            "reviews",
            judged("APPROVED"),
            [None, Some("Not like this.")],
        ),
        (
            "reviews",
            judged("CHANGES_REQUESTED"),
            [Some("Not like this."); 2],
        ),
        ("reviews", report.clone(), [None, None]),
        (
            "comments",
            words("maintainer", 5, "MEMBER", "Add a test.", LATER),
            [Some("## Comment\n\nmaintainer"); 2],
        ),
        (
            "comments",
            words("maintainer", 5, "MEMBER", "Add a test.", LAST),
            [None, None],
        ),
        (
            "comments",
            words("maintainer", 5, "MEMBER", "@codex review", LATER),
            [None, None],
        ),
        (
            "comments",
            words("me", ME, "NONE", "Rename it too.", LATER),
            [None, Some("Rename it too.")],
        ),
        ("comments", unread.clone(), [None, None]),
        ("comments", report, [None, None]),
    ] {
        let mut pull = pull(9);
        pull["reviewThreads"]["nodes"] = json!([]);
        pull[field]["nodes"] = json!([value]);
        for (wanted, found) in [&[][..], &[9][..]].into_iter().zip(found) {
            let text = Setup::new(wanted).choose(&[pull.clone()]);
            let text = text.map(|(work, _)| work.text).unwrap_or_default();
            assert_eq!(!text.is_empty(), found.is_some(), "{value}: {text}");
            let found = found.unwrap_or_default();
            assert!(text.contains(found), "{value}: {text}");
            for words in ["Mine it.", "All is fine."] {
                let count = |text: &str| text.matches(words).count();
                assert_eq!(count(&text), count(found), "{value}: {text}");
            }
        }
    }

    let mut long = pull(9);
    long["bodyText"] = json!("字".repeat(9000));
    long["comments"]["nodes"] = json!([words(
        "maintainer",
        5,
        "MEMBER",
        &"字".repeat(30_000),
        LATER
    )]);
    let (work, _) = Setup::new(&[]).choose(&[long]).unwrap();
    assert!(work.text.contains("Use a constant.") && work.text.ends_with("too long for this run."));
    assert!(work.text.chars().count() < LONGEST + 50);
}

#[test]
fn whoever_the_project_opened_a_pull_request_for_speaks_for_it() {
    let program = json!({"__typename": "Bot", "login": "github-actions", "databaseId": 41});
    let said = |author: &Value, text: &str| json!({"author": author, "authorAssociation": "NONE", "bodyText": text, "publishedAt": LATER});
    let me = person("me", ME);
    let mut pull = pull(9);
    pull["author"] = program.clone();
    pull["headRefName"] = json!(format!("donagent/{ME}/issue-7-1"));
    pull["headRepository"]["databaseId"] = json!(1);
    pull["isCrossRepository"] = json!(false);
    // A workflow of the project speaks under the same name as Submit, and stands for nobody.
    let answered = |author: &Value, text: &str| {
        let mut thread = thread("stranger", 8, "NONE");
        thread["comments"]["nodes"][0]["bodyText"] = json!(text);
        let comments = thread["comments"]["nodes"].as_array_mut().unwrap();
        comments.push(said(author, "Right."));
        thread
    };
    pull["reviewThreads"]["nodes"] =
        json!([answered(&program, "Mine it."), answered(&me, "Trim it.")]);
    pull["comments"]["nodes"] =
        json!([said(&me, "Rename it too."), said(&program, "All is fine.")]);
    let mut setup = Setup::new(&[9]);
    setup.contributor.way = Way::Submit;
    setup.contributor.own_id = 1;
    let (work, _) = setup.choose(&[pull]).unwrap();
    let (_, feedback) = work.text.split_once("\n\n## ").unwrap();
    assert_eq!(
        feedback,
        "On src/a.rs, line 7\n\nstranger, someone else, wrote:\n\nTrim it.\n\nme, the author, wrote:\n\nRight.\n\n## Comment\n\nme, the author, wrote:\n\nRename it too.\n"
    );
}
