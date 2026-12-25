use std::{
    io::Write,
    sync::{Arc, Mutex},
};

use ai_harness::{
    Agent, Config, Registry, Trace,
    audit::{AuditError, verify},
    tools::{Root, WriteFile},
};
use anthropic::{transport::mock::MockHttpClient, types::messages::Message};
use serde_json::{Value, json};

#[derive(Clone, Default)]
struct Buffer(Arc<Mutex<Vec<u8>>>);

impl Write for Buffer {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().write(data)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The trace of a real run in which a write was denied, and its head.
async fn run() -> (String, String) {
    let dir = tempfile::tempdir().unwrap();
    let root = Root::new(dir.path()).unwrap();
    let api = MockHttpClient::new();
    let mut call = serde_json::to_value(Message::mock("")).unwrap();
    call["stop_reason"] = json!("tool_use");
    call["content"] = json!([{"type": "tool_use", "id": "t1", "name": "write_file",
                              "input": {"path": "a.txt", "contents": "x"}}]);
    api.push_message_stream(serde_json::from_value::<Message>(call).unwrap());
    api.push_message_stream(Message::mock("done"));
    let buffer = Buffer::default();
    let registry = Registry::new().with(WriteFile(root)).unwrap();
    let outcome = Agent::new(api.client(), registry, Config::default())
        .trace(Trace::to_writer(buffer.clone()))
        .run("go")
        .await
        .unwrap();
    let trace = String::from_utf8(buffer.0.lock().unwrap().clone()).unwrap();
    (trace, outcome.trace_head.unwrap())
}

#[tokio::test]
async fn a_run_leaves_an_intact_trace() {
    let (trace, head) = run().await;
    let intact = verify(&trace, Some(&head)).unwrap();
    assert_eq!(intact.lines, trace.lines().count());
    assert!(intact.finished);
}

#[tokio::test]
async fn the_trace_says_who_decided() {
    let (trace, _) = run().await;
    let mut events = trace
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap());
    let decision = events.find(|e| e["event"] == "approval_decided").unwrap();
    assert_eq!(decision["approver"], "deny-all");
    assert_eq!(decision["allowed"], false);
    assert_eq!(decision["input"]["path"], "a.txt");
    assert!(decision["reason"].as_str().unwrap().contains("not allow"));
}

#[tokio::test]
async fn any_changed_byte_is_noticed() {
    let (trace, head) = run().await;
    for i in 0..trace.len() {
        let mut bytes = trace.clone().into_bytes();
        bytes[i] = if bytes[i] == b'0' { b'1' } else { b'0' };
        let changed = String::from_utf8(bytes).unwrap();
        assert!(verify(&changed, Some(&head)).is_err(), "byte {i}");
    }
}

#[tokio::test]
async fn deleted_moved_and_added_lines_are_noticed() {
    let (trace, head) = run().await;
    let lines: Vec<&str> = trace.split_inclusive('\n').collect();
    for i in 0..lines.len() {
        let mut deleted = lines.clone();
        deleted.remove(i);
        assert!(
            verify(&deleted.concat(), Some(&head)).is_err(),
            "delete {i}"
        );
        let mut added = lines.clone();
        added.insert(i, lines[i]);
        assert!(verify(&added.concat(), Some(&head)).is_err(), "add {i}");
        if i > 0 {
            let mut moved = lines.clone();
            moved.swap(i - 1, i);
            assert!(verify(&moved.concat(), Some(&head)).is_err(), "move {i}");
        }
    }
    assert_eq!(verify("", Some(&head)), Err(AuditError::Empty));
}

#[tokio::test]
async fn only_the_head_reveals_a_missing_end() {
    let (trace, head) = run().await;
    let cut: String = trace.split_inclusive('\n').take(3).collect();
    let intact = verify(&cut, None).unwrap();
    assert!(!intact.finished);
    let error = verify(&cut, Some(&head)).unwrap_err();
    assert!(matches!(error, AuditError::WrongHead { .. }));
}
