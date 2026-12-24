//! Checks which versions of Donagent may grade work, and whose records count.
mod scripts;

use scripts::{HEAD, ready, script};

#[test]
fn only_the_version_of_today_may_grade() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let other = "d".repeat(40);
    let pin = |pin: &str| {
        format!(
            "*intake.yml*) echo '  uses: a/donagent/.github/workflows/intake.yml@{pin} # x' ;;\n"
        )
    };
    // A project that only lets Donagent read has another file.
    let reader = |pin: &str| {
        format!(
            "*evidence.yml*) echo '  uses: \"a/donagent/.github/workflows/evidence.yml@{pin}\"' ;;\n"
        )
    };
    let comment = |old: &str| {
        format!(
            "*intake.yml*) echo '# uses: a/donagent/.github/workflows/intake.yml@{old}'; echo ' uses: a/donagent/.github/workflows/intake.yml@{HEAD}' ;;\n"
        )
    };
    // The project itself, whose files change from one commit to the next.
    let own = |now: &str| {
        format!(
            "*intake.yml*) echo own ;;\n*trees/main*) echo {now} ;;\n*trees/{HEAD}*) echo {other} ;;\n"
        )
    };
    for (cases, passes) in [
        (pin(HEAD), true),
        (pin(&other), false),
        (pin("main"), true),
        (reader(HEAD), true),
        (reader(&other), false),
        (comment(&other), true),
        (String::new(), true),
        (own(&other), true),
        (own(&"e".repeat(40)), false),
        (
            "*intake.yml*) echo 'HTTP 500' >&2; exit 1 ;;\n".into(),
            false,
        ),
    ] {
        let output = script(home, "rules", &["main", HEAD], &cases, &[]);
        assert_eq!(output.status.success(), passes, "{cases}: {output:?}");
    }
}

#[test]
fn only_an_approved_version_passes() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let other = "d".repeat(40);
    let intake = |pin: &str| {
        format!(
            "*intake.yml*) echo '    uses: ciuzhienki/donagent/.github/workflows/intake.yml@{pin} # x' ;;\n"
        )
    };
    let reader = |pin: &str| intake(pin).replace("intake.yml", "evidence.yml");
    // The version of the project knows which ones before it were good.
    let earlier = |place: &str, commit: &str| {
        format!("*repos/{place}*) printf '# {HEAD}\\n{commit} v0.1.0\\n' ;;\n")
    };
    let there = format!("ciuzhienki/donagent/contents/src/versions.txt?ref={other}");
    for (cases, listed, passes) in [
        (intake(HEAD), "", true),
        (intake(&other), "", false),
        (intake(&other), HEAD, true),
        (reader(HEAD), "", true),
        (reader(&other), "", false),
        (earlier(&there, HEAD) + &intake(&other), "", true),
        (earlier(&there, &other) + &intake(&other), "", false),
        // Donagent itself has the list beside its own Intake.
        (
            earlier("example/sample/contents/src/versions.txt?ref=main", HEAD)
                + "*intake.yml*) echo own ;;\n",
            &other,
            true,
        ),
        ("*intake.yml*) echo own ;;\n".into(), &other, false),
        // A branch could mean any commit, and without Intake nobody asks.
        (intake("main"), "", true),
        (String::new(), "", true),
        (
            "*intake.yml*) echo 'HTTP 500' >&2; exit 1 ;;\n".into(),
            "",
            false,
        ),
    ] {
        let listed: Vec<_> = [listed]
            .into_iter()
            .filter(|name| !name.is_empty())
            .collect();
        let policy = serde_json::json!({"workflows": listed}).to_string();
        std::fs::write(home.join("policy.json"), policy).unwrap();
        let arguments = ["example/sample", "main", HEAD, "policy.json"];
        let output = script(home, "approved", &arguments, &cases, &[]);
        assert_eq!(output.status.success(), passes, "{cases}: {output:?}");
        // If the version of the project has a flaw, only its maintainers can help.
        let flawed = format!(
            "*contents/src/withdrawn.txt*) echo '{other} records can be forged' ;;\n{cases}"
        );
        let output = script(home, "approved", &arguments, &flawed, &[]);
        assert_eq!(output.status.success(), passes, "{cases}: {output:?}");
        let error = String::from_utf8(output.stderr).unwrap();
        let theirs = error.contains("its maintainers have to update first: records can be forged");
        assert_eq!(
            theirs,
            !passes && cases.contains(&other),
            "{cases}: {error}"
        );
    }

    // A run in a private project never gets a signature, so none starts where one is needed.
    for (project, private, evidence, passes) in [
        ("example/sample", true, "attested", false),
        ("example/sample", true, "recorded", true),
        ("example/sample", false, "attested", true),
        ("other/project", true, "attested", true),
    ] {
        let event = serde_json::json!({"repository": {"private": private}}).to_string();
        std::fs::write(home.join("event.json"), event).unwrap();
        let policy = serde_json::json!({"workflows": [], "evidence": evidence}).to_string();
        std::fs::write(home.join("policy.json"), policy).unwrap();
        let facts = [("GITHUB_EVENT_PATH", "event.json")];
        let arguments = [project, "main", HEAD, "policy.json"];
        let output = script(home, "approved", &arguments, &intake(HEAD), &facts);
        assert_eq!(output.status.success(), passes, "{project}: {output:?}");
        let error = String::from_utf8(output.stderr).unwrap();
        assert_eq!(
            error.contains("evidence = \"recorded\""),
            !passes,
            "{error}"
        );
    }
}
