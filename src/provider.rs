//! The providers that a key may be sent to, and the requests that it may pay for.
use axum::http::{Method, StatusCode, Uri};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::content;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
#[value(rename_all = "lower")]
pub enum Provider {
    Gemini,
    Anthropic,
    /// Anthropic too, but the plan of a person pays, with the token that `claude setup-token` prints.
    #[serde(rename = "claude-subscription")]
    #[value(name = "claude-subscription")]
    Subscription,
    OpenAi,
    OpenRouter,
}

/// The format of a request and its reply, which more than one provider may share.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Wire {
    Gemini,
    Messages,
    Responses,
}

#[derive(Debug, Eq, PartialEq)]
pub struct Route {
    pub wire: Wire,
    /// The path and query for the provider, built from known parts.
    pub target: String,
    /// The model, where the path names it.
    pub model: Option<String>,
    /// A request that only counts tokens, which costs nothing.
    pub free: bool,
}

impl Provider {
    pub fn base(self) -> &'static str {
        match self {
            Self::Gemini => "https://generativelanguage.googleapis.com",
            Self::Anthropic | Self::Subscription => "https://api.anthropic.com",
            Self::OpenAi => "https://api.openai.com",
            Self::OpenRouter => "https://openrouter.ai/api",
        }
    }

    /// The header that carries the key, and what precedes the key in it.
    pub fn credential(self) -> (&'static str, &'static str) {
        match self {
            Self::Gemini => ("x-goog-api-key", ""),
            Self::Anthropic => ("x-api-key", ""),
            Self::Subscription | Self::OpenAi | Self::OpenRouter => ("authorization", "Bearer "),
        }
    }

    /// How its keys start, if they all start alike.
    pub fn start(self) -> Option<&'static str> {
        match self {
            Self::Gemini => None,
            Self::Anthropic => Some("sk-ant-api"),
            Self::Subscription => Some("sk-ant-oat"),
            Self::OpenAi => Some("sk-"),
            Self::OpenRouter => Some("sk-or-"),
        }
    }

    pub fn route(self, method: &Method, uri: &Uri) -> Option<Route> {
        if method != Method::POST {
            return None;
        }
        let (path, query) = (uri.path(), uri.query());
        let (wire, model, free) = match (self, path) {
            (Self::Gemini, _) => {
                let (model, action) = path.strip_prefix("/v1beta/models/")?.split_once(':')?;
                let free = match action {
                    "generateContent" | "streamGenerateContent" => false,
                    "countTokens" => true,
                    _ => return None,
                };
                (Wire::Gemini, Some(model.to_owned()), free)
            }
            (Self::Anthropic | Self::Subscription | Self::OpenRouter, "/v1/messages") => {
                (Wire::Messages, None, false)
            }
            (Self::Anthropic | Self::Subscription, "/v1/messages/count_tokens") => {
                (Wire::Messages, None, true)
            }
            (Self::OpenAi | Self::OpenRouter, "/v1/responses") => (Wire::Responses, None, false),
            _ => return None,
        };
        let target = match (wire, query) {
            (_, None) => path.to_owned(),
            (Wire::Gemini, Some("alt=sse")) | (Wire::Messages, Some("beta=true")) => {
                format!("{path}?{}", query?)
            }
            _ => return None,
        };
        Some(Route {
            wire,
            target,
            model,
            free,
        })
    }
}

/// The fields that agents send. Others may raise the price, reach another service, or read stored data, so a new one needs a decision here first.
fn fields(wire: Wire) -> &'static [&'static str] {
    match wire {
        Wire::Gemini => &[
            "contents",
            "generationConfig",
            "safetySettings",
            "systemInstruction",
            "toolConfig",
            "tools",
        ],
        Wire::Messages => &[
            "context_management",
            "max_tokens",
            "messages",
            "metadata",
            "model",
            "output_config",
            "stop_sequences",
            "stream",
            "system",
            "temperature",
            "thinking",
            "tool_choice",
            "tools",
            "top_k",
            "top_p",
        ],
        Wire::Responses => &[
            "client_metadata",
            "include",
            "input",
            "instructions",
            "max_output_tokens",
            "model",
            "parallel_tool_calls",
            "prompt_cache_key",
            "reasoning",
            "store",
            "stream",
            "stream_options",
            "temperature",
            "text",
            "tool_choice",
            "tools",
            "top_p",
        ],
    }
}

