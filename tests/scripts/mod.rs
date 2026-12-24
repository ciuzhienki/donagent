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

/// Runs a script with a stand-in for the program of GitHub, whose cases a test chooses.
pub fn script(
    home: &Path,
    name: &str,
    arguments: &[&str],
    cases: &str,
    facts: &[(&str, &str)],
) -> Output {
    let program = home.join("gh");
    let text = format!(
        "#!/bin/sh\ncase \"$*\" in\n{cases}*--method*) echo \"$*\" >>calls.txt ;;\n*) echo \"HTTP 404: $*\" >&2; exit 1 ;;\nesac\n"
    );
    std::fs::write(&program, text).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(home.join("calls.txt"), "").unwrap();
    let path = format!("{}:{}", home.display(), std::env::var("PATH").unwrap());
    Command::new(format!("{}/scripts/{name}", env!("CARGO_MANIFEST_DIR")))
        .args(arguments)
        .env("PATH", path)
        .env("GITHUB_REPOSITORY", "example/sample")
        .env("GITHUB_SHA", HEAD)
        .env("GITHUB_RUN_ID", "1")
        .env("GITHUB_SERVER_URL", format!("file://{}", home.display()))
        .envs(facts.iter().copied())
        .current_dir(home)
        .output()
        .unwrap()
}
