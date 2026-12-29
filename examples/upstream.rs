//! A stand-in for the providers, which rehearsals and tests use instead of a paid key. It asks the agent to run one command with its own shell tool, then says that the work is finished.
//!
//! usage: upstream PORT KEY COMMAND
use std::{env, error::Error, sync::Arc};

use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, HeaderValue, StatusCode, Uri, header},
    response::{IntoResponse, Response},
    routing::post,
};
use serde_json::{Value, json};
use tokio::net::TcpListener;

/// The last words of the agent, in the form that the prompt asks for.
const LAST: &str = "Title: Do what the rehearsal asks\n\nFinished.";

struct Script {
    key: String,
    command: String,
}

/// Lists events in the format that `alt=sse` and `stream` ask for.
fn events(events: &[Value]) -> Response {
    let text: String = events
        .iter()
        .map(|event| {
            let name = event.get("type").and_then(Value::as_str);
            let name = name.map_or(String::new(), |name| format!("event: {name}\n"));
            format!("{name}data: {event}\n\n")
        })
        .collect();
    ([(header::CONTENT_TYPE, "text/event-stream")], text).into_response()
}

/// Whether the agent already sent the result of the command.
fn ran(body: &Value) -> bool {
    let text = body.to_string();
    [
        "\"functionResponse\"",
        "\"tool_result\"",
        "\"function_call_output\"",
        "\"custom_tool_call_output\"",
    ]
    .iter()
    .any(|kind| text.contains(kind))
}

fn gemini(command: &str, body: &Value, model: &str) -> Response {
    let part = if ran(body) {
        json!({"text": LAST})
    } else {
        json!({"functionCall": {"name": "run_command", "args": {"CommandLine": command, "WaitMsBeforeAsync": 10000, "toolSummary": "Rehearsal"}}})
    };
    events(&[json!({
        "candidates": [{"content": {"role": "model", "parts": [part]}, "finishReason": "STOP", "index": 0}],
        "usageMetadata": {"promptTokenCount": 900, "cachedContentTokenCount": 100, "candidatesTokenCount": 40, "thoughtsTokenCount": 60},
        "modelVersion": model,
    })])
}

fn messages(command: &str, body: &Value, model: &str) -> Response {
    let (block, delta, reason) = if ran(body) {
        (
            json!({"type": "text", "text": ""}),
            json!({"type": "text_delta", "text": LAST}),
            "end_turn",
        )
    } else {
        let input = json!({"command": command, "description": "Rehearsal"}).to_string();
        (
            json!({"type": "tool_use", "id": "toolu_1", "name": "Bash", "input": {}}),
            json!({"type": "input_json_delta", "partial_json": input}),
            "tool_use",
        )
    };
    let usage = json!({"input_tokens": 100, "cache_creation_input_tokens": 700, "cache_read_input_tokens": 100, "output_tokens": 1});
    let message = json!({"id": "msg_1", "type": "message", "role": "assistant", "model": model, "content": [], "stop_reason": null, "stop_sequence": null, "usage": usage});
    events(&[
        json!({"type": "message_start", "message": message}),
        json!({"type": "content_block_start", "index": 0, "content_block": block}),
        json!({"type": "content_block_delta", "index": 0, "delta": delta}),
        json!({"type": "content_block_stop", "index": 0}),
        json!({"type": "message_delta", "delta": {"stop_reason": reason, "stop_sequence": null}, "usage": {"output_tokens": 100}}),
        json!({"type": "message_stop"}),
    ])
}

fn responses(command: &str, body: &Value, model: &str) -> Response {
    let item = if ran(body) {
        json!({"type": "message", "id": "msg_1", "role": "assistant", "status": "completed", "content": [{"type": "output_text", "text": LAST, "annotations": []}]})
    } else if body.to_string().contains("\"additional_tools\"") {
        // GPT-6 calls the shell from a line of JavaScript.
        let input = format!(
            "text(await tools.exec_command({}))",
            json!({"cmd": command})
        );
        json!({"type": "custom_tool_call", "id": "ctc_1", "call_id": "call_1", "namespace": "functions", "name": "exec", "input": input, "status": "completed"})
    } else {
        let arguments = json!({"cmd": command}).to_string();
        json!({"type": "function_call", "id": "fc_1", "call_id": "call_1", "name": "exec_command", "arguments": arguments, "status": "completed"})
    };
    let usage = json!({"input_tokens": 900, "input_tokens_details": {"cached_tokens": 100}, "output_tokens": 100, "output_tokens_details": {"reasoning_tokens": 60}, "total_tokens": 1000});
    let reply = |status: &str, output: Value, usage: Value| json!({"id": "resp_1", "object": "response", "model": model, "status": status, "output": output, "usage": usage});
    events(&[
        json!({"type": "response.created", "response": reply("in_progress", json!([]), Value::Null)}),
        json!({"type": "response.output_item.done", "output_index": 0, "item": item}),
        json!({"type": "response.completed", "response": reply("completed", json!([item]), usage)}),
    ])
}

async fn answer(
    State(script): State<Arc<Script>>,
    uri: Uri,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let sent = ["x-goog-api-key", "x-api-key", "authorization"]
        .iter()
        .find_map(|name| headers.get(*name)?.to_str().ok())
        .unwrap_or_default();
    if sent.trim_start_matches("Bearer ") != script.key {
        // Like a real provider, it may repeat what it was sent.
        let message = json!({"error": {"message": format!("wrong key {sent}")}});
        return (StatusCode::UNAUTHORIZED, Json(message)).into_response();
    }
    let named = body.get("model").and_then(Value::as_str);
    match uri.path() {
        "/v1/messages" => {
            let mut reply = messages(&script.command, &body, named.unwrap_or_default());
            if headers.contains_key(header::AUTHORIZATION) {
                // The plan of a person pays, so each reply says how much of its limits is used.
                for limit in ["5h", "7d"] {
                    let name = format!("anthropic-ratelimit-unified-{limit}-utilization");
                    if let Ok(name) = name.parse::<header::HeaderName>() {
                        reply
                            .headers_mut()
                            .insert(name, HeaderValue::from_static("0.79"));
                    }
                }
            }
            reply
        }
        "/v1/responses" => responses(&script.command, &body, named.unwrap_or_default()),
        path => {
            let model = path
                .rsplit('/')
                .next()
                .and_then(|name| name.split(':').next());
            gemini(&script.command, &body, model.unwrap_or_default())
        }
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let mut arguments = env::args().skip(1);
    let (Some(port), Some(key), Some(command)) =
        (arguments.next(), arguments.next(), arguments.next())
    else {
        return Err("usage: upstream PORT KEY COMMAND".into());
    };
    let app = Router::new()
        .fallback(post(answer))
        .with_state(Arc::new(Script { key, command }));
    let listener = TcpListener::bind(("127.0.0.1", port.parse()?)).await?;
    axum::serve(listener, app).await?;
    Ok(())
}
