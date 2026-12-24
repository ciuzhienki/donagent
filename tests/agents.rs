//! Moves the agents to newer versions, with stand-ins for their makers.
use std::{
    collections::BTreeMap,
    path::Path,
    process::{Command, Output},
};

use aws_lc_rs::digest::{SHA256, SHA512, digest};
use serde_json::json;

mod scripts;

const FILE: &str = "agents/releases.toml";
const AGY: &str = "storage.googleapis.com/antigravity-public/antigravity-cli";
const CLAUDE: &str = "downloads.claude.ai/claude-code-releases";
/// Knows the pages that a test wrote.
const CURL: &str = r#"#!/usr/bin/env bash
while (($#)); do
  case $1 in
  --output) file=$2 && shift ;;
  https://*) page=${1#https://} ;;
  esac
  shift
done
cat "web/$page" >"${file:-/dev/stdout}""#;

fn write(home: &Path, name: &str, text: &str) {
    let path = home.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// Writes what the makers tell: the versions of `agy`, Claude Code, and Codex, and the address and the program of `agy`.
fn publish(home: &Path, [agy, claude, codex]: [&str; 3], address: &str, program: &str) {
    let updater = "antigravity-cli-auto-updater-974169037036.us-central1.run.app";
    let sum = hex::encode(digest(&SHA512, b"the program of agy"));
    let facts = json!({"version": agy, "url": format!("https://{address}"), "sha512": sum});
    let page = format!("web/{updater}/manifests/linux_amd64.json");
    write(home, &page, &facts.to_string());
    write(home, &format!("web/{address}"), program);

    write(home, &format!("web/{CLAUDE}/stable"), claude);
    let facts = json!({"platforms": {"linux-x64": {"checksum": "c".repeat(64)}}});
    let page = format!("web/{CLAUDE}/{claude}/manifest.json");
    write(home, &page, &facts.to_string());

    let assets = [("codex", "d"), ("codex-code-mode-host", "e")].map(|(name, digit)| {
        let name = format!("{name}-x86_64-unknown-linux-musl.tar.gz");
        let place = "https://github.com/openai/codex/releases/download";
        json!({"name": name, "digest": format!("sha256:{}", digit.repeat(64)), "browser_download_url": format!("{place}/rust-v{codex}/{name}")})
    });
    let facts = json!({"tag_name": format!("rust-v{codex}"), "assets": assets});
    write(home, "web/codex.json", &facts.to_string());
}

fn update(home: &Path, arguments: &[&str]) -> Output {
    let cases = "'api repos/openai/codex/releases/latest') cat web/codex.json ;;\n";
    scripts::script(home, "update/agents", arguments, cases, &[])
}

#[test]
fn agents_only_move_to_newer_versions_that_their_makers_vouch_for() {
    if !scripts::ready() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let start = include_str!("../agents/releases.toml");
    write(home, FILE, start);
    write(home, "curl", CURL);
    let steps = "git init --quiet && chmod +x curl";
    let mut shell = Command::new("sh");
    assert!(
        shell
            .args(["-c", steps])
            .current_dir(home)
            .status()
            .unwrap()
            .success()
    );
    let read = || std::fs::read_to_string(home.join(FILE)).unwrap();
    let address = format!("{AGY}/99.10.0-12/linux-x64/cli_linux_x64.tar.gz");
    let newer = ["99.10.0", "99.0.1", "99.0.2"];

    // Nothing changes if a maker has an older version, or none, or if the program is another one or somewhere else.
    let elsewhere = "example.com/antigravity-cli/99.10.0-12/linux-x64/cli_linux_x64.tar.gz";
    let program = "the program of agy";
    for (versions, address, program, reason) in [
        (["0.1.0"; 3], address.as_str(), program, ""),
        (
            ["99.10.0", "", "99.0.2"],
            &address,
            program,
            "claude tells no version",
        ),
        (
            ["99.10.0", "99.0.1", "x"],
            &address,
            program,
            "codex tells no version",
        ),
        (
            newer,
            &address,
            "another program",
            "is not the program that its maker tells of",
        ),
        (
            newer,
            elsewhere,
            program,
            "agy has moved to https://example.com",
        ),
    ] {
        publish(home, versions, address, program);
        let output = update(home, &[]);
        assert_eq!(output.status.success(), reason.is_empty(), "{output:?}");
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(error.contains(reason), "{error}");
        assert_eq!(read(), start);
    }

    publish(home, newer, &address, program);
    let output = update(home, &["--check"]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(read(), start);
    let output = update(home, &[]);
    assert!(output.status.success(), "{output:?}");
    let new = read();
    let changed: Vec<_> = new
        .lines()
        .zip(start.lines())
        .filter(|(new, old)| new != old)
        .map(|(new, _)| new.split(' ').next().unwrap())
        .collect();
    let all = ["version", "url", "sha256"];
    assert_eq!(changed, [&all[..], &all, &all, &all[1..]].concat());
    let tables: BTreeMap<String, toml::Value> = toml::from_str(&new).unwrap();
    let sum = hex::encode(digest(&SHA256, program.as_bytes()));
    let helper = &tables["codex"]["helpers"]["codex-code-mode-host"];
    for (table, version, sum) in [
        (&tables["agy"], "99.10.0", sum),
        (&tables["claude"], "99.0.1", "c".repeat(64)),
        (&tables["codex"], "99.0.2", "d".repeat(64)),
        (helper, "99.0.2", "e".repeat(64)),
    ] {
        assert!(table["url"].as_str().unwrap().contains(version), "{table}");
        assert_eq!(table["sha256"].as_str(), Some(sum.as_str()));
    }

    // The second time, there is nothing left to do.
    for arguments in [&["--check"][..], &[]] {
        let output = update(home, arguments);
        assert!(output.status.success(), "{output:?}");
        assert_eq!(read(), new);
    }
}
