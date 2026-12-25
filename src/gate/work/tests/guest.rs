use super::*;

#[test]
fn a_project_without_rules_gets_no_work_that_nobody_wanted() {
    let mut own = issue(8);
    own["author"] = person("me", ME);
    own["labels"]["nodes"] = json!([]);
    let mut waiting = issue(9);
    waiting["assignees"]["nodes"] = json!([person("me", ME)]);
    // An offer to anyone, one without an offer, one of the contributor, and one that waits for them.
    let mut plain = issue(6);
    plain["labels"]["nodes"] = json!([{"name": "bug"}]);
    for (wanted, item, picked) in [
        (&[][..], issue(7), Err("name the issues of others")),
        (&[7][..], issue(7), Ok(7)),
        (&[6][..], plain, Err("no label such as `help wanted`")),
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
fn a_project_without_rules_asks_for_help_in_its_own_way() {
    // Its maintainers would not add a label again, or write an issue for agents.
    let mut help = issue(7);
    help["title"] = json!(format!("Parse empty input{}", " and more".repeat(20)));
    let token = format!("ghp_{}", "a1B2".repeat(9));
    let body = format!("Read this\u{200b} {token}\n{}", "word ".repeat(LONGEST));
    help["bodyText"] = json!(body);
    help["labels"]["nodes"] = json!([{"name": "E-help-wanted"}]);
    help["timelineItems"]["nodes"] = json!([]);
    help["lastEditedAt"] = json!("2026-01-02T00:00:00Z");
    help["closedByPullRequestsReferences"]["nodes"] =
        json!([{"number": 30, "state": "OPEN", "author": person("other", 8)}]);
    let mut setup = Setup::new(&[7]);
    setup.contributor.guest = true;
    let (work, _) = setup.choose(&[help.clone()]).unwrap();
    assert!(work.title.ends_with("and more"), "{}", work.title);
    let text = work.text;
    assert!(text.starts_with("Read this ghp_[...]\nword word"));
    assert!(text.ends_with("word \n\nThe rest is too long for this run."));
    assert_eq!(work.rivals, [30]);

    // The rules of the contributor can name another label, which then is the only one.
    setup.policy.label = "easy".into();
    let refused = setup.pick(&[help.clone()]).unwrap_err();
    assert!(refused.contains("no label `easy`"), "{refused}");
    help["labels"]["nodes"] = json!([{"name": "easy"}]);
    assert_eq!(setup.pick(&[help]), Ok(7));
}
