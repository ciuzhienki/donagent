//! What a request may show to a model: text, the calls and the results of tools, and images inside the request. The provider would fetch links and stored files, which leaves the sandbox. Documents and recordings can count for many more tokens than they have bytes.
use serde_json::{Map, Value};

use crate::provider::{self, Wire};

/// More tokens than any provider counts for one image, since they all scale large images down.
const IMAGE: u64 = 16_384;

/// Checks the content of a request, and returns the tokens that its images may count for.
pub fn images(wire: Wire, body: &Map<String, Value>) -> Result<u64, String> {
    let places = match wire {
        Wire::Gemini => ["systemInstruction", "contents"],
        Wire::Messages => ["system", "messages"],
        Wire::Responses => ["instructions", "input"],
    };
    let mut tokens = 0;
    for value in places.iter().filter_map(|place| body.get(*place)) {
        tokens += walk(wire, Some(value))?;
    }
    Ok(tokens)
}

/// Reads a turn, an item, or a part of one. A provider can go by the role or by the type, so the content counts whatever the type says, and the type whether there is a role or not. Without either, the provider could take it for the name of a stored item.
fn part(wire: Wire, object: &Map<String, Value>) -> Result<u64, String> {
    let kind = object.get("type");
    if kind.is_none() && !object.contains_key("role") {
        return Err(unknown("a part without a type"));
    }
    let content = walk(wire, object.get("content"))?;
    let more = kind.map_or(Ok(0), |kind| {
        let kind = kind.as_str().unwrap_or_default();
        match wire {
            Wire::Messages => block(kind, object),
            _ => item(kind, object),
        }
    });
    Ok(content + more?)
}

fn walk(wire: Wire, value: Option<&Value>) -> Result<u64, String> {
    match value {
        Some(Value::Array(items)) => items.iter().map(|item| walk(wire, Some(item))).sum(),
        Some(Value::Object(object)) => match wire {
            Wire::Gemini => gemini(object),
            Wire::Messages | Wire::Responses => part(wire, object),
        },
        _ => Ok(0),
    }
}

/// Reads a turn, or a part of one, whose keys tell what it holds.
fn gemini(object: &Map<String, Value>) -> Result<u64, String> {
    let mut tokens = 0;
    for (key, value) in object {
        tokens += match key.as_str() {
            "role" | "text" | "thought" | "thoughtSignature" | "functionCall" => 0,
            "parts" => walk(Wire::Gemini, Some(value))?,
            "functionResponse" => walk(Wire::Gemini, value.get("parts"))?,
            "inlineData" => image(text(value, "mimeType"))?,
            _ => return Err(unknown(key)),
        };
    }
    Ok(tokens)
}

/// Reads a block of a turn, apart from its content.
fn block(kind: &str, object: &Map<String, Value>) -> Result<u64, String> {
    match kind {
        "text" | "thinking" | "redacted_thinking" => Ok(0),
        "tool_use" | "tool_result" | "tool_reference" => Ok(0),
        "image" => {
            let source = object.get("source").unwrap_or(&Value::Null);
            match text(source, "type") {
                "base64" => image(text(source, "media_type")),
                kind => Err(unknown(kind)),
            }
        }
        kind => Err(unknown(kind)),
    }
}

