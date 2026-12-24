use super::*;
use std::process::Command;

#[test]
fn tdx_requires_an_explicit_platform_and_verifies_the_packed_answer() {
    if !ready() {
        return;
    }
    for platform in ["gcp", "phala"] {
        let sample = Sample::new();
        let home = sample.home.path();
        let run = home.join("run");
        let policy = home.join("donagent.toml");
        let plan = |provider| sample.request("you/runs", "other/project", "", provider);
        sample.policy(false);
        assert!(plan(platform).unwrap_err().contains("public project"));
        sample.settings(&json!({"visibility": "public"}));
        assert!(
            plan(platform)
                .unwrap_err()
                .contains("does not allow that TDX platform")
        );
        let base = std::fs::read_to_string(&policy).unwrap();
        let digest = "f".repeat(64);
        let rules = format!(
            "[jobs.count.tee]\ncommand='bash count'\n[jobs.count.tee.{platform}]\nkms='087d80f7f182dd44f184aa86ca34488853ebcc04f0c60d5294919a466b463831'\nos='{digest}'\ncompose='{digest}'\nmeasurement='{digest}'\n"
        );
        write(&policy, &format!("{base}{rules}"));
        assert!(
            plan(platform)
                .unwrap_err()
                .contains("cannot allow other machines")
        );
        let single = base
            .replace("run = \"make count\"\n", "")
            .replace("elsewhere = true\n", "");
        write(&policy, &format!("{single}{rules}"));
        for other in ["gcp", "phala"] {
            if other != platform {
                assert!(plan(other).is_err());
            }
        }
        let found = sample.request("you/runs", "other/project", "found", platform);
        assert!(found.unwrap_err().contains("without an answer branch"));
        let mut job = plan(platform).unwrap();
        let summary = std::fs::read_to_string(run.join("summary.md")).unwrap();
        for part in [
            "TDX can cost money",
            "uses `DONAGENT_TEE_KEY`",
            "exit 1 without the answer and 0 with it",
            "cloud worker is removed",
            "\n```text\nbash count\n```",
            "\n```text\nmake check\n```",
        ] {
            assert!(summary.contains(part), "{part}: {summary}");
        }
        assert!(!summary.contains("stand-in") && !summary.contains("unsigned answers"));
        assert_eq!(job["platform"], platform);
        assert_eq!(job["machine"], "tdx");
        let files = run.join("files");
        write(&files.join("count"), "echo answer\n");
        git(&files, &["init", "--quiet"]);
        git(&files, &["add", "."]);
        git(&files, &["commit", "--quiet", "-m", "task"]);
        job["base"] = json!(git(&files, &["rev-parse", "HEAD"]));
        write(&run.join("plan.json"), &job.to_string());
        let check = |step| {
            let result = Command::new("python3")
                .args(["-EB", "tee/check.py"])
                .arg(&run)
                .arg(step)
                .status()
                .unwrap();
            assert!(result.success());
        };
        check("run");
        let record = |exit| {
            script(
                home,
                "contribute/record",
                &["run"],
                "",
                &[
                    ("PASSED", "true"),
                    ("BASE_EXIT", exit),
                    ("WORKFLOW_SHA", HEAD),
                    ("GITHUB_REPOSITORY_ID", "5"),
                    ("GITHUB_ACTOR", "you"),
                    ("GITHUB_ACTOR_ID", "3"),
                ],
            )
        };
        for exit in ["", "0", "2"] {
            assert!(!record(exit).status.success());
        }
        let result = record("1");
        assert!(result.status.success(), "{result:?}");
        let saved: Value =
            serde_json::from_slice(&std::fs::read(run.join("record.json")).unwrap()).unwrap();
        assert_eq!(saved["tee"]["platform"], platform);
        assert_eq!(saved["cloud"]["base_exit"], 1);
        assert!(saved["seconds"].is_null() && saved["signer"].is_null());
        check("audit");
        for (field, value) in [
            ("/run", json!("other")),
            ("/task/kind", json!("pull")),
            ("/paths/0", json!("else.txt")),
            ("/policy/environment/test", json!("another check")),
            ("/platform", Value::Null),
            ("/rehearsal", json!(true)),
            ("/guest", json!(true)),
        ] {
            let mut changed = job.clone();
            *changed.pointer_mut(field).unwrap() = value;
            write(&run.join("plan.json"), &changed.to_string());
            let result = record("1");
            assert!(!result.status.success(), "{field} {result:?}");
        }
    }
}
