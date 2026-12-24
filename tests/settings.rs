//! Checks what a run asks of the settings of a contributor before it uses anything.
use std::{os::unix::fs::PermissionsExt as _, process::Command};

use scripts::{ready, script};
use serde_json::{Value, json};

mod scripts;

fn environment(reviewers: usize, branches: &Value) -> String {
    json!({
        "protection_rules": [{"type": "branch_policy"}, {"type": "required_reviewers", "reviewers": vec![json!({"type": "User"}); reviewers]}],
        "deployment_branch_policy": branches,
    })
    .to_string()
}

#[test]
fn a_key_needs_a_person_who_approves_its_use() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let only_main = json!({"protected_branches": false, "custom_branch_policies": true});
    let safe = environment(1, &only_main);
    let bare = json!({"protection_rules": [], "deployment_branch_policy": only_main}).to_string();
    let missing = "echo 'gh: Not Found (HTTP 404)' >&2; exit 1";
    let broken = "echo 'gh: Server Error (HTTP 500)' >&2; exit 1";
    for (answer, open, private, passes, says) in [
        (format!("echo '{safe}'"), "", false, true, ""),
        (
            format!("echo '{}'", environment(1, &Value::Null)),
            "",
            false,
            true,
            "::warning::Workflows on any branch",
        ),
        (
            format!("echo '{bare}'"),
            "",
            false,
            false,
            "no required reviewer",
        ),
        (
            format!("echo '{}'", environment(0, &only_main)),
            "",
            false,
            false,
            "no required reviewer",
        ),
        (
            missing.into(),
            "",
            false,
            false,
            "has no environment donagent",
        ),
        (broken.into(), "", false, false, "does not tell"),
        (
            format!("echo '{safe}'"),
            "gemini fork-token",
            false,
            false,
            "read these secrets: gemini fork-token",
        ),
        // A private repository may have no way to set this.
        (
            missing.into(),
            "",
            true,
            true,
            "::warning::example/sample has no",
        ),
        (
            format!("echo '{bare}'"),
            "openai ",
            true,
            true,
            "::warning::Every",
        ),
    ] {
        let event = json!({"repository": {"private": private}}).to_string();
        std::fs::write(home.join("event.json"), event).unwrap();
        let cases = format!("*environments/donagent*) {answer} ;;\n");
        let facts = [("GITHUB_EVENT_PATH", "event.json"), ("OPEN", open)];
        let output = script(home, "contribute/settings", &[], &cases, &facts);
        let printed = String::from_utf8(output.stdout.clone()).unwrap();
        assert_eq!(output.status.success(), passes, "{answer} {output:?}");
        assert!(printed.contains(says), "{printed}");
        assert!(!says.is_empty() || printed.is_empty(), "{printed}");
        assert_eq!(printed.contains("::error::"), !passes);
    }
}

#[test]
fn a_push_needs_a_token_for_chosen_repositories() {
    if !ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    std::fs::create_dir(home.join("run")).unwrap();
    std::fs::write(home.join("run/plan.json"), r#"{"fork": "me/sample"}"#).unwrap();
    // The stand-in only knows one fork, and writes down what it gets.
    let program = home.join("curl");
    let text = "#!/bin/sh\ncat >config.txt\ncase \"$*\" in *me/sample.git/info/refs?service=git-receive-pack) ;; *) exit 22 ;; esac\n";
    std::fs::write(&program, text).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    for (token, fork, passes, says) in [
        ("github_pat_1", "me/sample", true, ""),
        ("github_pat_1", "me/other", false, "cannot push to me/other"),
        ("ghp_1", "me/sample", false, "no fine-grained token"),
        ("", "me/sample", false, "no fine-grained token"),
    ] {
        let plan = json!({"fork": fork}).to_string();
        std::fs::write(home.join("run/plan.json"), plan).unwrap();
        std::fs::write(home.join("config.txt"), "").unwrap();
        let output = script(home, "contribute/reach", &["run"], "", &[("TOKEN", token)]);
        let printed = String::from_utf8(output.stdout.clone()).unwrap();
        assert_eq!(output.status.success(), passes, "{output:?}");
        assert!(
            printed.contains(says) && !printed.contains("_1"),
            "{printed}"
        );
        // Nothing else goes out.
        let sent = std::fs::read_to_string(home.join("config.txt")).unwrap();
        assert_eq!(sent.is_empty(), !token.starts_with("github_pat_"));
    }
}

#[test]
fn a_missing_key_stops_a_run_early() {
    let check = |provider: &str, key: &str| {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("key");
        std::fs::write(&file, key).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_donagent"))
            .args(["key", provider])
            .stdin(std::fs::File::open(&file).unwrap())
            .output()
            .unwrap();
        let printed = [output.stdout, output.stderr].concat();
        (output.status.success(), String::from_utf8(printed).unwrap())
    };
    for (provider, key, passes, says) in [
        ("anthropic", "sk-ant-api03-x", true, ""),
        ("gemini", "anything", true, ""),
        (
            "claude-subscription",
            "sk-ant-api03-x",
            true,
            "does not start with sk-ant-oat",
        ),
        ("openai", "", false, "has no key for openai"),
        ("openai", "my key", false, "more than a key"),
    ] {
        let (passed, printed) = check(provider, key);
        assert_eq!(passed, passes, "{printed}");
        assert!(
            printed.contains(says) && (key.is_empty() || !printed.contains(key)),
            "{printed}"
        );
        assert!(!says.is_empty() || printed.is_empty(), "{printed}");
    }
}
