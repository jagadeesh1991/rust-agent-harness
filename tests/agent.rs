use std::{
    io::{self, Write},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering::SeqCst},
    },
    time::Duration,
};

use ai_harness::{
    Agent, Approver, Config, Decision, Effect, HarnessError, Limits, Registry, Stop, Tool,
    ToolError, Trace,
    tools::{ListDir, ReadFile, Root, WriteFile},
};
use anthropic::{
    transport::{TransportError, mock::MockHttpClient},
    types::messages::{Message, StopReason, ToolUseBlockParam},
};
use async_trait::async_trait;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::Barrier;

// ---- Helpers ----

struct AllowAll;

#[async_trait]
impl Approver for AllowAll {
    fn name(&self) -> String {
        "allow-all".into()
    }

    async fn decide(&self, _: &str, _: Effect, _: &Value) -> Decision {
        Decision::Allow
    }
}

#[derive(Clone, Default)]
struct Buffer(Arc<Mutex<Vec<u8>>>);

impl Write for Buffer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Buffer {
    fn events(&self) -> Vec<Value> {
        let bytes = self.0.lock().unwrap();
        let lines = std::str::from_utf8(&bytes).unwrap().lines();
        lines.map(|l| serde_json::from_str(l).unwrap()).collect()
    }
}

fn calls(calls: &[(&str, &str, Value)]) -> Message {
    let blocks: Vec<_> = calls
        .iter()
        .map(|(id, name, input)| {
            ToolUseBlockParam::builder()
                .id(*id)
                .name(*name)
                .input(input.clone())
                .build()
        })
        .collect();
    Message::mock(blocks)
}

fn api(replies: impl IntoIterator<Item = Message>) -> MockHttpClient {
    let api = MockHttpClient::new();
    for reply in replies {
        api.push_message_stream(reply);
    }
    api
}

fn with_limits(limits: Limits) -> Config {
    Config {
        limits,
        ..Config::default()
    }
}

/// The content of the last message the harness sent.
fn last_results(api: &MockHttpClient) -> Vec<Value> {
    let body = api.last_request().json();
    let last = body["messages"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(last["role"], "user");
    last["content"].as_array().unwrap().clone()
}

fn is_error(result: &Value) -> bool {
    result["is_error"] == true
}

#[derive(Deserialize, JsonSchema)]
struct Empty {}

/// Waits until two calls are inside it at once.
struct Meet(Barrier);

#[async_trait]
impl Tool for Meet {
    type Input = Empty;
    const NAME: &'static str = "meet";
    const DESCRIPTION: &'static str = "";
    const EFFECT: Effect = Effect::ReadOnly;
    async fn call(&self, _: Empty) -> Result<String, ToolError> {
        self.0.wait().await;
        Ok("met".into())
    }
}

macro_rules! counting_tool {
    ($type:ident, $name:literal, $effect:expr, $body:expr) => {
        #[derive(Clone, Default)]
        struct $type(Arc<AtomicU32>);
        #[async_trait]
        impl Tool for $type {
            type Input = Empty;
            const NAME: &'static str = $name;
            const DESCRIPTION: &'static str = "";
            const EFFECT: Effect = $effect;
            async fn call(&self, _: Empty) -> Result<String, ToolError> {
                let count = self.0.fetch_add(1, SeqCst) + 1;
                #[allow(clippy::redundant_closure_call)]
                ($body)(count).await
            }
        }
    };
}

counting_tool!(FlakyRead, "flaky_read", Effect::ReadOnly, async |n| {
    if n < 3 {
        Err(ToolError::Transient("busy".into()))
    } else {
        Ok("third time lucky".into())
    }
});
counting_tool!(Send_, "send", Effect::SideEffect, async |_| Err(
    ToolError::Transient("busy".into())
));
counting_tool!(Hang, "hang", Effect::SideEffect, async |_| {
    std::future::pending::<()>().await;
    Ok(String::new())
});
counting_tool!(Panics, "panics", Effect::ReadOnly, async |_| panic!("boom"));
counting_tool!(Big, "big", Effect::ReadOnly, async |_| Ok("é".repeat(100)));

// ---- Loop ----

#[tokio::test]
async fn runs_tools_and_returns_the_final_text() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "alpha").unwrap();
    let api = api([
        calls(&[("t1", "read_file", json!({"path": "a.txt"}))]),
        Message::mock("It says alpha."),
    ]);
    let registry = Registry::new()
        .with(ReadFile(Root::new(dir.path()).unwrap()))
        .unwrap();
    let outcome = Agent::new(api.client(), registry, Config::default())
        .run("What does a.txt say?")
        .await
        .unwrap();

    assert_eq!(outcome.stop, Stop::Completed);
    assert_eq!(outcome.text, "It says alpha.");
    assert_eq!(outcome.turns, 2);

    let body = api.last_request().json();
    assert_eq!(body["model"], "claude-opus-5-6");
    assert_eq!(body["thinking"]["type"], "adaptive");
    assert_eq!(body["output_config"]["effort"], "medium");
    assert_eq!(body["tools"][0]["name"], "read_file");
    assert!(body["tools"][0]["input_schema"]["properties"]["path"].is_object());
    assert_eq!(body["messages"].as_array().unwrap().len(), 3);
    let results = last_results(&api);
    assert_eq!(results[0]["tool_use_id"], "t1");
    assert!(results[0].to_string().contains("alpha"));
}