/// Reads an item, or a part of one, apart from its content.
fn item(kind: &str, object: &Map<String, Value>) -> Result<u64, String> {
    match kind {
        "message" | "agent_message" | "reasoning" => Ok(0),
        "input_text" | "output_text" | "reasoning_text" | "refusal" => Ok(0),
        "function_call" | "custom_tool_call" | "local_shell_call" | "tool_search_call" => Ok(0),
        // The model can call what a search found, so the same rules hold as for a field of the request.
        "tool_search_output" => provider::tools(Wire::Responses, object.get("tools")).map(|()| 0),
        // GPT-6 gets its tools here rather than in a field of the request, and the same rules hold for them.
        "additional_tools" => {
            let known = ["id", "role", "tools", "type"];
            if let Some(key) = object.keys().find(|key| !known.contains(&key.as_str())) {
                return Err(unknown(key));
            }
            provider::tools(Wire::Responses, object.get("tools")).map(|()| 0)
        }
        "function_call_output" | "custom_tool_call_output" | "local_shell_call_output" => {
            walk(Wire::Responses, object.get("output"))
        }
        "input_image" => {
            let link = object.get("image_url").and_then(Value::as_str);
            let stored = object.get("file_id").is_some_and(|id| !id.is_null());
            match link.and_then(|link| link.strip_prefix("data:")) {
                Some(kind) if !stored => image(kind),
                _ => Err(unknown("a link or a stored file")),
            }
        }
        kind => Err(unknown(kind)),
    }
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn image(kind: &str) -> Result<u64, String> {
    if kind.starts_with("image/") {
        Ok(IMAGE)
    } else {
        Err(unknown(kind.split(';').next().unwrap_or(kind)))
    }
}

fn unknown(kind: &str) -> String {
    let kind: String = kind.chars().take(60).collect();
    format!("only text, tools, and images in the request are allowed as content, not `{kind}`")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn content_of_the_agents_is_known() {
        for (wire, body, count) in [
            (
                Wire::Gemini,
                json!({
                    "systemInstruction": {"role": "user", "parts": [{"text": "See https://example.org"}]},
                    "contents": [
                        {"role": "model", "parts": [
                            {"text": "a", "thought": true, "thoughtSignature": "x"},
                            {"functionCall": {"name": "f", "args": {"fileData": {"fileUri": "https://example.org"}}}},
                        ]},
                        {"role": "user", "parts": [{"functionResponse": {
                            "name": "f", "response": {"file_url": "https://example.org"}, "parts": [{"inlineData": {"mimeType": "image/png", "data": ""}}],
                        }}]},
                    ],
                }),
                1,
            ),
            (
                Wire::Messages,
                json!({
                    "system": [{"type": "text", "text": "x", "cache_control": {"type": "ephemeral"}}],
                    "messages": [
                        {"role": "user", "content": "x"},
                        {"role": "assistant", "content": [
                            {"type": "thinking", "thinking": "", "signature": "x"},
                            {"type": "tool_use", "input": {"type": "document", "source": {"type": "url"}}},
                        ]},
                        {"role": "user", "content": [
                            {"type": "tool_result", "content": [{"type": "text", "text": "x"}, {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": ""}}]},
                            {"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": ""}},
                        ]},
                    ],
                }),
                2,
            ),
            (
                Wire::Responses,
                json!({
                    "instructions": "x",
                    "input": [
                        {"type": "additional_tools", "id": "x", "role": "developer", "tools": [
                            {"type": "namespace", "name": "functions", "description": "x", "tools": [{"type": "custom", "name": "exec"}, {"type": "function", "name": "wait"}]},
                        ]},
                        {"role": "user", "content": "x"},
                        {"type": "message", "content": [{"type": "input_text", "text": "x"}, {"type": "input_image", "image_url": "data:image/png;base64,"}]},
                        {"type": "reasoning", "summary": [{"type": "summary_text", "text": "x"}], "content": null, "encrypted_content": "x"},
                        {"type": "reasoning", "content": [{"type": "reasoning_text", "text": "x"}]},
                        {"type": "custom_tool_call", "input": "https://example.org"},
                        {"type": "function_call", "arguments": "{\"file_id\":1}"},
                        {"type": "tool_search_output", "execution": "client", "status": "completed", "tools": [{"type": "function", "name": "wait", "defer_loading": true}]},
                        {"type": "local_shell_call_output", "output": "x"},
                        {"type": "function_call_output", "output": "x"},
                        {"type": "custom_tool_call_output", "output": [{"type": "input_text", "text": "x"}]},
                    ],
                }),
                1,
            ),
            (Wire::Responses, json!({"input": "x"}), 0),
        ] {
            let body = body.as_object().unwrap();
            assert_eq!(images(wire, body), Ok(count * IMAGE), "{wire:?}");
        }
    }

    #[test]
    fn links_files_and_recordings_are_refused() {
        let part = |part: Value| json!({"contents": [{"parts": [part]}]});
        let block = |block: Value| json!({"messages": [{"role": "user", "content": [block]}]});
        let item = |item: Value| json!({"input": [item]});
        let said = |part: Value| item(json!({"role": "user", "content": [part]}));
        let link = "https://example.org";
        for (wire, body, reason) in [
            (
                Wire::Gemini,
                part(json!({"fileData": {"fileUri": link}})),
                "fileData",
            ),
            (
                Wire::Gemini,
                part(json!({"file_data": {"file_uri": link}})),
                "file_data",
            ),
            (
                Wire::Gemini,
                json!({"systemInstruction": {"parts": {"fileData": {}}}}),
                "fileData",
            ),
            (
                Wire::Gemini,
                part(json!({"functionResponse": {"parts": [{"fileData": {}}]}})),
                "fileData",
            ),
            (
                Wire::Gemini,
                part(json!({"inlineData": {"mimeType": "application/pdf"}})),
                "application/pdf",
            ),
            (
                Wire::Messages,
                block(json!({"type": "image", "source": {"type": "url", "url": link}})),
                "url",
            ),
            (
                Wire::Messages,
                block(json!({"type": "document", "source": {"type": "base64"}})),
                "document",
            ),
            (
                Wire::Messages,
                block(
                    json!({"type": "tool_result", "content": [{"type": "image", "source": {"type": "file"}}]}),
                ),
                "file",
            ),
            (
                Wire::Messages,
                json!({"system": [{"type": "container_upload"}]}),
                "container_upload",
            ),
            (
                Wire::Responses,
                item(json!({"type": "item_reference", "id": "x"})),
                "item_reference",
            ),
            (Wire::Responses, item(json!({"id": "x"})), "without a type"),
            (
                Wire::Responses,
                item(json!({"type": "additional_tools", "tools": [{"type": "web_search"}]})),
                "only tools that the agent runs itself",
            ),
            (
                Wire::Responses,
                item(
                    json!({"type": "additional_tools", "tools": [{"type": "namespace", "tools": [{"type": "mcp", "server_url": link}]}]}),
                ),
                "only tools that the agent runs itself",
            ),
            (
                Wire::Responses,
                item(json!({"type": "additional_tools", "tools": [], "server_url": link})),
                "server_url",
            ),
            (
                Wire::Responses,
                item(json!({"type": "additional_tools"})),
                "not a list",
            ),
            (
                Wire::Responses,
                item(
                    json!({"type": "tool_search_output", "tools": [{"type": "mcp", "server_url": link}]}),
                ),
                "only tools that the agent runs itself",
            ),
            (
                Wire::Responses,
                item(
                    json!({"type": "local_shell_call_output", "output": [{"type": "input_file", "file_url": link}]}),
                ),
                "input_file",
            ),
            (
                Wire::Messages,
                json!({"messages": [{"type": "text", "role": "user", "content": [{"type": "document"}]}]}),
                "document",
            ),
            (
                Wire::Messages,
                block(json!({"type": "document", "role": "user", "source": {"type": "url"}})),
                "document",
            ),
            (
                Wire::Responses,
                item(
                    json!({"type": "input_text", "role": "user", "content": [{"type": "input_file"}]}),
                ),
                "input_file",
            ),
            (
                Wire::Responses,
                item(json!({"type": "input_file", "role": "user", "content": []})),
                "input_file",
            ),
            (
                Wire::Messages,
                block(json!({"source": {"type": "url"}})),
                "without a type",
            ),
            (
                Wire::Responses,
                said(json!({"type": "input_file", "file_data": link})),
                "input_file",
            ),
            (
                Wire::Responses,
                said(json!({"type": "input_image", "image_url": link})),
                "a link",
            ),
            (
                Wire::Responses,
                item(
                    json!({"type": "function_call_output", "output": [{"type": "input_image", "file_id": "x", "image_url": "data:image/png;"}]}),
                ),
                "stored",
            ),
            (
                Wire::Responses,
                item(json!({"type": "input_image", "image_url": "data:video/mp4;base64,"})),
                "video/mp4",
            ),
        ] {
            let error = images(wire, body.as_object().unwrap()).unwrap_err();
            assert!(error.contains(reason), "{body}: {error}");
        }
    }
}
