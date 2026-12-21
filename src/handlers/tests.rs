use axum::{
    Json, Router,
    routing::{get, post},
};
use std::sync::Arc;
use tokio::net::TcpListener;

use super::*;
use crate::{demo, intake};

fn job(pr: bool) -> Job {
    let event = if pr {
        intake::parse("pull_request", demo::PULL)
    } else {
        intake::parse("issues", demo::ISSUE)
    };
    Job {
        kind: if pr { Kind::Test } else { Kind::Work },
        subject: event.unwrap().unwrap().subject,
        suite: pr.then(|| "docs".to_string()),
        reviewers: vec![],
        reports: vec![],
    }
}

#[test]
fn incomplete_patches_and_conflicts_fail_the_docs_suite() {
    let mut file = FilePatch {
        filename: "README.md".into(),
        status: "modified".into(),
        additions: 1,
        deletions: 0,
        patch: None,
    };
    assert!(!file.is_clean());
    for patch in [
        "+<<<<<<< branch",
        "+ok ",
        "+secret ghp_example",
        "+hidden\u{202e}text",
        "+hidden\u{1b}text",
        "+ok\n+extra",
        " context",
        "-removal",
    ] {
        file.patch = Some(patch.into());
        assert!(!file.is_clean());
    }
    file.patch = Some("+new text".into());
    assert!(file.is_clean());
    file.filename = "src/lib.rs".into();
    assert!(!file.is_clean());
}

#[tokio::test]
async fn local_model_receives_only_a_job_and_returns_a_proposal() {
    let app = Router::new().route(
        "/api/chat",
        post(async |Json(body): Json<Value>| {
            assert_eq!(body["model"], "local");
            assert_eq!(body["stream"], false);
            assert!(body.get("tools").is_none());
            let text = body["messages"][1]["content"].as_str().unwrap();
            assert!(text.contains("example/tools"));
            assert!(!text.contains("receipt"));
            Json(json!({"done":true,"message":{"content":"Describe the offline setup procedure."}}))
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/api/chat", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let answer = suggest_at(job(false), "local", &url).await.unwrap();
    assert!(matches!(
        answer.output,
        Output::Proposal {
            patch: None,
            pull_number: None
        }
    ));
    assert!(suggest(job(true), "local").await.is_err());
    server.abort();
}

#[tokio::test]
async fn document_runner_checks_the_revision_before_and_after_reading_files() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let hits = Arc::new(AtomicUsize::new(0));
    let reads = hits.clone();
    let app=Router::new()
        .route("/repos/example/docs/pulls/8",get(move || {
            let seen=reads.fetch_add(1,Ordering::SeqCst);
            async move { Json(json!({"base":{"sha":"a".repeat(40),"repo":{"id":1001}},
                "head":{"sha": if seen==3 {"c"} else {"b"}.repeat(40)}, "changed_files":1})) }
        }))
        .route("/repos/example/docs/pulls/8/files",get(async || {
            Json(json!([{"filename":"README.md","status":"modified","additions":1,"deletions":1,"patch":"-old\n+new"}]))
        }));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let answer = check_docs_at(job(true), &url).await.unwrap();
    assert!(matches!(answer.output, Output::Test { passed: true, .. }));
    assert!(check_docs_at(job(true), &url).await.is_err());
    assert_eq!(hits.load(Ordering::SeqCst), 4);
    assert!(check_docs(job(false)).await.is_err());
    server.abort();
}

#[tokio::test]
async fn reviewer_accepts_only_complete_structured_model_output() {
    let app=Router::new()
        .route("/repos/example/docs/pulls/8",get(async || {
            Json(json!({"base":{"sha":"a".repeat(40),"repo":{"id":1001}},"head":{"sha":"b".repeat(40)},"changed_files":1}))
        }))
        .route("/repos/example/docs/pulls/8/files",get(async || {
            Json(json!([{"filename":"README.md","status":"modified","additions":1,"deletions":1,"patch":"-old\n+new"}]))
        }))
        .route("/chat",post(async |Json(body):Json<Value>|{
            assert!(body.get("tools").is_none());
            assert_eq!(body["format"]["properties"]["approved"]["type"],"boolean");
            assert!(body["messages"][1]["content"].as_str().unwrap().contains("+new"));
            let content=match body["model"].as_str().unwrap() {
                "bad" => json!({"approved":"yes","summary":"unstructured approval"}),
                "extra" => json!({"approved":true,"summary":"bad keys","action":"merge"}),
                _ => json!({"approved":true,"summary":"Corrects a typo."}),
            };
            Json(json!({"done":true,"done_reason": if body["model"]=="cut" {"length"} else {"stop"},"message":{"content":content.to_string()}}))
        }));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    for model in ["bad", "extra", "cut", "good"] {
        let mut j = job(true);
        j.kind = Kind::Review;
        let result = review_at(j, model, &url, &format!("{url}/chat")).await;
        if model == "good" {
            assert_eq!(result.unwrap().output, Output::Review { approved: true });
        } else {
            assert!(result.is_err());
        }
    }
    server.abort();
}
