//! Explanations of small traces, written by hand, in which every number can be checked.

use ai_harness::explain::{Cause, Explained, Finding, Times};
use serde_json::{Value, json};

/// Adds the fields that every line has.
fn trace(events: &[(u64, Value)]) -> String {
    let line = |(ts, event): &(u64, Value)| {
        let mut line = event.clone();
        line["ts_ms"] = (*ts).into();
        line["prev"] = "0".into();
        line.to_string() + "\n"
    };
    events.iter().map(line).collect()
}

fn start(ts: u64) -> (u64, Value) {
    (
        ts,
        json!({"event": "run_started", "version": 1, "model": "claude-opus-5-6", "task": "secret task", "tools": []}),
    )
}

/// `usage`: input, cache write, cache read, output.
fn reply(ts: u64, turn: u32, usage: [u64; 4], calls: &[(&str, Value)]) -> (u64, Value) {
    let [input, write, read, output] = usage;
    let calls: Vec<_> = calls
        .iter()
        .map(|(id, input)| json!({"type": "tool_use", "id": id, "input": input}))
        .collect();
    (
        ts,
        json!({"event": "model_reply", "turn": turn, "message": {"content": calls, "usage": {
        "input_tokens": input, "cache_creation_input_tokens": write, "cache_read_input_tokens": read,
        "output_tokens": output}}}),
    )
}

fn started(ts: u64, id: &str, name: &str, effect: &str) -> (u64, Value) {
    (
        ts,
        json!({"event": "tool_started", "id": id, "name": name, "effect": effect, "input": {}}),
    )
}

fn finished(ts: u64, id: &str, name: &str, elapsed_ms: u64, output: &str) -> (u64, Value) {
    let is_error = output.starts_with("Error");
    (
        ts,
        json!({"event": "tool_finished", "id": id, "name": name, "is_error": is_error, "output": output,
        "attempts": 1, "elapsed_ms": elapsed_ms}),
    )
}

fn end(ts: u64, stop: &str) -> (u64, Value) {
    (
        ts,
        json!({"event": "run_finished", "stop": {"kind": stop}, "turns": 1, "usage": {}}),
    )
}

fn causes(run: &Explained) -> Vec<Cause> {
    run.findings()
        .into_iter()
        .map(|finding| finding.cause)
        .collect()
}

fn sample() -> Explained {
    let approved = json!({"event": "approval_decided", "id": "c", "name": "write", "input": {}, "approver": "Ana",
        "allowed": true, "reason": null});
    let broken =
        json!({"event": "request_failed", "turn": 2, "error": "reset", "will_retry": true});
    Explained::read(&trace(&[
        start(1_000),
        reply(
            3_000,
            1,
            [100, 0, 0, 50],
            &[("a", json!({})), ("b", json!({})), ("c", json!({}))],
        ),
        // Two reads at the same time, then a write that waits four seconds for a person.
        started(3_000, "a", "read", "read_only"),
        started(3_000, "b", "read", "read_only"),
        finished(4_000, "b", "read", 1_000, "B"),
        finished(5_000, "a", "read", 2_000, "A"),
        (9_000, approved),
        started(9_000, "c", "write", "idempotent"),
        finished(9_500, "c", "write", 4_500, "C"),
        (10_000, broken),
        reply(12_000, 2, [0, 1_000, 2_000, 10], &[]),
        end(12_100, "completed"),
    ]))
    .unwrap()
}

#[test]
fn time_is_counted_once() {
    let run = sample();
    let expected = Times {
        model_ms: 4_000,
        tools_ms: 2_500,
        approval_ms: 4_000,
        failed_requests_ms: 500,
        other_ms: 100,
    };
    assert_eq!(run.times(), expected);
    assert_eq!(run.findings(), []);
}

#[test]
fn cost_follows_the_price_list() {
    let run = sample();
    // 100 × $4 + 50 × $20, then 1,000 written × $5 + 2,000 read × $0.20 + 10 × $20, each per million.
    assert_eq!(run.turns[0].cost, Some(1_400_000));
    assert_eq!(run.turns[1].cost, Some(5_600_000));
    assert_eq!(run.cost(), Some(7_000_000));
}

#[test]
fn an_api_failure_is_not_taken_for_a_crash() {
    let mut events = vec![start(0), reply(10, 1, [1; 4], &[])];
    assert_eq!(
        causes(&Explained::read(&trace(&events)).unwrap()),
        [Cause::Died]
    );
    events.push((
        20,
        json!({"event": "request_failed", "turn": 2, "error": "no credit", "will_retry": false}),
    ));
    let findings = Explained::read(&trace(&events)).unwrap().findings();
    let detail = "A request failed for good: no credit".into();
    assert_eq!(
        findings,
        [Finding {
            cause: Cause::ApiFailed,
            turn: 2,
            tool: None,
            detail
        }]
    );
}

#[test]
fn a_repeated_call_is_a_loop_only_if_nothing_changed() {
    let run = |between: &str| {
        let mut events = vec![start(0)];
        for i in 0..4 {
            let (test, other) = (format!("t{i}"), format!("o{i}"));
            events.push(reply(
                i,
                i as u32 + 1,
                [1; 4],
                &[(&test, json!({"all": true})), (&other, json!({"n": i}))],
            ));
            events.push(started(i, &other, "other", between));
            events.push(finished(i, &other, "other", 0, "ok"));
            events.push(started(i, &test, "test", "read_only"));
            events.push(finished(i, &test, "test", 0, "2 failed"));
        }
        events.push(end(9, "turn_limit"));
        causes(&Explained::read(&trace(&events)).unwrap())
    };
    assert_eq!(run("read_only"), [Cause::Loop]);
    assert_eq!(run("idempotent"), [Cause::TooMuchWork]);
}

#[test]
fn the_export_has_every_step_and_no_content() {
    let run = sample();
    let export = run.otlp();
    let spans = export["resourceSpans"][0]["scopeSpans"][0]["spans"]
        .as_array()
        .unwrap();
    let names: Vec<_> = spans
        .iter()
        .map(|span| span["name"].as_str().unwrap())
        .collect();
    let chat = "chat claude-opus-5-6";
    assert_eq!(
        names,
        [
            "invoke_agent",
            chat,
            chat,
            chat,
            "execute_tool read",
            "execute_tool read",
            "wait for approval",
            "execute_tool write"
        ]
    );
    assert_eq!(spans[0]["startTimeUnixNano"], "1000000000");
    assert_eq!(spans[6]["parentSpanId"], spans[7]["spanId"]);
    assert!(
        spans
            .iter()
            .skip(1)
            .all(|span| span["traceId"] == spans[0]["traceId"])
    );
    let ids: std::collections::BTreeSet<_> = spans
        .iter()
        .map(|span| span["spanId"].as_str().unwrap())
        .collect();
    assert_eq!(ids.len(), spans.len());
    let text = export.to_string();
    assert!(!text.contains("secret task") && !text.contains("Ana") && !text.contains("reset"));
}

#[test]
fn what_is_not_a_trace_is_refused() {
    for text in [
        "",
        "{}",
        "{\"ts_ms\": 1, \"event\": \"run_finished\", \"stop\": {\"kind\": \"completed\"}}",
    ] {
        assert!(Explained::read(text).is_err(), "{text}");
    }
}
