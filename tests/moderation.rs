//! Check the rules of the project against local replies from GitHub.
mod scripts;

use scripts::{ready, script};
use serde_json::json;

const CASES: &str = r#"
*collaborators/*/permission*) cat access ;;
*donagent-moderation.json*) cat rules ;;
*labels=donagent-blocked*|'pr list'*) echo '[]' ;;
*labels=donagent-quality*) jq -n '[range(3) | {number:.,user:{id:7},created_at:((now - $offset)|todate)}]' --argjson offset "$(cat offset)" ;;
"#;

#[test]
fn exemptions_take_priority_and_a_pause_expires() {
    if !ready() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let state = |permission: &str, rules: &str, offset: u64| {
        std::fs::write(
            home.join("access"),
            json!({"permission":permission,"user":{"id":7}}).to_string(),
        )
        .unwrap();
        std::fs::write(home.join("rules"), rules).unwrap();
        std::fs::write(home.join("offset"), offset.to_string()).unwrap();
        let result = script(home, "blocked", &["you", "7", "--status"], CASES, &[]);
        assert!(result.status.success(), "{result:?}");
        String::from_utf8(result.stdout).unwrap().trim().to_string()
    };
    for role in ["admin", "maintain", "write"] {
        assert_eq!(state(role, r#"{"blocked":[7]}"#, 0), "exempt");
    }
    assert_eq!(
        state("read", r#"{"blocked":[7],"exempt":[7]}"#, 0),
        "exempt"
    );
    assert_eq!(
        state("read", r#"{"blocked":[7],"verified":[7]}"#, 0),
        "blocked"
    );
    assert_eq!(state("read", r#"{"verified":[7]}"#, 0), "verified");
    assert_eq!(state("read", "{}", 0), "paused");
    std::fs::write(
        home.join("event.json"),
        json!({
        "action":"synchronize","pull_request":{"number":8,"author_association":"NONE",
        "user":{"type":"User","login":"you","id":7}}})
        .to_string(),
    )
    .unwrap();
    let review = script(
        home,
        "block",
        &[],
        CASES,
        &[("GITHUB_EVENT_PATH", "event.json")],
    );
    assert!(review.status.success(), "{review:?}");
    assert_eq!(review.stdout, b"blocked=false\n");
    assert!(
        std::fs::read_to_string(home.join("calls.txt"))
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        script(home, "blocked", &["you", "7"], CASES, &[]).stdout,
        b"true\n"
    );
    assert_eq!(state("read", "{}", 604801), "ordinary");
    assert!(
        !script(home, "blocked", &["you", "8"], CASES, &[])
            .status
            .success()
    );
}

#[test]
fn only_new_work_by_its_author_can_get_a_quality_mark() {
    if !ready() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    std::fs::create_dir_all(home.join("run/bin")).unwrap();
    std::os::unix::fs::symlink(
        env!("CARGO_BIN_EXE_donagent"),
        home.join("run/bin/donagent"),
    )
    .unwrap();
    std::fs::write(
        home.join("run/donagent.toml"),
        include_str!("../.github/donagent.toml"),
    )
    .unwrap();
    std::fs::write(
        home.join("access"),
        r#"{"permission":"read","user":{"id":7}}"#,
    )
    .unwrap();
    std::fs::write(home.join("offset"), "604801").unwrap();
    for (action, sender, rules, marked) in [
        ("opened", 7, "{}", true),
        ("edited", 7, "{}", false),
        ("opened", 8, "{}", false),
        ("opened", 7, r#"{"verified":[7]}"#, false),
    ] {
        std::fs::write(home.join("rules"), rules).unwrap();
        std::fs::write(home.join("event.json"),json!({"action":action,"sender":{"id":sender},"issue":{"number":3,"title":"x","body":"","user":{"id":7,"type":"User","login":"you"}}}).to_string()).unwrap();
        let result = script(
            home,
            "moderation/quality",
            &["run"],
            CASES,
            &[("GITHUB_EVENT_PATH", "event.json")],
        );
        assert!(!result.status.success());
        let calls = std::fs::read_to_string(home.join("calls.txt")).unwrap();
        assert_eq!(
            calls.contains("labels[]=donagent-quality"),
            marked,
            "{result:?}"
        );
    }
}

#[test]
fn a_machine_returns_only_the_approved_answer() {
    if !ready() {
        return;
    }
    assert!(
        std::process::Command::new("python3")
            .args([
                "-B",
                concat!(env!("CARGO_MANIFEST_DIR"), "/worker/check.py")
            ])
            .status()
            .unwrap()
            .success()
    );
}

#[test]
fn personal_reviews_check_public_rules_without_collaborator_access() {
    if !ready() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    std::fs::write(home.join("rules"), r#"{"blocked":[7]}"#).unwrap();
    let check = |owner: &str, mode: &str| {
        let cases =
            format!("*collaborators/*) exit 1 ;;\n*'--jq .owner.id') echo {owner} ;;\n{CASES}");
        script(home, "blocked", &["you", "7", mode], &cases, &[])
    };
    assert_eq!(check("7", "--personal").stdout, b"false\n");
    assert_eq!(check("8", "--personal").stdout, b"true\n");
    assert!(!check("unknown", "--personal").status.success());
    assert!(!check("7", "--status").status.success());
}
