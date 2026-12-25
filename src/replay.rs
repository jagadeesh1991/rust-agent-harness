//! Turns a private trace into a replay that can be published.
//!
//! A trace is a complete record, so it can hold secrets. A replay copies only the fields listed in
//! [`Replay`] and passes every string through [`Redactor`]. Redaction finds known patterns, not
//! every secret: a person must still read a replay before it is published.

use std::{collections::BTreeMap, sync::LazyLock};

use regex::{Captures, Regex};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::TRACE_VERSION;

pub const REPLAY_FORMAT: &str = "ai-harness-replay";
pub const REPLAY_VERSION: u32 = 1;
/// The model name of runs whose replies were written by hand. See [`Replay::scripted`].
pub const SCRIPTED_MODEL: &str = "scripted";

#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub struct Replay {
    pub format: String,
    pub version: u32,
    pub title: String,
    /// The model's replies were written by hand. The tools, approvals and limits still ran for real.
    pub scripted: bool,
    pub model: String,
    pub task: String,
    pub tools: Vec<String>,
    pub steps: Vec<Step>,
    /// Why the run ended, or `None` if the trace stops before the run did.
    pub stop: Option<Value>,
    pub usage: Usage,
    /// How many strings or parts of strings were removed.
    pub redactions: usize,
}

#[derive(Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Step {
    /// A model reply. Thinking blocks are left out.
    Reply {
        /// Milliseconds since the run started.
        at_ms: u64,
        turn: u32,
        text: String,
        calls: Vec<Call>,
        usage: Usage,
    },
    Tool {
        at_ms: u64,
        call_id: String,
        name: String,
        /// `None` if the call never started: it was denied, invalid or unknown.
        effect: Option<String>,
        is_error: bool,
        output: String,
        attempts: u32,
        elapsed_ms: u64,
    },
}

#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub struct Call {
    pub id: String,
    pub name: String,
    pub input: Value,
}

/// All zero for scripted runs.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Usage {
    pub input: u64,
    pub cache_write: u64,
    pub cache_read: u64,
    pub output: u64,
}

#[derive(Debug, thiserror::Error)]
pub enum ReplayError {
    #[error("line {line}: {error}")]
    Parse {
        line: usize,
        error: serde_json::Error,
    },
    #[error("the trace has version {0}, but this program reads version {TRACE_VERSION}")]
    Version(u32),
    #[error("the trace does not start with run_started")]
    NoStart,
}

// ---- The parts of a trace that are read ----

#[derive(Deserialize)]
struct Line {
    ts_ms: u64,
    #[serde(flatten)]
    event: TraceEvent,
}

#[derive(Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
enum TraceEvent {
    RunStarted {
        version: u32,
        model: String,
        task: String,
        tools: Vec<String>,
    },
    ModelReply {
        turn: u32,
        message: TraceMessage,
    },
    /// Left out: the text of an error can name internal systems.
    RequestFailed {},
    /// The name of a person can be in it, so nothing of it is published.
    ApprovalDecided {},
    ToolStarted {
        id: String,
        effect: String,
    },
    ToolFinished {
        id: String,
        name: String,
        is_error: bool,
        output: String,
        attempts: u32,
        elapsed_ms: u64,
    },
    RunFinished {
        stop: Value,
        usage: Usage,
    },
}

#[derive(Deserialize)]
struct TraceMessage {
    content: Vec<Value>,
    usage: TraceUsage,
}

#[derive(Deserialize)]
struct TraceUsage {
    input_tokens: u64,
    cache_creation_input_tokens: Option<u64>,
    cache_read_input_tokens: Option<u64>,
    output_tokens: u64,
}

impl Replay {
    /// Reads a JSONL trace. A trace without an end, from a run that crashed, is accepted.
    pub fn from_trace(
        jsonl: &str,
        title: &str,
        redactor: &mut Redactor,
    ) -> Result<Self, ReplayError> {
        let mut lines = jsonl
            .lines()
            .enumerate()
            .filter(|(_, text)| !text.trim().is_empty())
            .map(|(i, text)| {
                serde_json::from_str::<Line>(text)
                    .map_err(|error| ReplayError::Parse { line: i + 1, error })
            });
        let Some(first) = lines.next().transpose()? else {
            return Err(ReplayError::NoStart);
        };
        let TraceEvent::RunStarted {
            version,
            model,
            task,
            tools,
        } = first.event
        else {
            return Err(ReplayError::NoStart);
        };
        if version != TRACE_VERSION {
            return Err(ReplayError::Version(version));
        }

        let mut replay = Self {
            format: REPLAY_FORMAT.into(),
            version: REPLAY_VERSION,
            title: title.into(),
            scripted: model == SCRIPTED_MODEL,
            model,
            task: redactor.text(&task),
            tools,
            steps: Vec::new(),
            stop: None,
            usage: Usage::default(),
            redactions: 0,
        };
        let mut effects = BTreeMap::new();
        for line in lines {
            let line = line?;
            let at_ms = line.ts_ms.saturating_sub(first.ts_ms);
            match line.event {
                TraceEvent::RunStarted { .. } => return Err(ReplayError::NoStart),
                TraceEvent::ModelReply { turn, message } => {
                    replay.steps.push(reply(at_ms, turn, message, redactor));
                }
                TraceEvent::RequestFailed {} | TraceEvent::ApprovalDecided {} => {}
                TraceEvent::ToolStarted { id, effect } => {
                    effects.insert(id, effect);
                }
                TraceEvent::ToolFinished {
                    id,
                    name,
                    is_error,
                    output,
                    attempts,
                    elapsed_ms,
                } => replay.steps.push(Step::Tool {
                    at_ms,
                    effect: effects.remove(&id),
                    call_id: id,
                    name,
                    is_error,
                    output: redactor.text(&output),
                    attempts,
                    elapsed_ms,
                }),
                TraceEvent::RunFinished { stop, usage } => {
                    replay.stop = Some(stop);
                    replay.usage = usage;
                }
            }
        }
        replay.redactions = redactor.count;
        Ok(replay)
    }
}

