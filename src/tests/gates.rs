use super::*;
use crate::github::Github;
use axum::{
    Json, Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, Method, StatusCode, Uri},
};
use std::sync::{
    Mutex,
    atomic::{AtomicUsize, Ordering},
};
use tokio::net::TcpListener;

struct Mock {
    mode: &'static str,
    h: Arc<Hub>,
    reads: AtomicUsize,
    writes: Mutex<Vec<Value>>,
}

impl Mock {
    fn info(&self) -> Value {
        let mut v: Value =
            serde_json::from_slice::<Value>(demo::PULL).unwrap()["pull_request"].clone();
        let read = self.reads.fetch_add(1, Ordering::SeqCst);
        v["base"]["repo"] = json!({"id":1001,"full_name":DOCS,"private":false});
        v["mergeable"] = json!(true);
        v["mergeable_state"] = json!("clean");
        v["commits"] = json!(1);
        v["changed_files"] = json!(1);
        match self.mode {
            "conflict" => v["mergeable"] = json!(false),
            "checking" => v["mergeable"] = Value::Null,
            "blocked" => v["mergeable_state"] = json!("blocked"),
            "reopened" => v["draft"] = json!(true),
            "multi" => v["commits"] = json!(2),
            "private" => v["base"]["repo"]["private"] = json!(true),
            "author" => v["user"]["id"] = json!(11),
            "wrong-branch" => v["base"]["ref"] = json!("release"),
            "text-changed" => v["body"] = json!("A different body"),
            "partial" => v["changed_files"] = json!(2),
            "moved" if read > 0 => v["head"]["sha"] = json!("c".repeat(40)),
            "new-event" if read > 0 => {
                let data = changed(demo::PULL, |event| {
                    event["action"] = json!("closed");
                    event["pull_request"]["state"] = json!("closed");
                    event["pull_request"]["updated_at"] = json!("2026-06-03T10:00:00Z");
                });
                deliver(&self.h, &data).unwrap();
            }
            _ => {}
        }
        v
    }

    fn file(&self) -> Value {
        let mut file = json!({"filename":"README.md","status":"modified","changes":2,"additions":1,"deletions":1,
            "patch":"@@ -1 +1 @@\n-old\n+new","sha":"f".repeat(40)});
        match self.mode {
            "workflow" => file["filename"] = json!(".github/workflows/ci.yml"),
            "rename" => file["status"] = json!("renamed"),
            "binary" => file["patch"] = Value::Null,
            "oversized" => {
                file["additions"] = json!(100);
                file["changes"] = json!(101);
                file["patch"] = json!(format!("-before\n{}", "+after\n".repeat(100)));
            }
            "mismatched-count" => file["changes"] = json!(1),
            "incomplete-patch" => file["patch"] = json!("+new"),
            "conflict-marker" => file["patch"] = json!("-old\n+<<<<<<< unsolved"),
            "unsafe-patch" => file["patch"] = json!("-old\n+unsafe\u{202e}text"),
            "wrong-blob" => file["sha"] = json!("d".repeat(40)),
            _ => {}
        }
        json!([file])
    }

    fn tree(&self, current: bool) -> Value {
        let id = if current { "d" } else { "c" };
        let blob = if current { "f" } else { "e" };
        let mut entry = json!({"path":"README.md","sha":blob.repeat(40),"mode":"100644","type":"blob","size":50});
        if current {
            match self.mode {
                "symlink" => entry["mode"] = json!("120000"),
                "executable" => entry["mode"] = json!("100755"),
                "large-file" => entry["size"] = json!(65537),
                _ => {}
            }
        }
        let mut tree = vec![entry];
        if current && self.mode == "hidden" {
            tree.push(json!({"path":"build.rs","sha":"a".repeat(40),"mode":"100644","type":"blob","size":50}));
        }
        json!({"sha":id.repeat(40),"truncated":self.mode=="truncated","tree":tree})
    }
}

