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
