//! The providers that a key may be sent to, and the requests that it may pay for.
use axum::http::{Method, StatusCode, Uri};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::content;

mod effort;
pub use effort::apply as apply_effort;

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
    /// The name in the policy and in the form.
    pub fn name(self) -> &'static str {
        match self {
            Self::Gemini => "gemini",
            Self::Anthropic => "anthropic",
            Self::Subscription => "claude-subscription",
            Self::OpenAi => "openai",
            Self::OpenRouter => "openrouter",
        }
    }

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
mod tests;
