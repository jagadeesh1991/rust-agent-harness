//! An append-only JSONL log of a run. Each line holds the hash of the line before it, so that
//! [`crate::audit::verify`] notices changes.

use std::{
    fs::OpenOptions,
    io::{self, Write},
    path::Path,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

use tokio::time::Instant;

use anthropic::types::messages::Message;
use serde::Serialize;
use serde_json::Value;

use crate::{Effect, Stop, TokenUsage, audit};

/// Version of the trace format. Raise it when an existing field changes meaning or goes away.
pub const TRACE_VERSION: u32 = 1;

#[derive(Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event<'a> {
    RunStarted {
        version: u32,
        model: &'a str,
        task: &'a str,
        tools: Vec<&'static str>,
    },
    /// The complete reply, which is enough to replay the run.
    ModelReply { turn: u32, message: &'a Message },
    /// A request that failed, or whose reply broke off. If it isn't repeated, the run ends here, without
    /// `run_finished`. Repeats inside the SDK, for example after a 429, are not visible.
    RequestFailed {
        turn: u32,
        error: &'a str,
        will_retry: bool,
    },
    /// Who allowed or denied a call that needs approval, and why.
    ApprovalDecided {
        id: &'a str,
        name: &'a str,
        input: &'a Value,
        approver: &'a str,
        allowed: bool,
        reason: Option<&'a str>,
    },
    /// Written before the tool runs, so a crash still leaves evidence of the attempt.
    ToolStarted {
        id: &'a str,
        name: &'a str,
        effect: Effect,
        input: &'a Value,
    },
    /// Also written for calls that never started: invalid, unknown or denied.
    ToolFinished {
        id: &'a str,
        name: &'a str,
        is_error: bool,
        output: &'a str,
        attempts: u32,
        elapsed_ms: u128,
    },
    RunFinished {
        stop: &'a Stop,
        turns: u32,
        usage: TokenUsage,
    },
}

/// Where events go. Traces hold full prompts, tool inputs and outputs: treat them as sensitive.
pub struct Trace(Option<Mutex<Chain>>);

struct Chain {
    writer: Box<dyn Write + Send>,
    /// Hash of the last line.
    head: String,
    /// Wall-clock time at the start. Later times are counted from here with a clock that never jumps, so
    /// that differences are real durations.
    start: SystemTime,
    clock: Instant,
}

impl Trace {
    pub fn disabled() -> Self {
        Self(None)
    }

    pub fn to_writer(writer: impl Write + Send + 'static) -> Self {
        Self(Some(Mutex::new(Chain {
            writer: Box::new(writer),
            head: audit::START.into(),
            start: SystemTime::now(),
            clock: Instant::now(),
        })))
    }

    /// Fails if the file exists, so that one file is always one run.
    pub fn create(path: impl AsRef<Path>) -> io::Result<Self> {
        let file = OpenOptions::new().write(true).create_new(true).open(path)?;
        Ok(Self::to_writer(file))
    }

    /// Hash of the last line, or `None` without a trace. Keep it somewhere else than the trace: it
    /// proves that the trace is complete and unchanged.
    pub fn head(&self) -> Option<String> {
        let chain = self.0.as_ref()?.lock().unwrap_or_else(|e| e.into_inner());
        Some(chain.head.clone())
    }

    pub(crate) fn record(&self, event: &Event<'_>) -> io::Result<()> {
        #[derive(Serialize)]
        struct Line<'a> {
            ts_ms: u128,
            prev: &'a str,
            #[serde(flatten)]
            event: &'a Event<'a>,
        }
        let Some(chain) = &self.0 else { return Ok(()) };
        let mut chain = chain.lock().unwrap_or_else(|e| e.into_inner());
        let ts_ms = (chain.start + chain.clock.elapsed())
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let mut line = serde_json::to_string(&Line {
            ts_ms,
            prev: &chain.head,
            event,
        })?;
        let head = audit::hash(&line);
        line.push('\n');
        chain.writer.write_all(line.as_bytes())?;
        chain.writer.flush()?;
        chain.head = head;
        Ok(())
    }
}
