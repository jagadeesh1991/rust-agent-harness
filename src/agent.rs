//! The agent loop.

use std::{io, time::Duration};

use anthropic::{
    CallError, Client, StreamError,
    types::messages::{
        CacheControl, ContentBlock, EffortLevel, Message, MessageCreateParams, MessageParam,
        OutputConfig, StopReason, ThinkingConfigAdaptive, Usage,
    },
};
use serde::Serialize;
use tokio::time::{Instant, sleep, timeout_at};

use crate::{Approver, DenyAll, Event, Registry, Trace, exec::Executor, trace::TRACE_VERSION};

const STREAM_ATTEMPTS: u32 = 3;

/// Hard limits on one run.
#[derive(Clone, Debug)]
pub struct Limits {
    /// Model requests, including resumed ones.
    pub max_turns: u32,
    /// All tokens processed, summed over requests: input, cache reads and writes, and output. The
    /// history is counted again on each request. Checked after each reply, so the last reply can
    /// overshoot it.
    pub max_total_tokens: u64,
    /// Wall-clock time, including time spent waiting for approval. A tool that is running when it
    /// expires is dropped.
    pub deadline: Duration,
    /// Longest tool output the model sees. The rest is cut off, with a note.
    pub max_tool_output_bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_turns: 30,
            max_total_tokens: 2_000_000,
            deadline: Duration::from_secs(15 * 60),
            max_tool_output_bytes: 64 * 1024,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub model: String,
    pub system: Option<String>,
    pub effort: EffortLevel,
    /// Output limit for one reply, thinking included.
    pub max_tokens: i64,
    pub limits: Limits,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            model: "claude-opus-5-6".into(),
            system: None,
            effort: EffortLevel::Medium,
            max_tokens: 64_000,
            limits: Limits::default(),
        }
    }
}

