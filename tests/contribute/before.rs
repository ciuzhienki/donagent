//! The check of a TDX job has to reject the base, or its answer proves nothing.
use serde_json::json;

use super::{
    program,
    scripts::{ready, script},
    write,
};

#[test]
fn the_check_must_reject_the_base_before_it_sees_the_answer() {
    if !ready() {
        return;
    }
    for (check, accepted) in [
        ("true", false),
        ("exit 2", false),
        ("exit 124", false),
        ("missing-command-for-the-test", false),
        ("docker-failure", false),
        ("no-exit-status", false),
        ("echo base_exit=0; touch scratch; test -f answer", true),
    ] {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        let plan = json!({"machine":"tdx", "policy": {
            "environment": {"image": "sample", "test": check, "variables": {}},
            "limits": {"minutes": 1},
        }});
        write(&home.join("run/plan.json"), &plan.to_string());
        write(&home.join("run/files/input"), "start\n");
        program(
            &home.join("docker"),
            r#"#!/usr/bin/env bash
set -eu
[[ $1 == run ]] || exit 0
[[ $* == *'--network none '* ]] || exit 125
[[ ${!#} != docker-failure ]] || exit 1
[[ ${!#} != no-exit-status ]] || exit 0
if [[ $* == *'/try/files,target=/work'* ]]; then
  cd run/try/files
else
  cd run/files
fi
while [[ $1 != sample ]]; do shift; done
shift
exec "$@"
"#,
        );
        let output = script(home, "contribute/try", &["run"], "", &[]);
        assert_eq!(output.status.success(), accepted, "{check}: {output:?}");
        assert!(!home.join("run/files/scratch").exists());
        if accepted {
            assert_eq!(output.stdout, b"base_exit=1\n");
            write(&home.join("run/files/answer"), "solved\n");
            let checked = script(home, "contribute/test", &["run"], "", &[]);
            assert_eq!(checked.stdout, b"passed=true\n", "{checked:?}");
        } else {
            assert!(output.stdout.is_empty());
        }
    }
}
