//! One link takes a contributor from setup to a request for a plan.
use std::{fs::File, path::Path};

use crate::{
    scripts::{command, ready},
    write,
};

pub(super) const ISSUE: &str = "https://github.com/other/project/issues/7";
const PULL: &str = "https://github.com/other/project/pull/7";
const FORBID: &str = "*) echo \"$*\" >>calls.txt; exit 1 ;;\n";

/// A contributor who already has a repository for runs. Record every change and stop on any unexpected call.
pub(super) const READY: &str = r#"
'api user --jq '*) echo you 3 ;;
'api repos/other/project --jq '*) jq -r "$4" project.json ;;
'api repos/other/project/issues/7 --jq '*) jq -r "$4" work.json ;;
'api repos/you/runs --jq '*) jq -r "$4" runs.json ;;
'api repos/you/runs/environments/donagent --jq '*) echo true ;;
'api repos/you/runs/environments/donagent/deployment-branch-policies --jq '*) echo branch:default ;;
'api repos/ciuzhienki/donagent/contents/.github/workflows/donagent.yml --jq '*) jq -r "$4" latest.json ;;
'api repos/you/runs/contents/.github/workflows/donagent.yml --jq '*) jq -r "$4" installed.json ;;
'secret list --repo you/runs '*) echo false ;;
'secret list --env donagent --repo you/runs '*) echo true ;;
'workflow run '*) printf '%s\n' "$*" >>calls.txt ;;
"#;

pub(super) fn join(
    home: &Path,
    arguments: &[&str],
    input: &str,
    cases: &str,
) -> (bool, String, String) {
    write(&home.join("answers"), input);
    let gh = format!("{cases}{FORBID}");
    let result = command(home, "join", arguments, &gh, &[])
        .stdin(File::open(home.join("answers")).unwrap())
        .output()
        .unwrap();
    let text = String::from_utf8([result.stdout, result.stderr].concat()).unwrap();
    let calls = std::fs::read_to_string(home.join("calls.txt")).unwrap();
    (result.status.success(), text, calls)
}

fn form(home: &Path, path: &str, sha: &str, content: &str) {
    let file = serde_json::json!({
        "type":"file","encoding":"base64","sha":sha,"content":content
    });
    write(&home.join(path), &file.to_string());
}

pub(super) fn project(home: &Path, url: &str) {
    form(home, "latest.json", &"c".repeat(40), "eA==\n");
    form(home, "installed.json", &"e".repeat(64), "eA==");
    write(
        &home.join("runs.json"),
        r#"{"full_name":"you/runs","owner":{"id":3},"private":false,"fork":false,"archived":false,"default_branch":"default"}"#,
    );
    write(
        &home.join("project.json"),
        r#"{"visibility":"public","archived":false,"full_name":"other/project","owner":{"id":77},"fork":false}"#,
    );
    write(
        &home.join("work.json"),
        &serde_json::json!({"state":"open", "html_url":url}).to_string(),
    );
}

#[test]
fn a_preview_never_needs_a_login_or_a_key() {
    let root = tempfile::tempdir().unwrap();
    for (link, input, part) in [
        (ISSUE, "1\nmodel\n\n\n", "agy with model via gemini"),
        (PULL, "3\nmodel\n", "No push"),
        ("other/project#7", "6\ncount\n\n", "Job count on GitHub"),
        (ISSUE, "compute\ncount\nmy/result\n", "branch my/result"),
        (ISSUE, "7\ncount\n", "measured phala worker"),
        (ISSUE, "8\ncount\n", "measured gcp worker"),
    ] {
        let (ok, text, calls) = join(root.path(), &["--dry-run", link], input, "");
        assert!(ok && calls.is_empty(), "{text} {calls}");
        for expected in ["other/project#7", "Offline preview", part, link] {
            assert!(text.contains(expected), "{text}");
        }
        assert_eq!(
            text.contains("provider may charge"),
            input.starts_with(['1', '3'])
        );
        assert_eq!(
            text.contains("answer from a branch"),
            input.contains("my/result")
        );
    }
}