const GENERATION: &[&str] = &[
    "maxOutputTokens",
    "mediaResolution",
    "responseJsonSchema",
    "responseMimeType",
    "responseSchema",
    "seed",
    "stopSequences",
    "temperature",
    "thinkingConfig",
    "topK",
    "topP",
];

fn unknown<'a>(object: &'a Map<String, Value>, known: &[&str]) -> Option<&'a str> {
    object
        .keys()
        .map(String::as_str)
        .find(|key| !known.contains(key))
}

/// Whether the agent runs this tool itself. The provider runs the others, such as a web search, which leaves the sandbox.
fn local(wire: Wire, tool: &Value) -> bool {
    let kind = tool.get("type").and_then(Value::as_str);
    match wire {
        Wire::Gemini => tool
            .as_object()
            .is_some_and(|tool| unknown(tool, &["functionDeclarations"]).is_none()),
        Wire::Messages => tool.get("type").is_none() || kind == Some("custom"),
        Wire::Responses => match kind {
            Some("function" | "custom") => true,
            Some("tool_search") => tool.get("execution").and_then(Value::as_str) == Some("client"),
            // A group of tools under one name.
            Some("namespace") => tool.as_object().is_some_and(|group| {
                unknown(group, &["description", "name", "tools", "type"]).is_none()
                    && tools(wire, group.get("tools")).is_ok()
            }),
            _ => false,
        },
    }
}

/// Refuses a list of tools unless the agent runs all of them itself.
pub fn tools(wire: Wire, tools: Option<&Value>) -> Result<(), String> {
    let tools = tools.and_then(Value::as_array);
    if !tools
        .ok_or("`tools` is not a list")?
        .iter()
        .all(|tool| local(wire, tool))
    {
        return Err("only tools that the agent runs itself are allowed".into());
    }
    Ok(())
}

/// Refuses a request that a key should not pay for, and says why. Returns the tokens that images may add to the size of the request.
pub fn admit(wire: Wire, body: &Map<String, Value>) -> Result<u64, String> {
    if let Some(field) = unknown(body, fields(wire)) {
        return Err(format!("the field `{field}` is not allowed"));
    }
    if body.contains_key("tools") {
        tools(wire, body.get("tools"))?;
    }
    if let Some(config) = body.get("generationConfig") {
        let config = config
            .as_object()
            .ok_or("`generationConfig` is not an object")?;
        if let Some(field) = unknown(config, GENERATION) {
            return Err(format!("the field `{field}` is not allowed"));
        }
    }
    // Server-side compaction calls the model again and reports that use apart from the rest.
    if let Some(management) = body.get("context_management") {
        let clears = |edit: &Value| {
            let kind = edit.get("type").and_then(Value::as_str);
            kind.is_some_and(|kind| kind.starts_with("clear_"))
        };
        let known = management.as_object().is_some_and(|management| {
            let edits = management.get("edits").and_then(Value::as_array);
            unknown(management, &["edits"]).is_none()
                && edits.is_some_and(|edits| edits.iter().all(clears))
        });
        if !known {
            return Err("only `clear_` context edits are allowed".into());
        }
    }
    content::images(wire, body)
}

fn output_field(wire: Wire) -> &'static str {
    match wire {
        Wire::Gemini => "maxOutputTokens",
        Wire::Messages => "max_tokens",
        Wire::Responses => "max_output_tokens",
    }
}

/// The most output tokens that the request asks for, if it says. Zero can mean no limit to a provider.
pub fn output(wire: Wire, body: &Map<String, Value>) -> Option<u64> {
    let field = output_field(wire);
    let tokens = match wire {
        Wire::Gemini => body.get("generationConfig")?.get(field)?,
        _ => body.get(field)?,
    };
    tokens.as_u64().filter(|tokens| *tokens > 0)
}

