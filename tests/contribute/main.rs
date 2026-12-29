//! Runs the scripts of a contribution without GitHub and without Docker.
use std::{os::unix::fs::PermissionsExt as _, path::Path, process::Command};

#[path = "../scripts/again.rs"]
mod again;
#[path = "../scripts/mod.rs"]
mod scripts;

mod before;
mod plan;
mod platform;
mod prepare;
mod publish;
mod send;
mod start;
mod submodules;

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// Writes a program that stands in for another one.
fn program(path: &Path, text: &str) {
    write(path, text);
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn git(directory: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .args(["-c", "user.name=x", "-c", "user.email=x@localhost", "-C"])
        .arg(directory)
        .args(arguments)
        .output()
        .unwrap();
    assert!(output.status.success(), "{arguments:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

#[test]
fn a_project_with_the_other_hash_gets_the_same() {
    again::with_sha_256(&[
        "a_contributor",
        "submodules_come",
        "without_rules",
        "tdx_requires",
    ]);
}
