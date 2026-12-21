use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, Command, Stdio},
};

use ring::{digest, hmac};
use serde_json::{Value, json};

const BIN: &str = env!("CARGO_BIN_EXE_syndic");
const CONFIG: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/syndic.toml");
const ISSUE: &[u8] = include_bytes!("../examples/issue.json");
const PULL: &[u8] = include_bytes!("../examples/pull.json");

fn key(name: &str) -> String {
    hex::encode(digest::digest(&digest::SHA256, name.as_bytes()))
}

fn cmd() -> Command {
    let mut cmd = Command::new(BIN);
    cmd.env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap());
    if let Some(profile) = std::env::var_os("LLVM_PROFILE_FILE") {
        cmd.env("LLVM_PROFILE_FILE", profile);
    }
    cmd
}

fn call(command: &mut Command, input: &str, ok: bool) -> Value {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(
        out.status.success(),
        ok,
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    if ok {
        serde_json::from_slice(&out.stdout).unwrap()
    } else {
        Value::Null
    }
}

struct Service {
    child: Child,
    url: String,
}

impl Drop for Service {
    fn drop(&mut self) {
        if self.child.try_wait().unwrap().is_none() {
            self.child.kill().unwrap();
        }
        self.child.wait().unwrap();
    }
}

impl Service {
    fn start(dir: &Path) -> Self {
        let mut command = cmd();
        command
            .current_dir(dir)
            .args(["serve", "--config", CONFIG, "--listen", "127.0.0.1:0"]);
        for name in [
            "SYNDIC_WEBHOOK_SECRET",
            "ATLAS_TOKEN",
            "BIRCH_TOKEN",
            "SAGE_TOKEN",
            "GUEST_TOKEN",
            "CI_TOKEN",
            "OSAKA_TOKEN",
            "COLAB_TOKEN",
            "MODAL_TOKEN",
        ] {
            command.env(name, key(name));
        }
        let mut child = command.stderr(Stdio::piped()).spawn().unwrap();
        let mut line = String::new();
        BufReader::new(child.stderr.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let addr = line
            .split_once("listening on ")
            .expect(&line)
            .1
            .split_whitespace()
            .next()
            .unwrap();
        Self {
            child,
            url: format!("http://{addr}"),
        }
    }

    fn worker(&self, dir: &Path, token: &str, args: &[&str]) -> Command {
        let mut command = cmd();
        command
            .current_dir(dir)
            .env("SYNDIC_TOKEN", key(token))
            .args(["worker", "--server", &self.url])
            .args(args);
        command
    }

    async fn deliver(&self, event: &str, body: &'static [u8]) {
        let key = hmac::Key::new(hmac::HMAC_SHA256, key("SYNDIC_WEBHOOK_SECRET").as_bytes());
        let sig = hex::encode(hmac::sign(&key, body).as_ref());
        let result = reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .post(format!("{}/github/webhook", self.url))
            .header("X-GitHub-Delivery", "local-delivery")
            .header("X-GitHub-Event", event)
            .header("X-Hub-Signature-256", format!("sha256={sig}"))
            .body(body)
            .send()
            .await
            .unwrap();
        assert_eq!(result.status(), 200);
    }
}

#[tokio::test]
async fn service_and_independent_clients_complete_a_lease() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let service = Service::start(dir);
    service.deliver("issues", ISSUE).await;
    let atlas = |args: &[&str]| service.worker(dir, "ATLAS_TOKEN", args);
    let guest = |args: &[&str]| service.worker(dir, "GUEST_TOKEN", args);
    assert_eq!(call(&mut atlas(&["me"]), "", true)["level"], 3);
    assert_eq!(
        call(&mut guest(&["budget", "0"]), "", true)["daily_claims"],
        0
    );
    call(&mut guest(&["budget", "6"]), "", false);
    let plan = call(
        &mut atlas(&[
            "once",
            "--repo",
            "example/tools",
            "--kind",
            "plan",
            "--",
            BIN,
            "manage",
        ]),
        "",
        true,
    );
    assert_eq!(plan["status"], "active");
    let claim = ["claim", "--kind", "work", "--receipt", "job.lease.json"];
    assert_eq!(call(&mut guest(&claim), "", true)["status"], "idle");
    call(&mut guest(&["budget", "4"]), "", true);
    let job = call(&mut guest(&claim), "", true);
    assert_eq!(job["job"]["kind"], "work");
    assert!(!job.to_string().contains("token"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dir.join("job.lease.json"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    call(&mut guest(&claim), "", false);
    call(
        &mut guest(&["release", "--receipt", "job.lease.json"]),
        "",
        true,
    );
    // A failed local handler must release the work.
    call(
        &mut guest(&[
            "once",
            "--repo",
            "example/tools",
            "--kind",
            "work",
            "--",
            BIN,
            "manage",
        ]),
        "",
        false,
    );
    let another = call(
        &mut guest(&["claim", "--receipt", "next.lease.json"]),
        "",
        true,
    );
    assert_eq!(another["job"]["kind"], "work");
    assert_eq!(call(&mut guest(&["me"]), "", true)["remaining"], 1);
    let answer = json!({"summary":"Add an offline installation example", "output":{"type":"proposal","pull_number":9}});
    call(
        &mut guest(&["submit", "--receipt", "next.lease.json"]),
        &answer.to_string(),
        true,
    );
    assert_eq!(
        call(&mut atlas(&["status", "1"]), "", true)["reports"][1]["answer"],
        json!({
        "summary":"Add an offline installation example", "output":{"type":"proposal","pull_number":9,"patch":null}})
    );
    let decision = call(
        &mut atlas(&[
            "once",
            "--repo",
            "example/tools",
            "--kind",
            "decide",
            "--",
            BIN,
            "manage",
        ]),
        "",
        true,
    );
    assert_eq!(decision["status"], "manual");
    let result = call(
        cmd().current_dir(dir).args(["inspect", "--case", "1"]),
        "",
        true,
    );
    assert_eq!(result["state"], "manual");
    assert!(result.get("history").is_some());
    assert!(!result.to_string().contains("proof"));
    assert_eq!(
        call(cmd().current_dir(dir).arg("inspect"), "", true)[0]["case_id"],
        1
    );
}

#[test]
fn cli_checks_and_endpoint_restrictions() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("issue.json");
    std::fs::write(&path, ISSUE).unwrap();
    assert_eq!(
        call(cmd().arg("check").arg(&path), "", true)["status"],
        "passed"
    );
    std::fs::write(&path, r#"{"issue":{"title":"oops","body":"short"}}"#).unwrap();
    call(cmd().arg("check").arg(&path), "", false);
    assert_eq!(
        call(cmd().args(["validate", "--config", CONFIG]), "", true)["projects"],
        2
    );
    let out = cmd().arg("token").output().unwrap();
    assert!(out.status.success());
    assert_eq!(String::from_utf8(out.stdout).unwrap().trim().len(), 64);
    for wrong in [
        "http://example.org",
        "https://host.example/path",
        "http://user:pass@127.0.0.1",
        "ftp://127.0.0.1",
    ] {
        call(
            cmd()
                .env("SYNDIC_TOKEN", key("guest"))
                .args(["worker", "--server", wrong, "me"]),
            "",
            false,
        );
    }
}

#[tokio::test]
async fn volunteer_session_requires_scope_and_stops_at_its_local_limit() {
    let temp = tempfile::tempdir().unwrap();
    let service = Service::start(temp.path());
    service.deliver("issues", ISSUE).await;
    let mut command = service.worker(
        temp.path(),
        "ATLAS_TOKEN",
        &[
            "contribute",
            "--minutes",
            "1",
            "--jobs",
            "1",
            "--all-projects",
            "--kind",
            "plan,decide",
            "--",
            BIN,
            "manage",
        ],
    );
    let v = call(&mut command, "", true);
    assert_eq!(v["submitted"], 1);
    let no_scope = ["once", "--kind", "plan", "--", BIN, "manage"];
    call(
        &mut service.worker(temp.path(), "ATLAS_TOKEN", &no_scope),
        "",
        false,
    );
}

#[tokio::test]
async fn independent_pull_clients_cannot_override_the_read_only_server() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let service = Service::start(dir);
    service.deliver("pull_request", PULL).await;
    let inspect = || {
        call(
            cmd().current_dir(dir).args(["inspect", "--case", "1"]),
            "",
            true,
        )
    };
    let state = inspect();
    let manager = match state["tasks"][0]["invited"].as_str() {
        Some("atlas") => "ATLAS_TOKEN",
        Some("birch") => "BIRCH_TOKEN",
        other => panic!("Unexpected manager {other:?}"),
    };
    let manage = |kind: &str| {
        let args = [
            "once",
            "--repo",
            "example/docs",
            "--kind",
            kind,
            "--",
            BIN,
            "manage",
            "--reviewer",
            "sage",
            "--request-merge",
        ];
        call(&mut service.worker(dir, manager, &args), "", true)
    };
    assert_eq!(manage("plan")["status"], "active");
    let claim = |token: &str, kind: &str| {
        let receipt = format!("{kind}.lease.json");
        let args = [
            "claim",
            "--repo",
            "example/docs",
            "--kind",
            kind,
            "--receipt",
            &receipt,
        ];
        call(&mut service.worker(dir, token, &args), "", true)
    };
    assert_eq!(claim("OSAKA_TOKEN", "test")["status"], "idle");
    for (token, kind) in [
        ("OSAKA_TOKEN", "replicate"),
        ("SAGE_TOKEN", "review"),
        ("CI_TOKEN", "test"),
    ] {
        let job = claim(token, kind);
        assert_eq!(job["job"]["kind"], kind);
        assert_eq!(job["job"]["subject"]["pull"]["head"], "b".repeat(40));
        assert!(job.get("receipt").is_none());
    }
    let submit = |token: &str, kind: &str, output: Value| {
        let receipt = format!("{kind}.lease.json");
        let args = ["submit", "--receipt", &receipt];
        let body = json!({"summary":"Reviewed the example revision", "output":output});
        let reply = call(
            &mut service.worker(dir, token, &args),
            &body.to_string(),
            true,
        );
        assert_eq!(reply["status"], "active");
    };
    let passed = json!({"type":"test","suite":"docs","passed":true});
    submit(
        "SAGE_TOKEN",
        "review",
        json!({"type":"review","approved":true}),
    );
    submit("CI_TOKEN", "test", passed.clone());
    assert_eq!(manage("decide")["status"], "idle");
    submit("OSAKA_TOKEN", "replicate", passed);
    let decision = manage("decide");
    assert_eq!(decision["status"], "manual");
    assert!(decision["reason"].as_str().unwrap().contains("read-only"));
    let reports = inspect()["reports"].as_array().unwrap().clone();
    assert_eq!(reports.len(), 5);
    assert_eq!(
        reports.last().unwrap()["answer"]["output"]["action"],
        "merge"
    );
}