/// Sets the most output tokens, which every provider holds to, reasoning included.
pub fn cap(wire: Wire, body: &mut Map<String, Value>, tokens: u64) {
    let field = output_field(wire).to_owned();
    if wire == Wire::Gemini {
        let config = body.entry("generationConfig").or_insert_with(|| json!({}));
        if let Some(config) = config.as_object_mut() {
            config.insert(field, tokens.into());
        }
    } else {
        body.insert(field, tokens.into());
    }
}

/// A refusal in the format of the provider, with a status after which the agents stop rather than try again.
pub fn refusal(wire: Wire, message: &str) -> (StatusCode, Value) {
    let message = format!("Donagent: {message}");
    match wire {
        Wire::Gemini => (
            StatusCode::FORBIDDEN,
            json!({"error": {"code": 403, "message": message, "status": "PERMISSION_DENIED"}}),
        ),
        Wire::Messages => (
            StatusCode::FORBIDDEN,
            json!({"type": "error", "error": {"type": "permission_error", "message": message}}),
        ),
        Wire::Responses => (
            StatusCode::BAD_REQUEST,
            json!({"error": {"message": message, "type": "invalid_request_error", "code": "donagent_refused"}}),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn route(provider: Provider, uri: &str) -> Option<Route> {
        provider.route(&Method::POST, &uri.parse().unwrap())
    }

    fn admitted(wire: Wire, body: Value) -> Result<u64, String> {
        admit(wire, body.as_object().unwrap())
    }

    #[test]
    fn only_paid_and_counting_routes_are_known() {
        for (provider, uri, wire, free) in [
            (
                Provider::Gemini,
                "/v1beta/models/gemini-4-neon:streamGenerateContent?alt=sse",
                Wire::Gemini,
                false,
            ),
            (
                Provider::Gemini,
                "/v1beta/models/m:countTokens",
                Wire::Gemini,
                true,
            ),
            (
                Provider::Anthropic,
                "/v1/messages?beta=true",
                Wire::Messages,
                false,
            ),
            (
                Provider::Anthropic,
                "/v1/messages/count_tokens",
                Wire::Messages,
                true,
            ),
            (Provider::OpenRouter, "/v1/messages", Wire::Messages, false),
            (
                Provider::Subscription,
                "/v1/messages?beta=true",
                Wire::Messages,
                false,
            ),
            (Provider::OpenAi, "/v1/responses", Wire::Responses, false),
        ] {
            let route = route(provider, uri).unwrap();
            assert_eq!(
                (route.wire, route.free, route.target.as_str()),
                (wire, free, uri)
            );
        }
        for (provider, uri) in [
            (Provider::Gemini, "/v1beta/models/m:predictLongRunning"),
            (Provider::Gemini, "/v1beta/cachedContents"),
            (
                Provider::Gemini,
                "/v1beta/models/m:generateContent?key=other",
            ),
            (Provider::Anthropic, "/v1/files"),
            (Provider::Anthropic, "/v1/messages/batches"),
            (Provider::Anthropic, "/v1/organizations/api_keys"),
            (Provider::Subscription, "/api/oauth/usage"),
            (Provider::OpenAi, "/v1/messages"),
            (Provider::OpenAi, "/v1/responses?beta=true"),
            (Provider::OpenRouter, "/v1/keys"),
            (Provider::OpenRouter, "/v1/credits"),
        ] {
            assert_eq!(route(provider, uri), None, "{uri}");
        }
        let get = Provider::OpenAi.route(&Method::GET, &"/v1/responses".parse().unwrap());
        assert_eq!(get, None);
    }

    #[test]
    fn requests_of_the_agents_are_admitted() {
        for (wire, body) in [
            (
                Wire::Gemini,
                json!({
                    "contents": [], "tools": [{"functionDeclarations": [{"name": "search_web"}]}],
                    "generationConfig": {"maxOutputTokens": 65536, "thinkingConfig": {"thinkingLevel": "HIGH"}},
                }),
            ),
            (
                Wire::Messages,
                json!({
                    "model": "m", "max_tokens": 9, "stream": true, "thinking": {"type": "adaptive"}, "messages": [],
                    "context_management": {"edits": [{"type": "clear_thinking_20251015", "keep": "all"}]},
                    "tools": [{"name": "Bash", "input_schema": {}}, {"name": "x", "type": "custom"}],
                }),
            ),
            (
                Wire::Responses,
                json!({
                    "model": "m", "store": false, "input": [],
                    "tools": [{"type": "function"}, {"type": "custom"}, {"type": "tool_search", "execution": "client"}],
                }),
            ),
        ] {
            assert_eq!(admitted(wire, body), Ok(0), "{wire:?}");
        }
    }

    #[test]
    fn requests_that_leave_the_sandbox_or_cost_more_are_refused() {
        for (wire, body) in [
            (Wire::Gemini, json!({"tools": [{"googleSearch": {}}]})),
            (
                Wire::Gemini,
                json!({"tools": [{"functionDeclarations": [], "urlContext": {}}]}),
            ),
            (Wire::Gemini, json!({"tools": {"codeExecution": {}}})),
            (Wire::Gemini, json!({"cachedContent": "cachedContents/x"})),
            (Wire::Gemini, json!({"serviceTier": "priority"})),
            (
                Wire::Gemini,
                json!({"generation_config": {"max_output_tokens": 9}}),
            ),
            (
                Wire::Gemini,
                json!({"generationConfig": {"max_output_tokens": 9}}),
            ),
            (
                Wire::Gemini,
                json!({"generationConfig": {"candidateCount": 8}}),
            ),
            (Wire::Gemini, json!({"generationConfig": 1})),
            (
                Wire::Gemini,
                json!({"contents": [{"parts": [{"fileData": {"fileUri": "https://example.org"}}]}]}),
            ),
            (
                Wire::Messages,
                json!({"tools": [{"type": "web_fetch_20250910", "name": "web_fetch"}]}),
            ),
            (Wire::Messages, json!({"mcp_servers": []})),
            (Wire::Messages, json!({"speed": "fast"})),
            (Wire::Messages, json!({"service_tier": "auto"})),
            (
                Wire::Messages,
                json!({"context_management": {"edits": [{"type": "compact_20260112"}]}}),
            ),
            (
                Wire::Messages,
                json!({"context_management": {"edits": "all"}}),
            ),
            (Wire::Messages, json!({"context_management": "all"})),
            (
                Wire::Messages,
                json!({"context_management": {"edits": [], "other": 1}}),
            ),
            (Wire::Responses, json!({"background": true})),
            (Wire::Responses, json!({"previous_response_id": "r"})),
            (Wire::Responses, json!({"tools": [{"type": "web_search"}]})),
            (
                Wire::Responses,
                json!({"tools": [{"type": "tool_search", "execution": "server"}]}),
            ),
            (
                Wire::Responses,
                json!({"tools": [{"type": "mcp", "server_url": "https://example.org"}]}),
            ),
            (
                Wire::Responses,
                json!({"tools": [{"type": "namespace", "name": "n", "tools": [{"type": "function"}, {"type": "web_search"}]}]}),
            ),
            (
                Wire::Responses,
                json!({"tools": [{"type": "namespace", "name": "n", "tools": [], "server_url": "https://example.org"}]}),
            ),
            (Wire::Responses, json!({"plugins": [{"id": "web"}]})),
        ] {
            assert!(admitted(wire, body.clone()).is_err(), "{body}");
        }
    }

    #[test]
    fn output_caps_are_read_and_set() {
        for (wire, body, asked) in [
            (
                Wire::Gemini,
                json!({"generationConfig": {"maxOutputTokens": 7, "topP": 1}}),
                Some(7),
            ),
            (Wire::Gemini, json!({}), None),
            (Wire::Messages, json!({"max_tokens": 7}), Some(7)),
            (Wire::Messages, json!({"max_tokens": 0}), None),
            (Wire::Responses, json!({"input": []}), None),
        ] {
            let mut body = body.as_object().unwrap().clone();
            assert_eq!(output(wire, &body), asked);
            cap(wire, &mut body, 5);
            assert_eq!(output(wire, &body), Some(5));
        }
    }
}
