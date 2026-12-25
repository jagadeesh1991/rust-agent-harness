//! Runs the tool calls of one model reply.

use std::{io, panic::AssertUnwindSafe, time::Duration};

use anthropic::types::messages::{ToolResultBlockParam, ToolUseBlock};
use futures::{FutureExt, future::try_join_all};
use tokio::time::{Instant, sleep, timeout};

use crate::{Approver, Decision, Effect, Event, Registry, ToolError, Trace, tool::ErasedTool};

const MAX_ATTEMPTS: u32 = 3;
const RETRY_DELAY: Duration = Duration::from_millis(200);

pub(crate) struct Executor<'a> {
    pub registry: &'a Registry,
    pub approver: &'a dyn Approver,
    pub trace: &'a Trace,
    pub max_output_bytes: usize,
}

impl Executor<'_> {
    /// Returns one result per call, in order. Adjacent read-only calls run concurrently; any other
    /// call is a barrier, so a read the model placed after a write sees that write.
    ///
    /// Tool failures become error results. The only `Err` is a trace that can't be written.
    pub async fn run_all(&self, calls: &[&ToolUseBlock]) -> io::Result<Vec<ToolResultBlockParam>> {
        let mut results = Vec::with_capacity(calls.len());
        for group in calls.chunk_by(|a, b| self.is_parallel(a) && self.is_parallel(b)) {
            results.extend(try_join_all(group.iter().map(|call| self.run_one(call))).await?);
        }
        Ok(results)
    }

    fn is_parallel(&self, call: &ToolUseBlock) -> bool {
        self.registry
            .get(&call.name)
            .is_none_or(|tool| tool.effect() == Effect::ReadOnly)
    }

    async fn run_one(&self, call: &ToolUseBlock) -> io::Result<ToolResultBlockParam> {
        let started = Instant::now();
        let mut attempts = 0;
        let result = match self.admit(call).await? {
            Ok(tool) => {
                self.trace.record(&Event::ToolStarted {
                    id: &call.id,
                    name: &call.name,
                    effect: tool.effect(),
                    input: &call.input,
                })?;
                attempt(tool, call, &mut attempts).await
            }
            Err(reason) => Err(reason),
        };

        let is_error = result.is_err();
        let output = truncate(result.unwrap_or_else(|e| e), self.max_output_bytes);
        self.trace.record(&Event::ToolFinished {
            id: &call.id,
            name: &call.name,
            is_error,
            output: &output,
            attempts,
            elapsed_ms: started.elapsed().as_millis(),
        })?;
        Ok(if is_error {
            call.error_result(output)
        } else {
            call.result(output)
        })
    }

    /// Looks up the tool, validates the input, then asks for approval if the tool needs it. The inner
    /// `Err` is the reason not to run the call.
    async fn admit(&self, call: &ToolUseBlock) -> io::Result<Result<&dyn ErasedTool, String>> {
        let Some(tool) = self.registry.get(&call.name) else {
            let names: Vec<_> = self.registry.names().collect();
            return Ok(Err(format!(
                "Unknown tool {:?}. Available: {}",
                call.name,
                names.join(", ")
            )));
        };
        if let Err(reason) = tool.validate(call) {
            return Ok(Err(reason));
        }
        if !tool.effect().needs_approval() {
            return Ok(Ok(tool));
        }
        let decision = self
            .approver
            .decide(&call.name, tool.effect(), &call.input)
            .await;
        let reason = match &decision {
            Decision::Allow => None,
            Decision::Deny(reason) => Some(reason.as_str()),
        };
        self.trace.record(&Event::ApprovalDecided {
            id: &call.id,
            name: &call.name,
            input: &call.input,
            approver: &self.approver.name(),
            allowed: decision == Decision::Allow,
            reason,
        })?;
        Ok(match reason {
            None => Ok(tool),
            Some(reason) => Err(format!("Not run: {reason}")),
        })
    }
}

async fn attempt(
    tool: &dyn ErasedTool,
    call: &ToolUseBlock,
    attempts: &mut u32,
) -> Result<String, String> {
    loop {
        *attempts += 1;
        let run = AssertUnwindSafe(tool.call(call)).catch_unwind();
        match timeout(tool.timeout(), run).await {
            Ok(Ok(Ok(output))) => return Ok(output),
            Ok(Ok(Err(ToolError::Transient(_))))
                if tool.effect().retryable() && *attempts < MAX_ATTEMPTS =>
            {
                sleep(RETRY_DELAY * 2u32.pow(*attempts - 1)).await;
            }
            Ok(Ok(Err(error))) => return Err(error.to_string()),
            Ok(Err(_)) => return Err(format!("{} crashed", call.name)),
            Err(_) => {
                let mut message = format!("{} timed out after {:?}", call.name, tool.timeout());
                if tool.effect() != Effect::ReadOnly {
                    message
                        .push_str(". It may or may not have taken effect: check before retrying");
                }
                return Err(message);
            }
        }
    }
}

/// Cuts `text` to at most `max` bytes and says so, so the model knows output is missing.
fn truncate(mut text: String, max: usize) -> String {
    if text.len() > max {
        let total = text.len();
        text.truncate(text.floor_char_boundary(max));
        text.push_str(&format!(
            "\n[truncated: first {} of {total} bytes]",
            text.len()
        ));
    }
    text
}