#[test]
fn a_link_starts_only_the_requested_work_after_confirmation() {
    if !ready() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let start = "workflow run donagent.yml --repo you/runs --ref default -f project=other/project -f work=7";
    for (url, link, input, options) in [
        (
            ISSUE,
            "other/project#7",
            "1\nm\n\n\n",
            "agy -f provider=usual -f model=m -f tokens=1000000 -f daily-tokens=3000000",
        ),
        (
            ISSUE,
            ISSUE,
            "anthropic\nm\n20000\n80000\n",
            "claude -f provider=usual -f model=m -f tokens=20000 -f daily-tokens=80000",
        ),
        (
            PULL,
            PULL,
            "3\nm\n20000\n80000\n10\n",
            "claude -f provider=claude-subscription -f model=m -f tokens=20000 -f daily-tokens=80000 -f keep=10",
        ),
        (
            PULL,
            &format!("{PULL}#discussion_r123"),
            "4\nm\n50000\n70000\n",
            "codex -f provider=usual -f model=m -f tokens=50000 -f daily-tokens=70000",
        ),
        (
            ISSUE,
            &format!("{ISSUE}?tab=abc"),
            "5\nmaker/name:free\n\n\n",
            "codex -f provider=openrouter -f model=maker/name:free -f tokens=1000000 -f daily-tokens=3000000",
        ),
        (
            ISSUE,
            ISSUE,
            "6\ncount\n\n",
            "compute -f provider=usual -f model=count -f answer=",
        ),
        (
            ISSUE,
            ISSUE,
            "6\ncount\nwork/answer\n",
            "compute -f provider=usual -f model=count -f answer=work/answer",
        ),
        (
            ISSUE,
            ISSUE,
            "7\ncount\n",
            "compute -f provider=phala -f model=count -f answer=",
        ),
        (
            ISSUE,
            ISSUE,
            "8\ncount\n",
            "compute -f provider=gcp -f model=count -f answer=",
        ),
    ] {
        project(home, url);
        let cases = if options.starts_with("compute -f provider=usual") {
            format!("'secret '*) echo secret >>calls.txt; exit 1 ;;\n{READY}")
        } else {
            READY.into()
        };
        let args = if url == PULL {
            vec!["--revise", link, "runs"]
        } else {
            vec![link, "runs"]
        };
        let (ok, text, calls) = join(home, &args, &format!("{input}yes\n"), &cases);
        assert!(ok && text.contains("Open your run"), "{text} {calls}");
        let effort = if options.starts_with("compute") {
            ""
        } else {
            " -f effort=high"
        };
        assert_eq!(calls, format!("{start} -f agent={options}{effort}\n"));
    }
}

#[test]
fn invalid_input_never_becomes_public() {
    let root = tempfile::tempdir().unwrap();
    let name = "sk-example";
    let model = format!("1\n{name}\n\n\ny\n");
    let branch = format!("6\ncount\n{name}\ny\n");
    for (link, input) in [
        ("https://example.com/other/project/issues/7", ""),
        ("https://github.com/org/../issues/7", ""),
        ("other/project#0", ""),
        ("other/project#7/comment", ""),
        (ISSUE, "0\n"),
        (ISSUE, &model),
        (ISSUE, &branch),
        (ISSUE, "1\nmodel:online\n"),
        (ISSUE, "4\n\n"),
        (ISSUE, "4\nmodel\n19999\n"),
        (ISSUE, "1\nmodel\n50000\n3e6\n"),
        (ISSUE, "3\nmodel\n\n\n100\n"),
        (ISSUE, "6\n[jobs.name]\n"),
        (ISSUE, "6\ncount\n../answers\n"),
        (ISSUE, "6\ncount\nresults/.hidden\n"),
        (ISSUE, "6\ncount\nresults/old.lock\n"),
        (ISSUE, "6\ncount\nresults/old.lock/branch\n"),
        (ISSUE, "6\ncount\nresults/answer.\n"),
        (PULL, "6\n"),
    ] {
        let (ok, text, calls) = join(root.path(), &[link], input, "");
        assert!(
            !ok && calls.is_empty() && !text.contains(name),
            "{text} {calls}"
        );
    }
}

