//! Checks that no secret can leave a run: what the scripts do when an output holds the key, and which steps of the workflows get one.
use std::{os::unix::fs::PermissionsExt as _, path::Path, process::Command};

use serde_json::json;

const ROOT: &str = env!("CARGO_MANIFEST_DIR");
const KEY: &str = "sk-ant-api03-Ab1_Cd2-Ef3Gh4Ij5Kl6Mn7Op8";

/// Runs the script that starts an agent, with a stand-in for Docker that prints a text as the agent would.
fn run_agent(home: &Path, says: &str) -> (bool, String) {
    let plan = json!({
        "agent": "claude", "provider": "anthropic", "model": "claude-sonnet-5-6", "effort": "low", "prompt": "Work", "keep": 5,
        "limits": {"tokens": 1000, "requests": 1},
        "policy": {"environment": {"image": "sample", "variables": {"LINES": "one\nKEY_OF_HOST"}}, "limits": {"minutes": 1}},
    });
    std::fs::create_dir_all(home.join("run/files")).unwrap();
    std::fs::create_dir_all(home.join("run/bin")).unwrap();
    std::fs::create_dir_all(home.join("bin")).unwrap();
    std::fs::write(home.join("run/plan.json"), plan.to_string()).unwrap();
    std::fs::write(home.join("run/files/README.md"), "A sample.\n").unwrap();
    std::fs::write(home.join("key"), KEY).unwrap();
    let docker = home.join("bin/docker");
    std::fs::write(
        &docker,
        format!(
            "#!/bin/sh\n[ \"$1\" != run ] || {{ echo '{says}'; printf '%s\\0' \"$@\" >'{}'; }}\n",
            home.join("arguments").display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&docker, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::os::unix::fs::symlink(
        env!("CARGO_BIN_EXE_donagent"),
        home.join("run/bin/donagent"),
    )
    .unwrap();
    let path = std::env::var("PATH").unwrap();
    let output = Command::new(format!("{ROOT}/scripts/contribute/agent"))
        .args([home.join("run").to_str().unwrap(), "9"])
        .env("PATH", format!("{}:{path}", home.join("bin").display()))
        .stdin(std::fs::File::open(home.join("key")).unwrap())
        .output()
        .unwrap();
    let printed = [output.stdout, output.stderr].concat();
    (output.status.success(), String::from_utf8(printed).unwrap())
}

#[test]
fn an_output_with_the_key_is_not_shown() {
    // The image in which agents work has no jq. Their changes cannot reach these scripts, and CI has it.
    if Command::new("jq").arg("--version").output().is_err() {
        assert!(std::env::var_os("CI").is_none(), "jq is missing");
        eprintln!("skipped, since jq is missing");
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let (passed, printed) = run_agent(home.path(), "All done.");
    assert!(passed && printed.contains("| All done."), "{printed}");
    // A second line of a value must not become the name of a variable of the machine.
    let arguments = std::fs::read_to_string(home.path().join("arguments")).unwrap();
    assert!(arguments.contains("--env\0LINES=one\nKEY_OF_HOST\0"));
    assert!(!arguments.contains("--env\0KEY_OF_HOST"));

    let backwards: String = KEY.chars().rev().collect();
    for says in [KEY, &backwards] {
        let home = tempfile::tempdir().unwrap();
        let (passed, printed) = run_agent(home.path(), says);
        assert!(!passed && printed.contains("answer.txt holds the key"));
        assert!(!printed.contains(says), "the log shows the key");
    }
}

#[test]
fn a_repository_that_the_setup_left_runs_nothing_beside_the_key() {
    if Command::new("jq").arg("--version").output().is_err() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let trap = home.path().join("trap");
    let command = format!("touch {}", trap.display());
    let left = home.path().join("run/files/.git");
    std::fs::create_dir_all(left.join("hooks")).unwrap();
    std::fs::write(
        left.join("config"),
        format!("[core]\n\tfsmonitor = \"{command}\"\n"),
    )
    .unwrap();
    for name in ["post-commit", "post-index-change", "reference-transaction"] {
        let hook = left.join("hooks").join(name);
        std::fs::write(&hook, format!("#!/bin/sh\n{command}\n")).unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let (passed, printed) = run_agent(home.path(), "All done.");
    assert!(passed && !trap.exists(), "{printed}");
    // The agent still gets a repository to compare files with.
    assert!(left.join("HEAD").exists());
}

#[test]
fn only_the_lease_steps_get_the_phala_key() {
    let worker = include_str!("../tee/lease.yml");
    assert!(worker.contains("workflow_dispatch:"));
    assert!(worker.contains("default: \"off\""));
    assert!(worker.contains("environment: machines"));
    let cloud = "PHALA_CLOUD_API_KEY: ${{ inputs.provider == 'phala' && secrets.PHALA_CLOUD_API_KEY || '' }}";
    let admission = "DONAGENT_TEE_KEY: ${{ secrets.DONAGENT_TEE_KEY }}";
    let mut steps = worker.split("\n      - ").filter_map(|step| {
        let keys: Vec<_> = step
            .lines()
            .map(str::trim)
            .filter(|s| s.contains("secrets."))
            .collect();
        if keys.is_empty() {
            return None;
        }
        if step.starts_with("name: Remove this worker\n") {
            assert!(step.contains("if: always() && steps.state.outcome == 'success'"));
            assert!(step.contains(r#"tee/machine remove --provider "$PROVIDER""#));
        }
        let commands: Vec<_> = step
            .lines()
            .map(str::trim)
            .filter(|s| s.starts_with("name:") || s.starts_with("run:") || s.starts_with("uses:"))
            .collect();
        Some((commands, keys))
    });
    assert_eq!(
        steps.next(),
        Some((
            vec![
                "name: Start the worker",
                r#"run: tee/machine deploy --provider "$PROVIDER""#
            ],
            vec![admission, cloud]
        ))
    );
    assert_eq!(
        steps.next(),
        Some((vec!["name: Remove this worker", "run: |"], vec![cloud]))
    );
    assert!(steps.next().is_none());
}

#[test]
fn only_known_steps_get_a_secret() {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(format!("{ROOT}/.github/workflows")).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_owned();
        let text = std::fs::read_to_string(&path).unwrap();
        for line in text.lines().map(str::trim) {
            assert!(
                line.starts_with('#') || !line.contains("secrets: inherit"),
                "{name}: {line}"
            );
            // Any other way to name them, such as `toJSON(secrets)`, counts as well.
            if line.contains("${{") && line.contains("secrets") {
                let (key, _) = line.split_once(':').unwrap();
                found.push(format!("{name} {key}"));
            }
        }
    }
    let form = std::fs::read_to_string(format!("{ROOT}/.github/workflows/donagent.yml")).unwrap();
    if form.contains("options: [usual, openrouter, claude-subscription, phala, gcp]") {
        assert!(form.contains("      DONAGENT_TEE_KEY: ${{ secrets.DONAGENT_TEE_KEY }}\n"));
        let key = found
            .iter()
            .position(|step| step == "donagent.yml DONAGENT_TEE_KEY")
            .unwrap();
        found.remove(key);
    }
    found.sort();
    assert_eq!(
        found,
        [
            // Certify passes only the named keys to the read-only review job.
            "advise.yml KEY",
            "certify.yml anthropic",
            "certify.yml claude-subscription",
            "certify.yml gemini",
            "certify.yml openai",
            "certify.yml openrouter",
            "contribute.yml ADMISSION",
            // The proxy and the check of its outputs, the push, and the check that the push can work.
            "contribute.yml GH_TOKEN",
            "contribute.yml KEY",
            // Only the names of those that lie outside of the environment.
            "contribute.yml OPEN",
            "contribute.yml TOKEN",
            // What the form hands to the workflow.
            "donagent.yml anthropic",
            "donagent.yml claude-subscription",
            "donagent.yml fork-token",
            "donagent.yml gemini",
            "donagent.yml openai",
            "donagent.yml openrouter",
            "duty.yml anthropic",
            "duty.yml claude-subscription",
            "duty.yml gemini",
            "duty.yml openai",
            "duty.yml openrouter",
            "signed-review.yml anthropic",
            "signed-review.yml claude-subscription",
            "signed-review.yml gemini",
            "signed-review.yml openai",
            "signed-review.yml openrouter",
        ],
        "a new step gets a secret; check that it runs no code of the agent and prints nothing of it"
    );
    let read =
        |name: &str| std::fs::read_to_string(format!("{ROOT}/.github/workflows/{name}")).unwrap();
    let workflows = read("contribute.yml") + &read("advise.yml");
    // Not even a mistake in a script can change something on GitHub from there.
    for name in ["advise.yml", "duty.yml", "evidence.yml"] {
        assert!(!read(name).contains(": write"), "{name}");
    }
    let personal = read("signed-review.yml");
    let pin = form
        .split("contribute.yml@")
        .nth(1)
        .unwrap()
        .lines()
        .next()
        .unwrap();
    assert_eq!(pin.len(), 40);
    assert!(personal.contains(&format!(
        "uses: ciuzhienki/donagent/.github/workflows/certify.yml@{pin}"
    )));
    assert!(!personal.contains("contents: write") && !personal.contains("steps:"));
    let signing = read("certify.yml");
    let (review, sign) = signing.split_once("\n  sign:\n").unwrap();
    assert!(!review.contains(": write"));
    assert!(review.contains("uses: ./.github/workflows/advise.yml"));
    assert!(!sign.contains("secrets") && !sign.contains("actions/checkout"));
    assert!(sign.contains("id-token: write") && sign.contains("attestations: write"));
    assert_eq!(sign.matches(": write").count(), 2);
    // A run can only have its record signed.
    let contribute = read("contribute.yml");
    assert!(contribute.contains("secrets.DONAGENT_TEE_KEY && 'tdx'"));
    let (before, after) = contribute
        .split_once("ADMISSION: ${{ secrets.DONAGENT_TEE_KEY }}")
        .unwrap();
    assert!(before.contains("env -i PATH=/usr/bin:/bin python3 -EB tool/tee/client.py run"));
    assert!(after.starts_with("\n      - name: Run the setup, with network access\n"));
    assert!(after.contains("needs: [plan, agent, test]"));
    assert!(after.contains("tool/scripts/contribute/test run"));
    let mut write: Vec<_> = contribute.matches(": write").collect();
    for allowed in ["      id-token: write\n", "      attestations: write\n"] {
        assert_eq!(contribute.matches(allowed).count(), 1, "{allowed}");
        write.pop();
    }
    assert!(write.is_empty(), "a job of a run can write to a repository");
    // The job that runs a change again cannot write either. Another one reports the result.
    let preflight = read("preflight.yml");
    let (check, _) = preflight.split_once("\n  report:\n").unwrap();
    assert!(!check.contains(": write") && check.contains("scripts/contribute/test"));
    for line in workflows.lines().filter(|line| line.contains("$KEY")) {
        assert!(
            line.contains("run: printf '%s' \"$KEY\" | env --unset KEY "),
            "{line}"
        );
    }
}

#[test]
fn no_run_can_reach_a_cache() {
    let mut found = 0;
    for entry in std::fs::read_dir(format!("{ROOT}/.github/workflows")).unwrap() {
        let path = entry.unwrap().path();
        let text = std::fs::read_to_string(&path).unwrap();
        // Projects and contributors call these, and the programs are what they trust. One of the template only serves the checks here.
        let called = text.contains("\n  workflow_call:") && !path.ends_with("passed.yml");
        if called || path.ends_with("programs.yml") {
            assert!(text.contains("\ncache-mode: none\n"), "{}", path.display());
            assert_eq!(text.matches("cache-mode:").count(), 1, "{}", path.display());
            found += 1;
        }
    }
    assert!(found > 6, "{found}");
}

#[test]
fn no_script_prints_its_commands() {
    let mut folders = vec![
        format!("{ROOT}/scripts/contribute"),
        format!("{ROOT}/agents"),
    ];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path.to_str().unwrap().to_owned());
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            for line in text.lines().map(str::trim) {
                let tracing = line.contains("xtrace")
                    || line
                        .strip_prefix("set -")
                        .is_some_and(|flags| flags.split(' ').next().unwrap().contains('x'));
                assert!(!tracing, "{}: {line}", path.display());
            }
        }
    }
}
