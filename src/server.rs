use std::{sync::Arc, time::Duration};

use anyhow::Result;
use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use chrono::Utc;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use tokio::net::TcpListener;

use crate::{
    github::Github,
    protocol::{Claim, Fault, Receipt, Report},
    store::Hub,
};

fn header<'a>(headers: &'a HeaderMap, field: &str) -> &'a str {
    let mut values = headers.get_all(field).iter();
    let first = values.next().and_then(|v| v.to_str().ok()).unwrap_or("");
    if values.next().is_some() { "" } else { first }
}

fn json_body<T: DeserializeOwned>(bytes: Bytes) -> Result<T> {
    serde_json::from_slice(&bytes)
        .map_err(|_| Fault(422, "Invalid JSON or unexpected fields").into())
}

fn reply<T: Serialize>(result: Result<Option<T>>) -> Response {
    let mut response = match result {
        Ok(Some(value)) => Json(value).into_response(),
        Ok(None) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => {
            let (status, message) = match error.downcast_ref::<Fault>() {
                Some(Fault(code, message)) => (
                    StatusCode::from_u16(*code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
                    *message,
                ),
                None => {
                    crate::log("E", "request", "coordinator error");
                    (StatusCode::INTERNAL_SERVER_ERROR, "Coordinator error")
                }
            };
            (status, Json(json!({"error":message}))).into_response()
        }
    };
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    response
}

async fn blocking<T: Serialize + Send + 'static>(
    task: impl FnOnce() -> Result<Option<T>> + Send + 'static,
) -> Response {
    reply(
        tokio::task::spawn_blocking(task)
            .await
            .unwrap_or_else(|e| Err(e.into())),
    )
}

fn identify(hub: &Hub, headers: &HeaderMap) -> Result<String> {
    hub.credentials
        .identify(header(headers, "authorization"))
        .ok_or_else(|| Fault(401, "Invalid bearer token").into())
}

async fn webhook(State(hub): State<Arc<Hub>>, headers: HeaderMap, bytes: Bytes) -> Response {
    blocking(move || {
        hub.webhook(
            header(&headers, "x-github-delivery"),
            header(&headers, "x-github-event"),
            header(&headers, "x-hub-signature-256"),
            &bytes,
            Utc::now().timestamp(),
        )
        .map(Some)
    })
    .await
}

async fn claim(State(hub): State<Arc<Hub>>, headers: HeaderMap, bytes: Bytes) -> Response {
    blocking(move || {
        hub.claim(
            &identify(&hub, &headers)?,
            &json_body::<Claim>(bytes)?,
            Utc::now().timestamp(),
        )
    })
    .await
}

async fn submit(State(hub): State<Arc<Hub>>, headers: HeaderMap, bytes: Bytes) -> Response {
    blocking(move || {
        hub.submit(
            &identify(&hub, &headers)?,
            &json_body::<Report>(bytes)?,
            Utc::now().timestamp(),
        )
        .map(Some)
    })
    .await
}

async fn release(State(hub): State<Arc<Hub>>, headers: HeaderMap, bytes: Bytes) -> Response {
    blocking(move || {
        hub.release(
            &identify(&hub, &headers)?,
            &json_body::<Receipt>(bytes)?,
            Utc::now().timestamp(),
        )
        .map(Some)
    })
    .await
}

async fn budget(State(hub): State<Arc<Hub>>, headers: HeaderMap, bytes: Bytes) -> Response {
    blocking(move || {
        hub.budget(
            &identify(&hub, &headers)?,
            json_body::<crate::protocol::Budget>(bytes)?.daily_claims,
        )
        .map(Some)
    })
    .await
}

async fn me(State(hub): State<Arc<Hub>>, headers: HeaderMap) -> Response {
    blocking(move || {
        hub.me(&identify(&hub, &headers)?, Utc::now().timestamp())
            .map(Some)
    })
    .await
}

async fn status(State(hub): State<Arc<Hub>>, headers: HeaderMap, Path(id): Path<i64>) -> Response {
    blocking(move || hub.status(&identify(&hub, &headers)?, id).map(Some)).await
}

pub fn app(hub: Arc<Hub>) -> Router {
    Router::new()
        .route(
            "/health",
            get(async || Json::<Value>(json!({"status":"ok"}))),
        )
        .route("/v1/me", get(me))
        .route("/v1/budget", post(budget))
        .route("/v1/claim", post(claim))
        .route("/v1/submit", post(submit))
        .route("/v1/release", post(release))
        .route("/v1/cases/{id}", get(status))
        .layer(DefaultBodyLimit::max(128 * 1024))
        .route(
            "/github/webhook",
            post(webhook).layer(DefaultBodyLimit::max(1024 * 1024)),
        )
        .with_state(hub)
}

pub async fn serve(hub: Arc<Hub>, listener: TcpListener) -> Result<()> {
    let api = Github::new()?;
    let router = app(hub.clone());
    let worker = async move {
        loop {
            if api.process(&hub).await.is_err() {
                crate::log("E", "merge", "queue processing failed");
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    };
    let shutdown = async {
        if tokio::signal::ctrl_c().await.is_err() {
            crate::log("E", "serve", "signal handler failed");
        }
    };
    tokio::select! {
        result = axum::serve(listener, router).with_graceful_shutdown(shutdown) => result?,
        () = worker => {}
    }
    Ok(())
}