#[test]
fn no_changes_without_an_open_public_target_and_consent() {
    if !ready() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let ask = |link, reply: &str, cases: &str| {
        let input = format!("4\nmodel\n\n\n{reply}");
        let (ok, text, calls) = join(home, &[link, "runs"], &input, cases);
        assert!(!ok && calls.is_empty(), "{text} {calls}");
        text
    };
    project(home, ISSUE);
    for reply in ["", "\n", "n\n", "yesterday\n"] {
        assert!(ask(ISSUE, reply, READY).contains("Nothing has changed."));
    }
    assert!(ask(PULL, "y\n", READY).contains("as it appears"));
    form(home, "installed.json", &"a".repeat(64), "eQ==");
    assert!(ask(ISSUE, "y\nn\n", READY).contains("No run started"));
    write(&home.join("work.json"), r#"{"state":"closed"}"#);
    assert!(ask(ISSUE, "y\n", READY).contains("open and still"));
    project(home, ISSUE);
    for (key, value, reason) in [
        ("visibility", serde_json::json!("private"), "public"),
        ("archived", serde_json::json!(true), "active"),
        ("full_name", serde_json::json!("org/other"), "current name"),
    ] {
        let path = home.join("project.json");
        let mut data: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        data[key] = value;
        write(&path, &data.to_string());
        assert!(ask(ISSUE, "yes\n", READY).contains(reason));
        project(home, ISSUE);
    }
}

#[test]
fn a_first_run_checks_the_installed_workflow_before_asking_for_a_key() {
    if !ready() {
        return;
    }
    let directory = tempfile::tempdir().unwrap();
    let home = directory.path();
    project(home, ISSUE);
    let path = home.join("runs.json");
    let runs: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    for (field, message) in [
        ("fork", "separate repository"),
        ("archived", "active public"),
    ] {
        let mut other = runs.clone();
        other[field] = serde_json::json!(true);
        write(&path, &other.to_string());
        let (ok, text, calls) = join(home, &[ISSUE, "runs"], "1\nmodel\n\n\ny\n", READY);
        assert!(
            !ok && calls.is_empty() && text.contains(message),
            "{text} {calls}"
        );
    }
    write(&path, &runs.to_string());
    // A successful write followed by a different answer must leave the secret alone.
    let cases = format!(
        r#"
'api --method PUT repos/you/runs/contents/'*) echo install >>calls.txt; cp returned.json installed.json ;;
'secret list --env '*) echo false ;;
'secret set DONAGENT_GEMINI_KEY --env donagent --repo you/runs') echo secret >>calls.txt ;;
{READY}"#
    );
    for (content, matches) in [("eQ==", false), ("eA==", true)] {
        form(home, "installed.json", &"a".repeat(64), "eQ==");
        form(home, "returned.json", &"e".repeat(64), content);
        let (ok, text, calls) = join(home, &[ISSUE, "runs"], "1\nmodel\n\n\ny\ny\n", &cases);
        assert_eq!(ok, matches, "{text} {calls}");
        if matches {
            assert!(
                calls.starts_with("install\nsecret\nworkflow run donagent.yml "),
                "{calls}"
            );
        } else {
            assert!(text.contains("did not confirm the new workflow"), "{text}");
            assert_eq!(calls, "install\n");
        }
    }
}

