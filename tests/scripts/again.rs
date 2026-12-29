//! Runs tests a second time.
use std::process::Command;

/// Runs the tests of this program whose names have one of these words for a project whose commits have names of SHA-256, which some projects on GitHub use.
pub fn with_sha_256(words: &[&str]) {
    let output = Command::new(std::env::current_exe().unwrap())
        .args(words)
        .env("GIT_DEFAULT_HASH", "sha256")
        .output()
        .unwrap();
    let printed = String::from_utf8(output.stdout).unwrap();
    assert!(output.status.success(), "{printed}");
    assert!(!printed.contains(" 0 passed"), "{printed}");
}
