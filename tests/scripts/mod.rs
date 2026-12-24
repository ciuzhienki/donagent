//! Runs the scripts of the workflows without GitHub.
use std::{
    os::unix::fs::PermissionsExt as _,
    path::Path,
    process::{Command, Output},
};

pub const HEAD: &str = "cccccccccccccccccccccccccccccccccccccccc";

/// Whether jq is there. The image in which agents work has none. Their changes cannot reach these scripts, and CI has it.
pub fn ready() -> bool {
    let found = Command::new("jq").arg("--version").output().is_ok();
    assert!(found || std::env::var_os("CI").is_none(), "jq is missing");
    found
}

/// Puts a program in a directory.
pub fn program(home: &Path, name: &str, text: &str) {
    let path = home.join(name);
    std::fs::write(&path, format!("#!/usr/bin/env bash\n{text}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// What Git 3 chooses for a new repository, so a script has to say what it needs.
pub const GIT: [(&str, &str); 2] = [
    ("GIT_DEFAULT_HASH", "sha256"),
    ("GIT_DEFAULT_REF_FORMAT", "reftable"),
];

/// Gets a script ready, with a stand-in for the program of GitHub, whose cases a test chooses. It uses Bash, since the shell `sh` differs between systems.
pub fn command(
    home: &Path,
    name: &str,
    arguments: &[&str],
    cases: &str,
    facts: &[(&str, &str)],
) -> Command {
    let text = format!(
        "case \"$*\" in\n{cases}*donagent/contents/src/withdrawn.txt*) ;;\n*attestations/bulk-list*) echo 'HTTP 404' >&2; exit 1 ;;\n*--method*) echo \"$*\" >>calls.txt ;;\n*) echo \"HTTP 404: $*\" >&2; exit 1 ;;\nesac"
    );
    program(home, "gh", &text);
    std::fs::write(home.join("calls.txt"), "").unwrap();
    let path = format!("{}:{}", home.display(), std::env::var("PATH").unwrap());
    let mut command = Command::new(format!("{}/scripts/{name}", env!("CARGO_MANIFEST_DIR")));
    command
        .args(arguments)
        .env("PATH", path)
        .env("GITHUB_REPOSITORY", "example/sample")
        .env("GITHUB_SHA", HEAD)
        .env("GITHUB_REF", "refs/heads/main")
        .env("GITHUB_RUN_ID", "1")
        .env("GITHUB_RUN_ATTEMPT", "1")
        .env("GITHUB_SERVER_URL", format!("file://{}", home.display()))
        .envs(GIT)
        .envs(facts.iter().copied())
        .current_dir(home);
    command
}

/// Runs a script to its end.
pub fn script(
    home: &Path,
    name: &str,
    arguments: &[&str],
    cases: &str,
    facts: &[(&str, &str)],
) -> Output {
    let mut command = command(home, name, arguments, cases, facts);
    command.output().unwrap()
}
