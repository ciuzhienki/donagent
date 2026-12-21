use super::*;
use crate::{github::client, server};
use reqwest::StatusCode;
use tokio::net::TcpListener;

#[tokio::test]
async fn http_boundary_accepts_signed_requests_and_filters_worker_data() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let app = server::app(hub());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let http = client().unwrap();
    let webhook = || {
        http.post(format!("{base}/github/webhook"))
            .header("X-GitHub-Event", "issues")
            .header("X-GitHub-Delivery", "a-123")
    };
    let auth = key("ATLAS_TOKEN");
    let post = |route: &str| http.post(format!("{base}/v1/{route}")).bearer_auth(&auth);
    let get = |route: &str| http.get(format!("{base}/v1/{route}")).bearer_auth(&auth);
    assert_eq!(
        http.get(format!("{base}/health"))
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    assert_eq!(
        webhook().body(demo::ISSUE).send().await.unwrap().status(),
        401
    );
    let sig = demo::sign(&key("SYNDIC_WEBHOOK_SECRET"), demo::ISSUE);
    let result = webhook()
        .header("X-Hub-Signature-256", sig)
        .body(demo::ISSUE)
        .send()
        .await
        .unwrap();
    assert_eq!(result.status(), 200);
    assert_eq!(result.headers()["cache-control"], "no-store");
    assert_eq!(
        get("me")
            .send()
            .await
            .unwrap()
            .json::<Value>()
            .await
            .unwrap()["worker"],
        "atlas"
    );
    assert_eq!(
        http.post(format!("{base}/v1/claim"))
            .json(&json!({}))
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    assert_eq!(
        post("claim")
            .json(&json!({"role":"manager"}))
            .send()
            .await
            .unwrap()
            .status(),
        422
    );
    assert_eq!(
        post("claim")
            .body(vec![0u8; 129 * 1024])
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );
    let lease = post("claim")
        .json(&json!({}))
        .send()
        .await
        .unwrap()
        .json::<Grant>()
        .await
        .unwrap();
    assert_eq!(
        post("claim")
            .json(&json!({}))
            .send()
            .await
            .unwrap()
            .status(),
        204
    );
    let view = get("cases/1").send().await.unwrap().text().await.unwrap();
    assert!(!view.contains(&auth));
    assert!(!view.contains(&lease.receipt.token));
    assert_eq!(
        post("release")
            .json(&lease.receipt)
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    assert_eq!(
        post("release")
            .json(&lease.receipt)
            .send()
            .await
            .unwrap()
            .status(),
        409
    );
    let grant = post("claim")
        .json(&json!({}))
        .send()
        .await
        .unwrap()
        .json::<Grant>()
        .await
        .unwrap();
    let response = post("submit")
        .json(&report(
            &grant,
            Output::Decision {
                action: Action::Manual,
            },
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(response.json::<Value>().await.unwrap()["status"], "manual");
    server.abort();
}
