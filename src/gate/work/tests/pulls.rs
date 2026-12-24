//! Which pull requests a run can go on with.
use serde_json::{Value, json};

use super::{ME, Setup, issue, person, pull};
use crate::gate::{Kind, Way};

#[test]
fn a_run_goes_on_with_a_pull_request_of_the_contributor_only() {
    for (field, value, reason) in [
        ("/state", json!("CLOSED"), "not open"),
        ("/author", person("other", 8), "only its author"),
        ("/author", Value::Null, "only its author"),
        ("/headRepository/databaseId", json!(1), "branch is not in"),
        ("/headRepository", Value::Null, "branch is gone"),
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

#[test]
fn whoever_adds_the_change_can_reach_the_branch() {
    // One from a fork, one from a branch of the project whose author can write there, and one that Submit opened.
    let fork = pull(9);
    let mut inside = pull(9);
    inside["headRepository"]["databaseId"] = json!(1);
    inside["isCrossRepository"] = json!(false);
    let mut submitted = inside.clone();
    submitted["author"] = json!({"__typename": "Bot", "login": "github-actions", "databaseId": 41});
    submitted["headRefName"] = json!(format!("donagent/{ME}/issue-7-1"));
    let place = Err("branch is not in the fork that gets the change");
    let (send, submit) = (Ok(Way::Send), Ok(Way::Submit));
    for (way, own_id, results) in [
        (Way::Push, 2, [Ok(Way::Push), place, place]),
        (Way::Send, 1, [send, send, Err("has no `submit`")]),
        (Way::Submit, 1, [send, send, submit]),
    ] {
        for (pull, expected) in [&fork, &inside, &submitted].into_iter().zip(results) {
            let mut setup = Setup::new(&[9]);
            setup.contributor.way = way;
            setup.contributor.own_id = own_id;
            let work = setup.choose(std::slice::from_ref(pull));
            match (work.map(|(work, _)| work.way), expected) {
                (Ok(found), Ok(expected)) => assert_eq!(found, expected),
                (Err(error), Err(reason)) => {
                    assert!(error.to_string().contains(reason), "{way:?}: {error}");
                }
                (result, _) => panic!("{way:?}: {result:?} instead of {expected:?}"),
            }
        }
    }
}

#[test]
fn who_cannot_open_a_pull_request_can_still_go_on_with_one() {
    for (way, rehearse, expected) in [
        (Way::Send, false, 9),
        // The project opens this one, and a rehearsal opens none.
        (Way::Submit, false, 7),
        (Way::Send, true, 7),
    ] {
        let mut setup = Setup::new(&[7, 9]);
        setup.contributor.closed = true;
        setup.contributor.rehearse = rehearse;
        setup.contributor.way = way;
        let (work, skipped) = setup.choose(&[issue(7), pull(9)]).unwrap();
        assert_eq!(work.number, expected);
        for (_, reason) in skipped {
            assert!(reason.contains("lets only its collaborators"), "{reason}");
        }
    }
}