async fn fake(
    State(mock): State<Arc<Mock>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    data: Bytes,
) -> (StatusCode, Json<Value>) {
    assert_eq!(
        headers["authorization"],
        format!("Bearer {}", key("DOCS_MERGE"))
    );
    let path = uri.path().strip_prefix("/repos/example/docs/").unwrap();
    let base = "a".repeat(40);
    let head = "b".repeat(40);
    if method == Method::PUT {
        assert_eq!(path, "pulls/8/merge");
        mock.writes
            .lock()
            .unwrap()
            .push(serde_json::from_slice(&data).unwrap());
        let status = match mock.mode {
            "denied" => StatusCode::CONFLICT,
            "uncertain" => StatusCode::BAD_GATEWAY,
            _ => StatusCode::OK,
        };
        return (status, Json(json!({"merged":mock.mode!="no-confirmation"})));
    }
    assert_eq!(method, Method::GET);
    let v = match path {
        "pulls/8" => mock.info(),
        "pulls/8/files" => mock.file(),
        "branches/main" => {
            json!({"protected":mock.mode!="unprotected","commit":{"sha":if mock.mode=="behind" {&head} else {&base}}})
        }
        path if path == format!("git/commits/{base}") => {
            json!({"sha":base,"tree":{"sha":"c".repeat(40)}})
        }
        path if path == format!("git/commits/{head}") => {
            json!({"sha":head,"tree":{"sha":"d".repeat(40)},
            "parents":[{"sha":if mock.mode=="parent" {&head} else {&base}}]})
        }
        path if path == format!("git/trees/{}", "c".repeat(40)) => mock.tree(false),
        path if path == format!("git/trees/{}", "d".repeat(40)) => mock.tree(true),
        _ => panic!("Unexpected path {path}"),
    };
    (StatusCode::OK, Json(v))
}

async fn exercise(mode: &'static str) -> (Value, Vec<Value>) {
    let h = hub();
    queue(&h);
    let mock = Arc::new(Mock {
        mode,
        h: h.clone(),
        reads: AtomicUsize::new(0),
        writes: Mutex::new(vec![]),
    });
    let app = Router::new().fallback(fake).with_state(mock.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let github = Github::simulated(format!("http://{}", listener.local_addr().unwrap())).unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    assert!(github.process(&h).await.unwrap());
    assert!(!github.process(&h).await.unwrap());
    server.abort();
    let view = h
        .status("atlas", if mode == "new-event" { 2 } else { 1 })
        .unwrap();
    let writes = mock.writes.lock().unwrap().clone();
    (view, writes)
}

#[tokio::test]
async fn successful_merge_sends_one_head_pinned_request() {
    let (state, writes) = exercise("ok").await;
    assert_eq!(state["state"], "merged");
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0]["merge_method"], "squash");
    assert_eq!(writes[0]["sha"], "b".repeat(40));
    assert!(!state.to_string().contains(&key("DOCS_MERGE")));
}

#[tokio::test]
async fn unsafe_or_incomplete_diff_never_reaches_the_write_endpoint() {
    for mode in [
        "conflict",
        "checking",
        "blocked",
        "reopened",
        "multi",
        "private",
        "author",
        "wrong-branch",
        "text-changed",
        "partial",
        "moved",
        "workflow",
        "rename",
        "binary",
        "oversized",
        "incomplete-patch",
        "mismatched-count",
        "conflict-marker",
        "unsafe-patch",
        "symlink",
        "executable",
        "large-file",
        "hidden",
        "truncated",
        "unprotected",
        "behind",
        "parent",
        "wrong-blob",
        "new-event",
    ] {
        let (view, writes) = exercise(mode).await;
        assert!(writes.is_empty(), "{mode}");
        assert_eq!(
            view["state"],
            if mode == "new-event" {
                "closed"
            } else {
                "manual"
            },
            "{mode}"
        );
    }
}

#[tokio::test]
async fn remote_failure_and_unknown_response_are_not_retried() {
    for (mode, expected) in [
        ("uncertain", "uncertain"),
        ("no-confirmation", "uncertain"),
        ("denied", "manual"),
    ] {
        let (state, writes) = exercise(mode).await;
        assert_eq!(state["state"], expected);
        assert_eq!(writes.len(), 1);
    }
}
