use super::*;

/// The most tokens of a request after another one for which the provider counted ten.
fn after(wire: Wire, first: &Value, second: &Value) -> u64 {
    let mut history = History::default();
    let read = |history: &History, body: &Value| history.read(wire, "m", body.as_object().unwrap());
    let request = read(&history, first);
    history.learn(request, 10);
    history.most(&read(&history, second)) - OVERHEAD
}

fn long() -> String {
    "x".repeat(5000)
}

#[test]
fn a_request_that_goes_on_costs_what_the_last_one_did_and_what_is_new() {
    let (text, mark) = (long(), json!({"type": "ephemeral", "ttl": "1h"}));
    let tools = json!([{"name": "Bash", "description": text}]);
    let edits = json!({"edits": [{"type": "clear_thinking_20251015", "keep": "all"}]});
    let line = |hash: &str| json!({"type": "text", "text": format!("version=2; hash={hash};")});
    let system = json!({"type": "text", "text": text, "cache_control": mark});
    let gemini = json!({"role": "user", "parts": [{"text": text}]});
    let responses = json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": text}]});
    let deferred = json!([{"type": "function", "name": "wait", "defer_loading": true}]);
    for (wire, first, second) in [
        (
            Wire::Messages,
            json!({
                "system": [line("1"), system], "tools": tools, "context_management": edits,
                "messages": [
                    {"role": "user", "content": text},
                    {"role": "user", "content": [{"type": "text", "text": text}, {"type": "text", "text": text, "cache_control": mark}]},
                ],
            }),
            json!({
                "system": [line("2"), system], "tools": tools, "context_management": edits,
                "messages": [
                    {"role": "user", "content": [{"type": "text", "text": text, "cache_control": mark}]},
                    {"role": "user", "content": [{"type": "text", "text": text}, {"type": "text", "text": text}]},
                    {"role": "assistant", "content": [{"type": "thinking", "thinking": "", "signature": "x"}, {"type": "tool_use", "id": "1", "name": "Bash", "input": {}}]},
                    {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "1", "content": "ok", "cache_control": mark}]},
                    {"role": "system", "content": "Tell the user what you do."},
                ],
            }),
        ),
        (
            Wire::Responses,
            json!({"client_metadata": {"a": 1, "b": 2}, "instructions": text, "tools": deferred, "input": [responses]}),
            json!({
                "client_metadata": {"b": 2, "a": 1}, "instructions": text, "tools": deferred,
                "input": [
                    responses,
                    {"type": "reasoning", "summary": [], "encrypted_content": "x"},
                    {"type": "function_call", "call_id": "1", "name": "wait", "arguments": "{}"},
                    {"type": "function_call_output", "call_id": "1", "output": "ok"},
                ],
            }),
        ),
        (
            Wire::Gemini,
            json!({"systemInstruction": {"parts": [{"text": text}]}, "contents": [gemini]}),
            json!({
                "systemInstruction": {"parts": [{"text": text}]},
                "contents": [
                    gemini,
                    {"role": "model", "parts": [{"functionCall": {"name": "wait"}, "thoughtSignature": "x"}]},
                    {"role": "model", "parts": [{"functionResponse": {"name": "wait", "response": {}}}]},
                ],
            }),
        ),
    ] {
        assert_eq!(after(wire, &first, &first), 10);
        let most = after(wire, &first, &second);
        assert!((100..900).contains(&most), "{wire:?} {most}");
        let last = after(wire, &second, &second);
        assert_eq!(last, 10, "{wire:?}");
        // The other way around, only the size is sure.
        assert!(after(wire, &second, &first) > 10_000, "{wire:?}");
    }
}

