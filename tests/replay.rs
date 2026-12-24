use ai_harness::replay::{Redactor, Replay, ReplayError, Step};
use serde_json::json;

fn redact(text: &str) -> String {
    Redactor::default().text(text)
}

fn trace(lines: &[serde_json::Value]) -> String {
    lines.iter().map(|line| format!("{line}\n")).collect()
}

fn started(version: u32) -> serde_json::Value {
    json!({"ts_ms": 1000, "event": "run_started", "version": version, "model": "m",
           "task": "Look in /home/ann/app", "tools": ["read_file"]})
}

#[test]
fn removes_secrets_emails_and_absolute_paths() {
    // Built from parts, so that secret scanners don't report this file.
    let secrets = [
        ["sk-", "ant-api03-abcdefghijklmnop"].concat(),
        ["gh", "p_abcdefghijklmnopqrstuvwxyz0123456789"].concat(),
        ["AK", "IAABCDEFGHIJKLMNOP"].concat(),
        ["ey", "JhbGciOiJIUzI1.eyJzdWIiOiIxMjM0.c2lnbmF0dXJl"].concat(),
        [
            "-----BEGIN RSA ",
            "PRIVATE KEY-----\nabc\n-----END RSA PRIVATE KEY-----",
        ]
        .concat(),
        "ann.lee+x@mail.example.com".into(),
        "/home/ann/app/src/main.rs".into(),
        "/Users/ann".into(),
        r"C:\Users\ann\app".into(),
    ];
    for secret in &secrets {
        let clean = redact(&format!("before {secret} after"));
        assert!(!clean.contains(secret.as_str()), "{clean}");
        assert!(clean.starts_with("before ["), "{clean}");
        assert!(clean.ends_with("] after"), "{clean}");
    }
    assert_eq!(
        redact("password = \"hunter2hunter2\""),
        "password = \"[secret]\""
    );
    assert_eq!(
        redact("Authorization: Bearer abcdef0123456789"),
        "Authorization: Bearer [secret]"
    );
    assert_eq!(
        redact("postgres://app:pa55@db/x"),
        "postgres://app:[secret]@db/x"
    );
}

#[test]
fn keeps_ordinary_code() {
    for text in [
        "src/main.rs:10",
        "../deploy.env: outside the working directory",
        "let token: String = next();",
        "max_total_tokens: 2_000_000",
        "https://example.com/home/page",
        "a / b",
    ] {
        assert_eq!(redact(text), text);
    }
}

#[test]
fn removes_literals_and_values_of_sensitive_keys() {
    let mut redactor = Redactor::new(["Acme".to_owned(), String::new()]);
    let clean = redactor.value(&json!({
        "api_key": "short", "db": {"password": 1234}, "note": ["For Acme"], "token": null
    }));
    assert_eq!(
        clean,
        json!({"api_key": "[secret]", "db": {"password": "[secret]"},
               "note": ["For [removed]"], "token": null})
    );
}

#[test]
fn copies_only_listed_fields_and_redacts_them() {
    let text = trace(&[
        started(1),
        json!({"ts_ms": 1005, "event": "model_reply", "turn": 1, "message": {
            "content": [
                {"type": "thinking", "thinking": "PRIVATE THOUGHT", "signature": "SIGNATURE"},
                {"type": "text", "text": "Reading /home/ann/x"},
                {"type": "tool_use", "id": "t1", "name": "read_file", "input": {"path": "/home/ann/x"}}
            ],
            "usage": {"input_tokens": 5, "cache_creation_input_tokens": null,
                      "cache_read_input_tokens": 7, "output_tokens": 3},
            "id": "MESSAGE_ID"}}),
        json!({"ts_ms": 1006, "event": "tool_finished", "id": "t1", "name": "read_file",
               "is_error": true, "output": "/home/ann/x: denied", "attempts": 0, "elapsed_ms": 1}),
    ]);
    let replay = Replay::from_trace(&text, "Title", &mut Redactor::default()).unwrap();

    let json = serde_json::to_string(&replay).unwrap();
    for private in ["ann", "THOUGHT", "SIGNATURE", "MESSAGE_ID"] {
        assert!(!json.contains(private), "{private} in {json}");
    }
    assert_eq!(replay.redactions, 4);
    assert_eq!(replay.stop, None, "the trace has no end");
    assert!(!replay.scripted);
    let Step::Reply { at_ms, usage, .. } = &replay.steps[0] else {
        panic!("{:?}", replay.steps);
    };
    assert_eq!((*at_ms, usage.cache_read), (5, 7));
    // The call never started, so its effect is unknown.
    assert!(matches!(&replay.steps[1], Step::Tool { effect: None, .. }));
}

#[test]
fn rejects_traces_it_cannot_read() {
    let read = |text: &str| Replay::from_trace(text, "", &mut Redactor::default()).unwrap_err();
    assert!(matches!(read(""), ReplayError::NoStart));
    assert!(matches!(
        read(&trace(&[started(99)])),
        ReplayError::Version(99)
    ));
    let broken = trace(&[started(1)]) + "{\"ts_ms\": 1, \"eve";
    assert!(matches!(read(&broken), ReplayError::Parse { line: 2, .. }));
}
