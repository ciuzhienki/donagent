//! Drives the proxy as an agent would, through its socket, with a scripted server in the place of the provider.
#![allow(clippy::indexing_slicing, clippy::unwrap_used)]

use std::{
    io::Write as _,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    Json, Router,
    body::Body,
    extract::State,
    http::{HeaderMap, StatusCode, Uri},
    response::{IntoResponse as _, Response},
    routing::post,
};
use serde_json::{Value, json};
use tempfile::TempDir;

const KEY: &str = "test-key-1234";
const PATH: &str = "/v1/messages?beta=true";

/// What the provider received, as the target, the headers, and the body.
type Seen = Arc<Mutex<Vec<(String, HeaderMap, Value)>>>;

/// Answers by the name in `metadata`, so that each request picks what happens.
async fn provider(
    State(seen): State<Seen>,
    uri: Uri,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let wanted = body["metadata"]["user_id"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    seen.lock().unwrap().push((uri.to_string(), headers, body));
    let usage =
        r#"{"type":"message","model":"m-20260101","usage":{"input_tokens":10,"output_tokens":20}}"#;
    let events = [("content-type", "text/event-stream")];
    match wanted.as_str() {
        "busy" => (
            StatusCode::TOO_MANY_REQUESTS,
            [("retry-after", "7")],
            format!("slow down, {KEY} of org-a1b2c3"),
        )
            .into_response(),
        "unpaid" => (StatusCode::UNAUTHORIZED, format!("wrong key {KEY}")).into_response(),
        "plan" => (
            [("anthropic-ratelimit-unified-5h-utilization", "0.5")],
            usage,
        )
            .into_response(),
        "mark" => (
            [("anthropic-ratelimit-unified-7d-utilization", "0.8")],
            usage,
        )
            .into_response(),
        "over" => (
            StatusCode::TOO_MANY_REQUESTS,
            [("anthropic-ratelimit-unified-status", "rejected")],
        )
            .into_response(),
        "moved" => (
            StatusCode::TEMPORARY_REDIRECT,
            [("location", "https://example.org/")],
        )
            .into_response(),
        "silent" => (
            events,
            "data: {\"type\":\"message_start\",\"message\":{\"model\":\"m\"}}\n\n",
        )
            .into_response(),
        "broken" => {
            let parts = [Ok("data: {}\n\n"), Err(std::io::Error::other("lost"))];
            (events, Body::from_stream(futures_util::stream::iter(parts))).into_response()
        }
        "late" => {
            tokio::time::sleep(Duration::from_millis(500)).await;
            usage.into_response()
        }
        "slow" => {
            let part = futures_util::stream::once(async move {
                tokio::time::sleep(Duration::from_millis(500)).await;
                Ok::<_, std::io::Error>(format!("data: {usage}\n\n"))
            });
            (events, Body::from_stream(part)).into_response()
        }
        _ => usage.into_response(),
    }
}

/// The proxy, which ends with its test. One that a failed test leaves would hold the output of all tests open.
struct Proxy(Child);

impl Drop for Proxy {
    fn drop(&mut self) {
        self.0.kill().ok();
        self.0.wait().ok();
    }
}

struct Setup {
    home: TempDir,
    process: Proxy,
    client: reqwest::Client,
    seen: Seen,
}

impl Setup {
    async fn new(provider_name: &str, limits: [&str; 2]) -> Self {
        let seen = Seen::default();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let app = Router::new()
            .fallback(post(provider))
            .with_state(seen.clone());
        tokio::spawn(async move { axum::serve(listener, app).await });
        let home = tempfile::tempdir().unwrap();
        let process = start(home.path(), provider_name, limits, port, KEY);
        let socket = home.path().join("socket");
        for _ in 0..200 {
            if socket.exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let client = reqwest::Client::builder()
            .unix_socket(socket)
            .build()
            .unwrap();
        Self {
            home,
            process,
            client,
            seen,
        }
    }

    async fn send(&self, path: &str, body: &Value) -> reqwest::Response {
        self.client
            .post(format!("http://localhost{path}"))
            .header("x-api-key", "placeholder")
            .header("authorization", "Bearer placeholder")
            .header("anthropic-version", "2023-06-01")
            .header("accept-encoding", "gzip")
            .body(body.to_string())
            .send()
            .await
            .unwrap()
    }

    /// Sends a request that picks an answer of the provider, and returns the status and the text.
    async fn ask(&self, wanted: &str) -> (u16, String) {
        let answer = self.send(PATH, &message(wanted)).await;
        (
            answer.status().as_u16(),
            answer.text().await.unwrap_or_default(),
        )
    }

    /// Ends the proxy as a run does, and returns the ledger.
    async fn stop(mut self) -> Value {
        let id = self.process.0.id().to_string();
        assert!(Command::new("kill").arg(&id).status().unwrap().success());
        let process = tokio::task::spawn_blocking(move || self.process.0.wait().unwrap());
        assert!(process.await.unwrap().success());
        serde_json::from_slice(&std::fs::read(self.home.path().join("ledger.json")).unwrap())
            .unwrap()
    }
}

fn message(wanted: &str) -> Value {
    json!({"model": "m", "max_tokens": 1000, "messages": [], "metadata": {"user_id": wanted}})
}

fn start(home: &Path, provider: &str, limits: [&str; 2], port: u16, key: &str) -> Proxy {
    let path = |name: &str| -> PathBuf { home.join(name) };
    let mut process = Command::new(env!("CARGO_BIN_EXE_donagent"))
        .args([
            "proxy",
            "--provider",
            provider,
            "--model",
            "m",
            "--tokens",
            limits[0],
            "--keep=20",
            "--minutes=30",
            "--requests",
            limits[1],
        ])
        .arg("--socket")
        .arg(path("socket"))
        .arg("--ledger")
        .arg(path("ledger.json"))
        .arg(format!("--test-upstream=http://127.0.0.1:{port}"))
        .stdin(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    process
        .stdin
        .take()
        .unwrap()
        .write_all(key.as_bytes())
        .unwrap();
    Proxy(process)
}

#[tokio::test]
async fn the_provider_gets_the_key_and_the_agent_gets_the_answer() {
    let setup = Setup::new("anthropic", ["100000", "9"]).await;
    let (status, text) = setup.ask("").await;
    assert_eq!(status, 200);
    assert!(text.contains("m-20260101"));
    let (target, headers, body) = setup.seen.lock().unwrap().pop().unwrap();
    assert_eq!(body["output_config"]["effort"], "high");
    assert_eq!((target.as_str(), &body["max_tokens"]), (PATH, &json!(1000)));
    let header = |name: &str| headers.get(name).map(|value| value.to_str().unwrap());
    assert_eq!(header("x-api-key"), Some(KEY));
    assert_eq!(header("anthropic-version"), Some("2023-06-01"));
    assert_eq!(
        (header("authorization"), header("accept-encoding")),
        (None, Some("identity"))
    );

    let counted = setup
        .send(
            "/v1/messages/count_tokens",
            &json!({"model": "m", "messages": []}),
        )
        .await;
    assert_eq!(counted.status(), 200);
    let ledger = setup.stop().await;
    assert_eq!(
        (&ledger["simulated"], &ledger["tokens"], &ledger["requests"]),
        (&json!(true), &json!(30), &json!(2))
    );
    assert_eq!(ledger["sent_effort"], "high");
    let model = &ledger["models"][0];
    assert_eq!(
        (&model["requested"], &model["served"], &model["output"]),
        (&json!("m"), &json!("m-20260101"), &json!(20))
    );
}

#[tokio::test]
async fn failures_cost_only_what_may_have_been_used() {
    let setup = Setup::new("anthropic", ["100000", "9"]).await;
    let answer = setup.send(PATH, &message("busy")).await;
    assert_eq!(
        (
            answer.status().as_u16(),
            answer.headers()["retry-after"].to_str().unwrap()
        ),
        (429, "7")
    );
    assert_eq!(answer.text().await.unwrap(), "slow down, [key] of [...]");
    let (status, text) = setup.ask("unpaid").await;
    assert_eq!(status, 403);
    assert!(text.contains("refused the key") && !text.contains(KEY));
    // A redirect could carry the key to another host.
    assert_eq!(setup.ask("moved").await.0, 307);
    assert_eq!(setup.seen.lock().unwrap().len(), 3);

    setup.ask("silent").await;
    setup.ask("broken").await;
    let ledger = setup.stop().await;
    assert_eq!(
        (&ledger["failed"], &ledger["unmetered"]),
        (&json!(3), &json!(2))
    );
    let tokens = ledger["tokens"].as_u64().unwrap();
    assert!((4048..4400).contains(&tokens), "{tokens}");
}

#[tokio::test]
async fn an_agent_that_leaves_still_pays_for_its_answer() {
    let setup = Setup::new("anthropic", ["100000", "9"]).await;
    for wanted in ["slow", "late"] {
        let body = message(wanted);
        let request = setup.send(PATH, &body);
        tokio::time::timeout(Duration::from_millis(250), async {
            request.await.text().await
        })
        .await
        .unwrap_err();
    }
    // Until the answers are in, the ledger charges all that they could use.
    let path = setup.home.path().join("ledger.json");
    let early: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert!(early["tokens"].as_u64().unwrap() > 1000, "{early}");
    let ledger = setup.stop().await;
    assert_eq!(
        (&ledger["tokens"], &ledger["unmetered"]),
        (&json!(60), &json!(0))
    );
}

#[tokio::test]
async fn requests_outside_the_rules_never_reach_the_provider() {
    let setup = Setup::new("anthropic", ["4000", "2"]).await;
    let mut search = message("");
    search["tools"] = json!([{"type": "web_search_20250305", "name": "web_search"}]);
    let mut other = message("");
    other["model"] = json!("m-expensive");
    let mut long = message("");
    long["system"] = json!("x".repeat(4000));
    for (path, body, reason) in [
        ("/v1/files", message(""), "address"),
        (PATH, search, "only tools"),
        (PATH, other, "may only use m"),
        (PATH, long, "are left of the limit of 4000"),
        (PATH, json!({"messages": []}), "names no model"),
        (PATH, json!([]), "not a JSON object"),
    ] {
        let answer = setup.send(path, &body).await;
        assert_eq!(answer.status(), 403);
        let text = answer.text().await.unwrap();
        assert!(text.contains(reason), "{text}");
    }
    assert!(setup.seen.lock().unwrap().is_empty());

    // The second request may only have what the first one left.
    setup.ask("").await;
    let mut greedy = message("");
    greedy["max_tokens"] = json!(64_000);
    assert_eq!(setup.send(PATH, &greedy).await.status(), 200);
    let cap = setup.seen.lock().unwrap().last().unwrap().2["max_tokens"]
        .as_u64()
        .unwrap();
    assert!((2000..2946).contains(&cap), "{cap}");
    assert!(setup.ask("").await.1.contains("limit of 2 requests"));
    assert_eq!(setup.stop().await["refused"], 7);
}

#[tokio::test]
async fn what_an_agent_repeats_does_not_count_for_more_than_before() {
    let setup = Setup::new("anthropic", ["9000", "9"]).await;
    let mut body = message("");
    let block = |letter: &str| json!({"role": "user", "content": letter.repeat(2500)});
    // Together, these have more bytes than the limit has tokens, but the provider counts ten tokens for each request.
    for letter in ["a", "b", "c", "d"] {
        body["messages"].as_array_mut().unwrap().push(block(letter));
        assert_eq!(setup.send(PATH, &body).await.status(), 200, "{letter}");
    }
    assert!(body.to_string().len() > 9000);
    // With another header, the provider could count what it left out before.
    let other = setup.client.post(format!("http://localhost{PATH}"));
    let other = other.header("anthropic-beta", "x").body(body.to_string());
    assert_eq!(other.send().await.unwrap().status(), 403);
    // Nobody knows how much something new counts for.
    body["system"] = json!("e".repeat(9000));
    assert_eq!(setup.send(PATH, &body).await.status(), 403);

    let left = setup.home.path().join("left");
    let text = std::fs::read_to_string(&left).unwrap();
    assert!(
        text.starts_with("8880 of 9000 tokens, 5 of 9 requests, and ")
            && text.ends_with("the last request took 30 tokens\n"),
        "{text}"
    );
    // It stays up to date while the agent sends nothing.
    std::fs::remove_file(&left).unwrap();
    for _ in 0..100 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        if left.exists() {
            return;
        }
    }
    panic!("the file did not come back");
}

#[tokio::test]
async fn a_subscription_keeps_what_its_person_needs() {
    let setup = Setup::new("claude-subscription", ["100000", "9"]).await;
    let answer = setup.send(PATH, &message("plan")).await;
    // How much of the plan is used is nothing for the agent, which could tell others.
    assert!(
        !answer
            .headers()
            .contains_key("anthropic-ratelimit-unified-5h-utilization")
    );
    let (_, headers, body) = setup.seen.lock().unwrap().pop().unwrap();
    assert_eq!(body["output_config"]["effort"], "high");
    assert_eq!(headers["authorization"], format!("Bearer {KEY}").as_str());
    assert!(!headers.contains_key("x-api-key"));
    assert_eq!(setup.ask("mark").await.0, 200);
    let (status, text) = setup.ask("plan").await;
    assert!(status == 403 && text.contains("7d limit"), "{text}");
    let ledger = setup.stop().await;
    assert_eq!(
        [&ledger["requests"], &ledger["failed"], &ledger["refused"]],
        [2, 0, 1]
    );
    assert_eq!(ledger["provider"], "claude-subscription");

    // The plan has no room for the first one, so the agent need not try again.
    let setup = Setup::new("claude-subscription", ["100000", "9"]).await;
    for wanted in ["over", "plan"] {
        let (status, text) = setup.ask(wanted).await;
        assert!(status == 403 && text.contains("no more requests for now"));
    }
    assert_eq!(setup.seen.lock().unwrap().len(), 1);

    // A provider that does not say how much is left may take no second request.
    let setup = Setup::new("claude-subscription", ["100000", "9"]).await;
    assert_eq!(setup.ask("").await.0, 200);
    assert!(setup.ask("plan").await.1.contains("does not say"));

    // One that comes meanwhile waits for what the reply to the first says.
    let setup = Setup::new("claude-subscription", ["100000", "9"]).await;
    let second = async {
        while setup.seen.lock().unwrap().is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        setup.ask("plan").await
    };
    let (first, second) = tokio::join!(setup.ask("late"), second);
    assert!(first.0 == 200 && second.1.contains("does not say"));
    assert_eq!(setup.seen.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn codex_requests_get_a_cap_and_are_not_stored() {
    let setup = Setup::new("openai", ["100000", "9"]).await;
    let answer = setup
        .send("/v1/responses", &json!({"model": "m-preview", "input": []}))
        .await;
    assert_eq!(answer.status(), 200);
    let (_, headers, body) = setup.seen.lock().unwrap().pop().unwrap();
    assert_eq!(body["reasoning"]["effort"], "high");
    assert_eq!(headers["authorization"], format!("Bearer {KEY}").as_str());
    assert_eq!(
        (&body["store"], &body["max_output_tokens"]),
        (&json!(false), &json!(64_000))
    );
    let refused = setup
        .send("/v1/responses", &json!({"model": "m", "background": true}))
        .await;
    assert_eq!(refused.status(), 400);
    // The record names the model that the owner of the project accepted.
    assert_eq!(setup.stop().await["models"][0]["requested"], "m");
}

#[test]
fn a_proxy_without_a_key_does_not_start() {
    let home = tempfile::tempdir().unwrap();
    for key in ["", "two words"] {
        let mut process = start(home.path(), "gemini", ["1", "1"], 9, key);
        assert!(!process.0.wait().unwrap().success());
    }
    let elsewhere = Command::new(env!("CARGO_BIN_EXE_donagent"))
        .args([
            "proxy",
            "--provider=gemini",
            "--model=m",
            "--tokens=1",
            "--requests=1",
            "--minutes=1",
            "--socket=s",
            "--ledger=l",
        ])
        .arg("--test-upstream=http://example.org:80")
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&elsewhere.stderr).contains("use http://127.0.0.1:PORT"));
}

#[tokio::test]
async fn a_different_effort_is_refused_before_any_charge() {
    let setup = Setup::new("anthropic", ["100000", "9"]).await;
    let mut body = message("");
    body["output_config"] = json!({"effort":"low"});
    let response = setup.send(PATH, &body).await;
    assert_eq!(response.status(), 403);
    assert!(setup.seen.lock().unwrap().is_empty());
    let ledger = setup.stop().await;
    assert_eq!(ledger["tokens"], 0);
    assert_eq!(ledger["refused"], 1);
}