#[tokio::test]
async fn resumes_a_paused_turn_without_a_user_message() {
    let mut paused = Message::mock("Working");
    paused.stop_reason = Some(StopReason::PauseTurn);
    let api = api([paused, Message::mock("Done")]);
    let outcome = Agent::new(api.client(), Registry::new(), Config::default())
        .run("go")
        .await
        .unwrap();
    assert_eq!(outcome.text, "Done");
    let body = api.last_request().json();
    let messages = body["messages"].as_array().unwrap();
    assert_eq!(messages.last().unwrap()["role"], "assistant");
}

#[tokio::test]
async fn never_runs_tools_from_a_reply_that_was_cut_off() {
    for reason in [
        StopReason::MaxTokens,
        StopReason::Refusal,
        StopReason::SchemaEnforcementFailed,
    ] {
        let mut reply = calls(&[("t1", "send", json!({}))]);
        reply.stop_reason = Some(reason.clone());
        let api = api([reply]);
        let send = Send_::default();
        let registry = Registry::new().with(send.clone()).unwrap();
        let outcome = Agent::new(api.client(), registry, Config::default())
            .approver(AllowAll)
            .run("go")
            .await
            .unwrap();
        assert_eq!(outcome.stop, Stop::Api(reason.as_str().to_owned()));
        assert_eq!(send.0.load(SeqCst), 0);
    }
}