#[test]
fn reviewing_a_pull_request_starts_only_a_review() {
    if !ready() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let input = "3\nclaude-opus-5-6\n";
    let (ok, text, calls) = join(
        home,
        &["--dry-run", "--review", "--effort", "high", PULL],
        input,
        "",
    );
    assert!(
        ok && calls.is_empty() && text.contains("--review --effort high"),
        "{text}"
    );
    assert!(!join(home, &["--review", ISSUE], input, "").0);
    assert!(!join(home, &["--certify", "--effort", "low", PULL], input, "").0);
    let (ok, text, calls) = join(home, &["--dry-run", "--certify", PULL], input, "");
    assert!(ok && calls.is_empty() && text.contains("--certify --effort high"));
    assert!(!join(home, &["--revise", ISSUE], input, "").0);
    assert!(!join(home, &["--revise", "--review", PULL], input, "").0);
    assert!(!join(home, &["--effort", "other", PULL], input, "").0);
    project(home, PULL);
    write(
        &home.join("duty.yml"),
        include_str!("../../.github/workflows/duty.yml"),
    );
    let mocks = r#"
*commits/main*) printf 'a%.0s' {1..40} ;;
*contents/.github/workflows/duty.yml*) cat duty.yml ;;
'api --method PUT repos/you/runs/contents/.github/workflows/review.yml '*)
    echo "${!#}" | cut -d= -f2- >form ;;
'api repos/you/runs/contents/.github/workflows/review.yml --jq '*)
    if [[ -f form ]]; then printf 'b%.0s' {1..40}; echo " $(cat form)"; else echo 'HTTP 404' >&2; exit 1; fi ;;
"#;
    let (ok, text, calls) = join(
        home,
        &["--review", "--effort", "high", PULL, "runs"],
        &format!("{input}yes\n"),
        &format!("{mocks}{READY}"),
    );
    assert!(ok, "{text} {calls}");
    assert_eq!(
        calls,
        "workflow run review.yml --repo you/runs --ref default -f project=other/project -f task=review -f number=7 -f effort=high -f agent=claude -f provider=claude-subscription -f model=claude-opus-5-6\n"
    );
    std::fs::rename(home.join("form"), home.join("ordinary")).unwrap();
    let mocks = mocks
        .replace("/review.yml", "/signed-review.yml")
        .replace("commits/main", "commits/chore/pinned-workflow");
    let (ok, text, calls) = join(
        home,
        &["--certify", "--keep", "5", PULL, "runs"],
        &format!("{input}yes\n"),
        &format!("{mocks}{READY}"),
    );
    assert!(
        ok && calls.contains("workflow run signed-review.yml") && calls.contains("-f keep=5"),
        "{text} {calls}"
    );
    let form = std::process::Command::new("base64")
        .arg(if cfg!(target_os = "macos") {
            "-D"
        } else {
            "-d"
        })
        .stdin(std::fs::File::open(home.join("form")).unwrap())
        .output()
        .unwrap();
    let form = String::from_utf8(form.stdout).unwrap();
    assert!(
        form.contains("workflows/certify.yml@")
            && form.contains("attestations: write")
            && !form.contains("contents: write"),
        "{form}"
    );
}

#[test]
fn a_reserve_only_applies_to_a_subscription_review() {
    let root = tempfile::tempdir().unwrap();
    let preview = |limit: &str, input: &str| {
        join(
            root.path(),
            &["--dry-run", "--certify", "--keep", limit, PULL],
            input,
            "",
        )
    };
    let claude = "3\nclaude-opus-5-6\n";
    for limit in ["0", "5", "99"] {
        let (ok, text, calls) = preview(limit, claude);
        assert!(
            ok && text.contains(&format!("--keep {limit}"))
                && text.contains(&format!("Keep {limit}%"))
                && calls.is_empty()
        );
    }
    for limit in ["100", "-1", "5.5", ""] {
        assert!(!preview(limit, claude).0);
    }
    assert!(!preview("5", "5\nopenai/gpt-6.3-astra\n").0);
}