fn reply(at_ms: u64, turn: u32, message: TraceMessage, redactor: &mut Redactor) -> Step {
    let mut text = Vec::new();
    let mut calls = Vec::new();
    for block in message.content {
        let field = |name: &str| block[name].as_str().unwrap_or_default().to_owned();
        match block["type"].as_str() {
            Some("text") => text.push(redactor.text(&field("text"))),
            Some("tool_use") => calls.push(Call {
                id: field("id"),
                name: field("name"),
                input: redactor.value(&block["input"]),
            }),
            _ => {}
        }
    }
    Step::Reply {
        at_ms,
        turn,
        text: text.join("\n\n"),
        calls,
        usage: Usage {
            input: message.usage.input_tokens,
            cache_write: message.usage.cache_creation_input_tokens.unwrap_or(0),
            cache_read: message.usage.cache_read_input_tokens.unwrap_or(0),
            output: message.usage.output_tokens,
        },
    }
}

// ---- Redaction ----

/// Patterns to remove, and what to put in their place. `$1` keeps what comes before a secret.
static PATTERNS: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
    [
        (
            r"-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?(?:-----END [A-Z ]*PRIVATE KEY-----|\z)",
            "[private key]",
        ),
        (
            r"\b(?:sk-[A-Za-z0-9_-]{16,}|gh[a-z]_[A-Za-z0-9]{20,}|github_pat_\w{20,}|xox[a-z]-[\w-]{10,}|(?:AKIA|ASIA)[0-9A-Z]{16}|AIza[\w-]{30,})",
            "[secret]",
        ),
        (r"\beyJ[\w-]{8,}\.[\w-]{8,}\.[\w-]*", "[token]"),
        (r"(?i)(\b(?:bearer|basic)\s+)[\w.~+/=-]{12,}", "$1[secret]"),
        (r"(://[^\s/:@]+:)[^\s/@]+@", "$1[secret]@"),
        (
            r#"(?i)((?:api[_-]?key|access[_-]?key|token|secret|password|passwd|credential)["']?\s*[:=]\s*["']?)[^\s"',;\[]{8,}"#,
            "$1[secret]",
        ),
        (r"[\w.+-]+@[\w-]+(?:\.[\w-]+)*\.[A-Za-z]{2,}\b", "[email]"),
        (
            r#"(^|[\s"'`=(:,\[])/(?:home|Users|root|tmp|var|private|mnt|opt|srv|workspace)(?:/[^\s"'`:,)\]]*)?"#,
            "$1[path]",
        ),
        (r#"(?i)\b[a-z]:\\+Users\\[^\s"'`:,)\]]*"#, "[path]"),
    ]
    .into_iter()
    .map(|(pattern, with)| (Regex::new(pattern).expect("a valid pattern"), with))
    .collect()
});

static SENSITIVE_KEY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:api[_-]?key|access[_-]?key|token|secret|password|passwd|credential)$")
        .expect("a valid pattern")
});

/// Removes secrets, email addresses and absolute paths from text.
#[derive(Default)]
pub struct Redactor {
    literals: Vec<String>,
    count: usize,
}

impl Redactor {
    /// `literals` are extra strings to remove, such as a customer's name.
    pub fn new(literals: impl IntoIterator<Item = String>) -> Self {
        let literals = literals.into_iter().filter(|text| !text.is_empty());
        Self {
            literals: literals.collect(),
            count: 0,
        }
    }

    pub fn text(&mut self, text: &str) -> String {
        let mut text = text.to_owned();
        for literal in &self.literals {
            self.count += text.matches(literal.as_str()).count();
            text = text.replace(literal.as_str(), "[removed]");
        }
        for (pattern, with) in &*PATTERNS {
            text = pattern
                .replace_all(&text, |found: &Captures<'_>| {
                    self.count += 1;
                    let mut out = String::new();
                    found.expand(with, &mut out);
                    out
                })
                .into_owned();
        }
        text
    }

    /// Redacts every string and key inside `value`, and all of a value whose key names a secret.
    pub fn value(&mut self, value: &Value) -> Value {
        match value {
            Value::String(text) => Value::String(self.text(text)),
            Value::Array(items) => items.iter().map(|item| self.value(item)).collect(),
            Value::Object(fields) => fields
                .iter()
                .map(|(key, value)| {
                    let clean = if SENSITIVE_KEY.is_match(key) && !value.is_null() {
                        self.count += 1;
                        Value::String("[secret]".into())
                    } else {
                        self.value(value)
                    };
                    (self.text(key), clean)
                })
                .collect(),
            other => other.clone(),
        }
    }
}