#[tokio::test(start_paused = true)]
async fn retries_a_stream_that_breaks_off() {
    let api = MockHttpClient::new();
    api.push_events([("message_stop", json!({"type": "message_stop"}))]);
    api.push_message_stream(Message::mock("Recovered"));
    let result = Agent::new(api.client(), Registry::new(), Config::default())
        .run("go")
        .await;
    match result {
        Ok(outcome) => assert_eq!(outcome.text, "Recovered"),
        Err(HarnessError::Stream(error)) => panic!("not retried: {error:?}"),
        Err(error) => panic!("{error:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn retries_only_server_errors_inside_a_stream() {
    for (kind, requests) in [("overloaded_error", 2), ("invalid_request_error", 1)] {
        let api = MockHttpClient::new();
        let error = json!({"type": "error", "error": {"type": kind, "message": "no"}});
        api.push_events([("error", error)]);
        api.push_message_stream(Message::mock("Recovered"));
        let result = Agent::new(api.client(), Registry::new(), Config::default())
            .run("go")
            .await;
        assert_eq!(result.is_ok(), requests == 2, "{kind}");
        assert_eq!(api.requests().len(), requests, "{kind}");
    }
}

// ---- Limits ----

#[tokio::test]
async fn turn_limit_stops_before_running_more_tools() {
    let api = api([
        calls(&[("t1", "send", json!({}))]),
        calls(&[("t2", "send", json!({}))]),
    ]);
    let send = Send_::default();
    let config = with_limits(Limits {
        max_turns: 2,
        ..Limits::default()
    });
    let outcome = Agent::new(
        api.client(),
        Registry::new().with(send.clone()).unwrap(),
        config,
    )
    .approver(AllowAll)
    .run("go")
    .await
    .unwrap();
    assert_eq!(outcome.stop, Stop::TurnLimit);
    assert_eq!(outcome.turns, 2);
    assert_eq!(send.0.load(SeqCst), 1);
}

#[tokio::test]
async fn token_limit_counts_cached_tokens_and_stops_before_tools() {
    let mut reply = calls(&[("t1", "send", json!({}))]);
    reply.usage.input_tokens = 10;
    reply.usage.cache_read_input_tokens = Some(80);
    reply.usage.output_tokens = 10;
    let api = api([reply]);
    let send = Send_::default();
    let config = with_limits(Limits {
        max_total_tokens: 100,
        ..Limits::default()
    });
    let outcome = Agent::new(
        api.client(),
        Registry::new().with(send.clone()).unwrap(),
        config,
    )
    .approver(AllowAll)
    .run("go")
    .await
    .unwrap();
    assert_eq!(outcome.stop, Stop::TokenLimit);
    assert_eq!(outcome.usage.total(), 100);
    assert_eq!(send.0.load(SeqCst), 0);
}

#[tokio::test(start_paused = true)]
async fn deadline_interrupts_a_running_tool_and_is_traced() {
    let api = api([calls(&[("t1", "hang", json!({}))])]);
    let buffer = Buffer::default();
    let config = with_limits(Limits {
        deadline: Duration::from_secs(5),
        ..Limits::default()
    });
    let outcome = Agent::new(
        api.client(),
        Registry::new().with(Hang::default()).unwrap(),
        config,
    )
    .approver(AllowAll)
    .trace(Trace::to_writer(buffer.clone()))
    .run("go")
    .await
    .unwrap();
    assert_eq!(outcome.stop, Stop::Deadline);
    assert_eq!(outcome.turns, 1);
    let events = buffer.events();
    let names: Vec<_> = events
        .iter()
        .map(|e| e["event"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "run_started",
            "model_reply",
            "approval_decided",
            "tool_started",
            "run_finished"
        ]
    );
}

// ---- Tool execution ----

#[tokio::test(start_paused = true)]
async fn read_only_calls_run_in_parallel() {
    // Each call blocks until the other has started, so running them in sequence would time out.
    let api = api([
        calls(&[("t1", "meet", json!({})), ("t2", "meet", json!({}))]),
        Message::mock("ok"),
    ]);
    let registry = Registry::new().with(Meet(Barrier::new(2))).unwrap();
    Agent::new(api.client(), registry, Config::default())
        .run("go")
        .await
        .unwrap();
    let results = last_results(&api);
    assert_eq!(results.len(), 2);
    assert_eq!(results[0]["tool_use_id"], "t1");
    assert_eq!(results[1]["tool_use_id"], "t2");
    assert!(!results.iter().any(is_error));
}

#[tokio::test]
async fn a_read_after_a_write_sees_the_write() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.txt");
    std::fs::write(&file, "old").unwrap();
    let root = Root::new(dir.path()).unwrap();
    let api = api([
        calls(&[
            ("t1", "read_file", json!({"path": "a.txt"})),
            (
                "t2",
                "write_file",
                json!({"path": "a.txt", "contents": "new"}),
            ),
            ("t3", "read_file", json!({"path": "a.txt"})),
        ]),
        Message::mock("ok"),
    ]);
    let registry = Registry::new()
        .with(ReadFile(root.clone()))
        .unwrap()
        .with(WriteFile(root))
        .unwrap();
    Agent::new(api.client(), registry, Config::default())
        .approver(AllowAll)
        .run("go")
        .await
        .unwrap();
    let results = last_results(&api);
    assert!(results[0].to_string().contains("old"));
    assert!(results[2].to_string().contains("new"));
}

#[tokio::test]
async fn changes_are_denied_by_default() {
    let dir = tempfile::tempdir().unwrap();
    let api = api([
        calls(&[(
            "t1",
            "write_file",
            json!({"path": "a.txt", "contents": "x"}),
        )]),
        Message::mock("ok"),
    ]);
    let registry = Registry::new()
        .with(WriteFile(Root::new(dir.path()).unwrap()))
        .unwrap();
    Agent::new(api.client(), registry, Config::default())
        .run("go")
        .await
        .unwrap();
    assert!(is_error(&last_results(&api)[0]));
    assert!(!dir.path().join("a.txt").exists());
}

#[tokio::test(start_paused = true)]
async fn only_repeatable_tools_are_retried() {
    let api = api([
        calls(&[("t1", "flaky_read", json!({})), ("t2", "send", json!({}))]),
        Message::mock("ok"),
    ]);
    let (flaky, send) = (FlakyRead::default(), Send_::default());
    let registry = Registry::new()
        .with(flaky.clone())
        .unwrap()
        .with(send.clone())
        .unwrap();
    Agent::new(api.client(), registry, Config::default())
        .approver(AllowAll)
        .run("go")
        .await
        .unwrap();
    assert_eq!(flaky.0.load(SeqCst), 3);
    assert_eq!(send.0.load(SeqCst), 1);
    let results = last_results(&api);
    assert!(!is_error(&results[0]));
    assert!(is_error(&results[1]));
}

#[tokio::test(start_paused = true)]
async fn failures_go_back_to_the_model() {
    let api = api([
        calls(&[
            ("t1", "nope", json!({})),
            ("t2", "read_file", json!({"file": "a"})),
            ("t3", "panics", json!({})),
            ("t4", "hang", json!({})),
        ]),
        Message::mock("ok"),
    ]);
    let dir = tempfile::tempdir().unwrap();
    let registry = Registry::new()
        .with(ReadFile(Root::new(dir.path()).unwrap()))
        .unwrap()
        .with(Panics::default())
        .unwrap()
        .with(Hang::default())
        .unwrap();
    let outcome = Agent::new(api.client(), registry, Config::default())
        .approver(AllowAll)
        .run("go")
        .await
        .unwrap();
    assert_eq!(outcome.stop, Stop::Completed);
    let results = last_results(&api);
    assert!(results.iter().all(is_error));
    for (result, text) in results.iter().zip([
        "Unknown tool",
        "Invalid input",
        "crashed",
        "may or may not have taken effect",
    ]) {
        assert!(result.to_string().contains(text), "{result}");
    }
}

#[tokio::test]
async fn long_output_is_cut_with_a_note() {
    let api = api([calls(&[("t1", "big", json!({}))]), Message::mock("ok")]);
    let config = with_limits(Limits {
        max_tool_output_bytes: 11, // in the middle of a two-byte character
        ..Limits::default()
    });
    Agent::new(
        api.client(),
        Registry::new().with(Big::default()).unwrap(),
        config,
    )
    .run("go")
    .await
    .unwrap();
    let text = last_results(&api)[0].to_string();
    assert!(text.contains("first 10 of 200 bytes"), "{text}");
}

#[test]
fn duplicate_names_are_rejected() {
    let registry = Registry::new().with(Big::default()).unwrap();
    assert!(registry.with(Big::default()).is_err());
}

// ---- File tools ----

#[cfg(unix)]
#[tokio::test]
async fn file_tools_stay_inside_the_root() {
    use std::os::unix::fs::symlink;
    let outer = tempfile::tempdir().unwrap();
    let secret = outer.path().join("secret");
    std::fs::write(&secret, "s").unwrap();
    let dir = outer.path().join("root");
    std::fs::create_dir(&dir).unwrap();
    symlink(&secret, dir.join("link")).unwrap();
    symlink(outer.path().join("missing"), dir.join("dangling")).unwrap();
    symlink(outer.path(), dir.join("up")).unwrap();
    let root = Root::new(&dir).unwrap();

    async fn read(root: &Root, path: &str) -> Result<String, ToolError> {
        let input = serde_json::from_value(json!({ "path": path })).unwrap();
        ReadFile(root.clone()).call(input).await
    }
    async fn write(root: &Root, path: &str) -> Result<String, ToolError> {
        let input = serde_json::from_value(json!({ "path": path, "contents": "x" })).unwrap();
        WriteFile(root.clone()).call(input).await
    }

    let absolute = secret.to_str().unwrap();
    for path in ["../secret", "link", "up/secret", absolute] {
        assert!(read(&root, path).await.is_err(), "read {path}");
        assert!(write(&root, path).await.is_err(), "write {path}");
    }
    for path in ["dangling", "up/new", "../new", "..", ".", "", "no/dir"] {
        assert!(write(&root, path).await.is_err(), "write {path}");
    }
    assert_eq!(std::fs::read_to_string(&secret).unwrap(), "s");
    assert!(!outer.path().join("missing").exists());
    assert!(!outer.path().join("new").exists());

    write(&root, "ok.txt").await.unwrap();
    assert_eq!(read(&root, "ok.txt").await.unwrap(), "x");
    let input = serde_json::from_value(json!({"path": "."})).unwrap();
    let listing = ListDir(root).call(input).await.unwrap();
    assert!(listing.contains("ok.txt"));
}

// ---- Trace ----

#[tokio::test]
async fn a_trace_can_be_replayed() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "alpha").unwrap();
    let root = Root::new(dir.path()).unwrap();
    let agent = |api: &MockHttpClient, buffer: &Buffer| {
        let registry = Registry::new().with(ReadFile(root.clone())).unwrap();
        Agent::new(api.client(), registry, Config::default())
            .trace(Trace::to_writer(buffer.clone()))
    };

    let original = api([
        calls(&[("t1", "read_file", json!({"path": "a.txt"}))]),
        Message::mock("alpha"),
    ]);
    let buffer = Buffer::default();
    let first = agent(&original, &buffer).run("go").await.unwrap();

    let replies = buffer
        .events()
        .into_iter()
        .filter(|e| e["event"] == "model_reply")
        .map(|e| serde_json::from_value(e["message"].clone()).unwrap());
    let replayed = api(replies);
    let second = agent(&replayed, &Buffer::default())
        .run("go")
        .await
        .unwrap();

    assert_eq!(second.text, first.text);
    assert_eq!(second.turns, first.turns);
    assert_eq!(
        replayed.last_request().json(),
        original.last_request().json()
    );
}

