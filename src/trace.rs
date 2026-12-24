//! An append-only JSONL log of a run.

use std::{
    fs::OpenOptions,
    io::{self, Write},
    path::Path,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

use anthropic::types::messages::Message;
use serde::Serialize;
use serde_json::Value;

use crate::{Effect, Stop, TokenUsage};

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
pub struct Trace(Option<Mutex<Box<dyn Write + Send>>>);

impl Trace {
    pub fn disabled() -> Self {
        Self(None)
    }

    pub fn to_writer(writer: impl Write + Send + 'static) -> Self {
        Self(Some(Mutex::new(Box::new(writer))))
    }

    /// Fails if the file exists, so that one file is always one run.
    pub fn create(path: impl AsRef<Path>) -> io::Result<Self> {
        let file = OpenOptions::new().write(true).create_new(true).open(path)?;
        Ok(Self::to_writer(file))
    }

    pub(crate) fn record(&self, event: &Event<'_>) -> io::Result<()> {
        #[derive(Serialize)]
        struct Line<'a> {
            ts_ms: u128,
            #[serde(flatten)]
            event: &'a Event<'a>,
        }
        let Some(writer) = &self.0 else { return Ok(()) };
        let ts_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let mut line = serde_json::to_vec(&Line { ts_ms, event })?;
        line.push(b'\n');
        let mut writer = writer.lock().unwrap_or_else(|e| e.into_inner());
        writer.write_all(&line)?;
        writer.flush()
    }
}