#[test]
fn what_a_provider_may_have_left_out_counts_with_its_size() {
    let text = long();
    let ask = json!({"role": "user", "content": "x"});
    let block =
        |role: &str, kind: &str| json!({"role": role, "content": [{"type": kind, "text": text}]});
    let thought = block("assistant", "thinking");
    let turn = json!({"role": "user", "parts": [{"text": "x"}]});
    let call = |mode: &str| json!({"functionCallingConfig": {"mode": mode}});
    let functions = json!([{"functionDeclarations": [{"name": "f", "description": text}]}]);
    let bash = json!([{"name": "Bash", "description": text}]);
    let reasoning = json!({"type": "reasoning", "encrypted_content": text});
    let idea = json!({"text": text, "thought": true});
    let result = json!({"functionResponse": {"name": "f"}});
    let said = json!({"type": "message", "role": "user", "content": "x"});
    for (what, wire, first, second) in [
        (
            "tools that no model could call",
            Wire::Gemini,
            json!({"contents": [turn], "tools": functions, "toolConfig": call("NONE")}),
            json!({"contents": [turn], "tools": functions, "toolConfig": call("AUTO")}),
        ),
        (
            "tools that the model may not choose",
            Wire::Messages,
            json!({"messages": [ask], "tools": bash, "tool_choice": {"type": "none"}}),
            json!({"messages": [ask], "tools": bash}),
        ),
        (
            "thoughts without thinking",
            Wire::Messages,
            json!({"messages": [thought, ask], "thinking": {"type": "disabled"}}),
            json!({"messages": [thought, ask], "thinking": {"type": "adaptive"}}),
        ),
        (
            "thoughts about an earlier question",
            Wire::Messages,
            json!({"messages": [ask, thought, ask, ask]}),
            json!({"messages": [ask, thought, ask]}),
        ),
        (
            "a thought at the end",
            Wire::Messages,
            json!({"messages": [ask, thought]}),
            json!({"messages": [ask, thought, ask]}),
        ),
        (
            "reasoning at the end",
            Wire::Responses,
            json!({"input": [said, reasoning]}),
            json!({"input": [said, reasoning, said]}),
        ),
        (
            "a turn of the model at the end",
            Wire::Gemini,
            json!({"contents": [turn, {"role": "model", "parts": [idea]}]}),
            json!({"contents": [turn, {"role": "model", "parts": [idea]}, turn]}),
        ),
        (
            "a thought next to a result at the end",
            Wire::Gemini,
            json!({"contents": [turn, {"role": "model", "parts": [result, idea]}]}),
            json!({"contents": [turn, {"role": "model", "parts": [result, idea]}, turn]}),
        ),
        (
            "another role",
            Wire::Messages,
            json!({"messages": [block("user", "text")]}),
            json!({"messages": [block("assistant", "text")]}),
        ),
        (
            "another type",
            Wire::Messages,
            json!({"messages": [block("user", "text")]}),
            json!({"messages": [block("user", "thinking")]}),
        ),
        (
            "another order",
            Wire::Messages,
            json!({"messages": [ask, block("user", "text")]}),
            json!({"messages": [block("user", "text"), ask]}),
        ),
        (
            "another place in the system prompt",
            Wire::Messages,
            json!({"messages": [ask], "system": [{"type": "text", "text": text}]}),
            json!({"messages": [ask], "system": [{"type": "text", "text": ""}, {"type": "text", "text": text}]}),
        ),
        (
            "a mark that is none",
            Wire::Messages,
            json!({"messages": [{"role": "user", "content": [{"type": "text", "text": "x"}]}]}),
            json!({"messages": [{"role": "user", "content": [{"type": "text", "text": "x", "cache_control": text}]}]}),
        ),
    ] {
        assert!(after(wire, &first, &second) > 5000, "{what}");
    }
    // The same request again could show here what Anthropic left out the first time.
    for field in [
        json!({"context_management": {"edits": [{"type": "clear_tool_uses_20250919"}]}}),
        json!({"tools": [{"name": "Bash"}, {"name": "Read", "defer_loading": true}]}),
    ] {
        let mut body = json!({"messages": [block("user", "text")]});
        let fields = field.as_object().unwrap().clone();
        body.as_object_mut().unwrap().extend(fields);
        assert!(after(Wire::Messages, &body, &body) > 5000, "{field}");
    }
}

#[test]
fn only_the_last_requests_on_the_same_route_count() {
    let mut history = History::default();
    let read = |history: &History, route: &str, body: &Value| {
        history.read(Wire::Responses, route, body.as_object().unwrap())
    };
    let most =
        |history: &History, route: &str, body: &Value| history.most(&read(history, route, body));
    let texts = ["a", "b", "c", "d", "e"].map(
        |text| json!({"input": [{"type": "message", "role": "user", "content": text.repeat(5000)}]}),
    );
    for (text, tokens) in texts.iter().zip([1000, 0, 30, 40, 50]) {
        let request = read(&history, "m", text);
        history.learn(request, tokens);
    }
    let [a, b, c, _, e] = &texts;
    assert_eq!(most(&history, "m", a), 1000 + OVERHEAD);
    // A provider that counts nothing does not make a request free.
    assert!(most(&history, "m", b) > 5000 && most(&history, "other", c) > 5000);
    assert_eq!(most(&history, "m", c), 30 + OVERHEAD);
    assert_eq!(most(&history, "m", e), 50 + OVERHEAD);
    let request = read(&history, "m", b);
    history.learn(request, 20);
    assert!(most(&history, "m", a) > 5000);

    // A short request after a long one costs no more than its size.
    let short = most(&history, "m", &json!({"input": "hello"}));
    assert!(short < 60 + OVERHEAD, "{short}");
}