/// Why a run ended. Only [`Stop::Completed`] means that the model finished.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum Stop {
    Completed,
    TurnLimit,
    TokenLimit,
    Deadline,
    /// The API ended the reply early, for example with `max_tokens` or `refusal`. Tool calls in
    /// that reply were not run, because they can be incomplete.
    Api(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct TokenUsage {
    pub input: u64,
    pub cache_write: u64,
    pub cache_read: u64,
    pub output: u64,
}

impl TokenUsage {
    pub fn total(&self) -> u64 {
        self.input + self.cache_write + self.cache_read + self.output
    }

    fn add(&mut self, usage: &Usage) {
        let count = |tokens: i64| u64::try_from(tokens).unwrap_or(0);
        self.input += count(usage.input_tokens);
        self.cache_write += count(usage.cache_creation_input_tokens.unwrap_or(0));
        self.cache_read += count(usage.cache_read_input_tokens.unwrap_or(0));
        self.output += count(usage.output_tokens);
    }
}

#[derive(Clone, Debug)]
pub struct Outcome {
    pub stop: Stop,
    /// Text of the last reply. Partial unless `stop` is [`Stop::Completed`].
    pub text: String,
    pub turns: u32,
    pub usage: TokenUsage,
    /// See [`Trace::head`].
    pub trace_head: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum HarnessError {
    #[error("request failed: {0}")]
    Call(#[from] CallError),
    #[error("reply was interrupted: {0}")]
    Stream(#[from] StreamError),
    #[error("could not write the trace: {0}")]
    Trace(#[from] io::Error),
}

pub struct Agent {
    client: Client,
    registry: Registry,
    config: Config,
    approver: Box<dyn Approver>,
    trace: Trace,
}

impl Agent {
    /// Creates an agent that denies every tool that is not read-only, and writes no trace.
    pub fn new(client: Client, registry: Registry, config: Config) -> Self {
        Self {
            client,
            registry,
            config,
            approver: Box::new(DenyAll),
            trace: Trace::disabled(),
        }
    }

    pub fn approver(mut self, approver: impl Approver + 'static) -> Self {
        self.approver = Box::new(approver);
        self
    }

    pub fn trace(mut self, trace: Trace) -> Self {
        self.trace = trace;
        self
    }

    /// Works on `task` until the model finishes or a limit is reached. Reaching a limit is an
    /// [`Outcome`], not an error.
    pub async fn run(&self, task: &str) -> Result<Outcome, HarnessError> {
        self.trace.record(&Event::RunStarted {
            version: TRACE_VERSION,
            model: &self.config.model,
            task,
            tools: self.registry.names().collect(),
        })?;
        let mut outcome = Outcome {
            stop: Stop::Deadline,
            text: String::new(),
            turns: 0,
            usage: TokenUsage::default(),
            trace_head: None,
        };
        let deadline = Instant::now() + self.config.limits.deadline;
        if let Ok(stop) = timeout_at(deadline, self.drive(task, &mut outcome)).await {
            outcome.stop = stop?;
        }
        self.trace.record(&Event::RunFinished {
            stop: &outcome.stop,
            turns: outcome.turns,
            usage: outcome.usage,
        })?;
        outcome.trace_head = self.trace.head();
        Ok(outcome)
    }

    async fn drive(&self, task: &str, outcome: &mut Outcome) -> Result<Stop, HarnessError> {
        let limits = &self.config.limits;
        let executor = Executor {
            registry: &self.registry,
            approver: &*self.approver,
            trace: &self.trace,
            max_output_bytes: limits.max_tool_output_bytes,
        };
        let mut params = self.first_request(task);

        while outcome.turns < limits.max_turns {
            let mut reply = self.request(&params, outcome.turns + 1).await?;
            outcome.turns += 1;
            outcome.usage.add(&reply.usage);
            outcome.text = reply.text().to_string();
            self.trace.record(&Event::ModelReply {
                turn: outcome.turns,
                message: &reply,
            })?;

            match &reply.stop_reason {
                Some(StopReason::EndTurn) => return Ok(Stop::Completed),
                Some(StopReason::ToolUse | StopReason::PauseTurn) => {}
                Some(other) => return Ok(Stop::Api(other.as_str().to_owned())),
                None => return Ok(Stop::Api("missing stop_reason".into())),
            }
            // Check the limits before running tools: nobody would read the results.
            if outcome.usage.total() >= limits.max_total_tokens {
                return Ok(Stop::TokenLimit);
            }
            if outcome.turns == limits.max_turns {
                break;
            }

            // The API rejects empty text blocks in a request. Everything else, thinking included,
            // must go back unchanged.
            reply
                .content
                .retain(|block| !matches!(block, ContentBlock::Text(t) if t.text.is_empty()));
            if reply.stop_reason == Some(StopReason::ToolUse) {
                let calls: Vec<_> = reply.tool_uses().collect();
                let results = executor.run_all(&calls).await?;
                params = params
                    .add_message(reply)
                    .add_message(MessageParam::user(results));
            } else {
                params = params.add_message(reply);
            }
        }
        Ok(Stop::TurnLimit)
    }

    fn first_request(&self, task: &str) -> MessageCreateParams {
        let config = &self.config;
        let mut params = MessageCreateParams::new(
            config.model.as_str(),
            [MessageParam::user(task)],
            config.max_tokens,
        )
        .thinking(ThinkingConfigAdaptive::new())
        .output_config(OutputConfig::new().effort(config.effort.clone()))
        .cache_control(CacheControl::ephemeral());
        if let Some(system) = &config.system {
            params = params.system(system.as_str());
        }
        for tool in self.registry.definitions() {
            params = params.add_tool(tool);
        }
        params
    }

    /// Gets one complete reply. The SDK retries requests that fail to start, but not streams that
    /// break off. Those are safe to repeat here, because no tool has run yet.
    async fn request(
        &self,
        params: &MessageCreateParams,
        turn: u32,
    ) -> Result<Message, HarnessError> {
        let failed = |error: &dyn std::error::Error, will_retry| {
            self.trace.record(&Event::RequestFailed {
                turn,
                error: &error.to_string(),
                will_retry,
            })
        };
        let mut attempt = 1;
        loop {
            let started = self
                .client
                .messages()
                .create_stream(params)
                .accumulate()
                .await;
            let stream = match started {
                Ok(stream) => stream,
                Err(error) => {
                    failed(&error, false)?;
                    return Err(error.into());
                }
            };
            match stream.final_message().await {
                Ok(message) => return Ok(message),
                Err(error) if attempt < STREAM_ATTEMPTS && is_transient(&error) => {
                    failed(&error, true)?;
                    sleep(Duration::from_secs(1) * attempt).await;
                    attempt += 1;
                }
                Err(error) => {
                    failed(&error, false)?;
                    return Err(error.into());
                }
            }
        }
    }
}

fn is_transient(error: &StreamError) -> bool {
    match error {
        StreamError::Event(event) => !event.is_client_error(),
        StreamError::Timeout(_) | StreamError::Connection(_) => true,
        _ => false,
    }
}