#[tokio::test(start_paused = true)]
async fn failed_requests_are_in_the_trace() {
    let api = MockHttpClient::new();
    let reset = || TransportError::io(io::Error::other("connection reset"));
    api.push_events_then_error(Vec::<(&str, Value)>::new(), reset());
    api.push_json(400, json!({"type": "error", "error": {"type": "invalid_request_error", "message": "No credit"}}));
    let trace = Buffer::default();
    let agent = Agent::new(api.client(), Registry::new(), Config::default());
    let result = agent.trace(Trace::to_writer(trace.clone())).run("Hi").await;

    assert!(matches!(result, Err(HarnessError::Call(_))));
    let events = trace.events();
    let failed: Vec<_> = events
        .iter()
        .filter(|event| event["event"] == "request_failed")
        .collect();
    assert_eq!(failed.len(), 2);
    assert_eq!(
        (&failed[0]["turn"], &failed[0]["will_retry"]),
        (&json!(1), &json!(true))
    );
    assert_eq!(failed[1]["will_retry"], false);
    assert!(failed[1]["error"].as_str().unwrap().contains("No credit"));
    // The pause before the second try is in the trace, although the clock on the wall didn't move.
    let ms = |event: &Value| event["ts_ms"].as_u64().unwrap();
    assert!(ms(failed[1]) - ms(failed[0]) >= 1_000);
}
