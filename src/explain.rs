//! Reads a trace and says where time and money went, and why a run went wrong.
//!
//! [`Explained::read`] rebuilds the run from the events. [`Explained::findings`] looks for causes, the most
//! likely first. [`Explained::otlp`] exports the run for tools that read OpenTelemetry.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::audit;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Explained {
    pub model: String,
    /// `None` if the trace has no end.
    pub stop: Option<Stop>,
    pub start_ms: u64,
    pub end_ms: u64,
    pub turns: Vec<Turn>,
    pub calls: Vec<Call>,
    pub failed_requests: Vec<FailedRequest>,
    /// Hash of the first line. It names the run in an export.
    id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Stop {
    pub kind: String,
    #[serde(default)]
    pub detail: Option<String>,
}

/// One reply of the model.
#[derive(Clone, Debug, PartialEq)]
pub struct Turn {
    pub number: u32,
    /// When the request that was answered went out. Earlier, failed ones are in `failed_requests`.
    pub start_ms: u64,
    pub end_ms: u64,
    pub usage: Usage,
    /// Billionths of a dollar. `None` if the model is not in the price list.
    pub cost: Option<u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub id: String,
    pub name: String,
    pub turn: u32,
    /// Includes the wait for approval.
    pub start_ms: u64,
    /// `None` if the call was still running when the trace ends.
    pub end_ms: Option<u64>,
    pub approval_ms: u64,
    pub denied: bool,
    pub is_error: bool,
    /// `false` for calls that never started: denied, invalid or unknown.
    pub started: bool,
    pub changes_something: bool,
    input: String,
    output: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailedRequest {
    pub turn: u32,
    pub start_ms: u64,
    pub end_ms: u64,
    pub error: String,
    pub will_retry: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Usage {
    #[serde(rename = "input_tokens")]
    pub input: u64,
    #[serde(
        rename = "cache_creation_input_tokens",
        default,
        deserialize_with = "or_zero"
    )]
    pub cache_write: u64,
    #[serde(
        rename = "cache_read_input_tokens",
        default,
        deserialize_with = "or_zero"
    )]
    pub cache_read: u64,
    #[serde(rename = "output_tokens")]
    pub output: u64,
}

impl Usage {
    /// Everything that was sent to the model.
    pub fn prompt(&self) -> u64 {
        self.input + self.cache_write + self.cache_read
    }

    /// In billionths of a dollar, from the public price list of December 2026. The cache is assumed to
    /// live for five minutes, as the harness asks for.
    fn cost(&self, model: &str) -> Option<u64> {
        let (input, output, read) = match model {
            "claude-opus-5-6" | "claude-opus-5-5" => (4_000, 20_000, 200),
            "claude-sonnet-5-6" | "claude-sonnet-5-5" => (2_000, 10_000, 100),
            _ => return None,
        };
        Some(
            self.input * input
                + self.cache_write * input * 5 / 4
                + self.cache_read * read
                + self.output * output,
        )
    }
}

fn or_zero<'de, D: serde::Deserializer<'de>>(value: D) -> Result<u64, D::Error> {
    Ok(Option::deserialize(value)?.unwrap_or(0))
}

/// Why a run failed, was slow or was expensive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Cause {
    /// The API refused a request or could not be reached.
    ApiFailed,
    /// The process ended while a tool was running.
    DiedInTool,
    /// The process ended at another time.
    Died,
    /// The API ended the reply early.
    CutOff,
    /// The same call again and again, with the same result.
    Loop,
    ToolKeepsFailing,
    Denied,
    /// A limit was reached, and nothing stands out.
    TooMuchWork,
    SlowTool,
    SlowApproval,
    SlowModel,
    /// One result that is sent again with every later request.
    BigOutput,
    /// The start of the conversation was not reused, so it was paid in full again.
    CacheLost,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub cause: Cause,
    pub turn: u32,
    pub tool: Option<String>,
    pub detail: String,
}

/// Where the time went. The parts add up to the whole run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Times {
    pub model_ms: u64,
    pub tools_ms: u64,
    pub approval_ms: u64,
    pub failed_requests_ms: u64,
    pub other_ms: u64,
}

#[derive(Debug, thiserror::Error)]
pub enum ExplainError {
    #[error("line {line}: {error}")]
    Parse {
        line: usize,
        error: serde_json::Error,
    },
    #[error("the trace does not start with run_started")]
    NoStart,
}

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
        model: String,
    },
    ModelReply {
        turn: u32,
        message: Reply,
    },
    RequestFailed {
        turn: u32,
        error: String,
        will_retry: bool,
    },
    ApprovalDecided {
        id: String,
        allowed: bool,
    },
    ToolStarted {
        id: String,
        name: String,
        effect: String,
        input: Value,
    },
    ToolFinished {
        id: String,
        name: String,
        is_error: bool,
        output: String,
        elapsed_ms: u64,
    },
    RunFinished {
        stop: Stop,
    },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
struct Reply {
    usage: Usage,
    content: Vec<Value>,
}

/// A step is slow if it takes at least this long, and [`TIMES_USUAL`] as long as the usual step of its kind.
const SLOW_MS: u64 = 30_000;
const TIMES_USUAL: u64 = 4;
/// A person needs a moment to read.
const SLOW_APPROVAL_MS: u64 = 60_000;
/// The same call with the same result, so many times in a row.
const REPEATS: usize = 3;
/// Smaller amounts are not worth a finding.
const CACHED_TOKENS: u64 = 1_000;
const BIG_OUTPUT_TOKENS: u64 = 4_000;
const BYTES_PER_TOKEN: u64 = 4;

impl Explained {
    /// Reads a JSONL trace, also one that has no end.
    pub fn read(jsonl: &str) -> Result<Self, ExplainError> {
        let mut run = Self::default();
        // The last moment at which one thing ended and the next one began.
        let mut now = 0;
        let mut inputs: BTreeMap<String, String> = BTreeMap::new();
        let mut open: BTreeMap<String, Call> = BTreeMap::new();
        for (i, text) in jsonl.lines().enumerate() {
            let line: Line = serde_json::from_str(text)
                .map_err(|error| ExplainError::Parse { line: i + 1, error })?;
            let ts = line.ts_ms;
            if (i == 0) != matches!(line.event, TraceEvent::RunStarted { .. }) {
                return Err(ExplainError::NoStart);
            }
            let turn = run.turns.last().map_or(0, |turn| turn.number);
            let call = |id: &str, name: &str, start_ms: u64| Call {
                id: id.to_owned(),
                name: name.to_owned(),
                turn,
                start_ms,
                end_ms: None,
                approval_ms: 0,
                denied: false,
                is_error: false,
                started: false,
                changes_something: false,
                input: String::new(),
                output: String::new(),
            };
            match line.event {
                TraceEvent::RunStarted { model } => {
                    run.model = model;
                    run.start_ms = ts;
                    run.id = audit::hash(text);
                    now = ts;
                }
                TraceEvent::ModelReply { turn, message } => {
                    inputs = message
                        .content
                        .iter()
                        .filter(|block| block["type"] == "tool_use")
                        .map(|block| {
                            (
                                block["id"].as_str().unwrap_or_default().to_owned(),
                                block["input"].to_string(),
                            )
                        })
                        .collect();
                    let cost = message.usage.cost(&run.model);
                    run.turns.push(Turn {
                        number: turn,
                        start_ms: now,
                        end_ms: ts,
                        usage: message.usage,
                        cost,
                    });
                    now = ts;
                }
                TraceEvent::RequestFailed {
                    turn,
                    error,
                    will_retry,
                } => {
                    run.failed_requests.push(FailedRequest {
                        turn,
                        start_ms: now,
                        end_ms: ts,
                        error,
                        will_retry,
                    });
                    now = ts;
                }
                TraceEvent::ApprovalDecided { id, allowed } => {
                    // Calls that need approval run alone, so this one began when the last thing ended.
                    let mut call = call(&id, "", now);
                    call.approval_ms = ts.saturating_sub(now);
                    call.denied = !allowed;
                    open.insert(id, call);
                }
                TraceEvent::ToolStarted {
                    id,
                    name,
                    effect,
                    input,
                } => {
                    let call = open
                        .entry(id.clone())
                        .or_insert_with(|| call(&id, &name, ts));
                    call.name = name;
                    call.started = true;
                    call.changes_something = effect != "read_only";
                    call.input = input.to_string();
                }
                TraceEvent::ToolFinished {
                    id,
                    name,
                    is_error,
                    output,
                    elapsed_ms,
                } => {
                    let start = ts.saturating_sub(elapsed_ms);
                    let mut call = open.remove(&id).unwrap_or_else(|| call(&id, &name, start));
                    call.name = name;
                    call.is_error = is_error;
                    call.output = output;
                    call.end_ms = Some(ts);
                    if let Some(input) = inputs.get(&id) {
                        call.input.clone_from(input);
                    }
                    run.calls.push(call);
                    now = ts;
                }
                TraceEvent::RunFinished { stop } => run.stop = Some(stop),
                TraceEvent::Other => {}
            }
            run.end_ms = ts;
        }
        if run.id.is_empty() {
            return Err(ExplainError::NoStart);
        }
        run.calls.extend(open.into_values());
        Ok(run)
    }

    /// In billionths of a dollar. `None` if the model is not in the price list.
    pub fn cost(&self) -> Option<u64> {
        self.turns.iter().map(|turn| turn.cost).sum()
    }

    pub fn times(&self) -> Times {
        let mut times = Times {
            model_ms: self
                .turns
                .iter()
                .map(|turn| turn.end_ms - turn.start_ms)
                .sum(),
            approval_ms: self.calls.iter().map(|call| call.approval_ms).sum(),
            failed_requests_ms: self
                .failed_requests
                .iter()
                .map(|failed| failed.end_ms - failed.start_ms)
                .sum(),
            ..Times::default()
        };
        // Calls can overlap, so their durations can't be added.
        let mut spans: Vec<_> = self
            .calls
            .iter()
            .map(|call| {
                (
                    call.start_ms + call.approval_ms,
                    call.end_ms.unwrap_or(self.end_ms),
                )
            })
            .collect();
        spans.sort_unstable();
        let mut done = 0;
        for (start, end) in spans {
            times.tools_ms += end.saturating_sub(start.max(done));
            done = done.max(end);
        }
        let known = times.model_ms + times.tools_ms + times.approval_ms + times.failed_requests_ms;
        times.other_ms = (self.end_ms - self.start_ms).saturating_sub(known);
        times
    }

    /// Likely causes, the most important first. Empty if nothing stands out.
    pub fn findings(&self) -> Vec<Finding> {
        let mut findings = Vec::new();
        let last_turn = self.turns.last().map_or(0, |turn| turn.number);
        let limit = match &self.stop {
            None => {
                findings.push(self.sudden_end(last_turn));
                None
            }
            Some(stop) => match stop.kind.as_str() {
                "completed" => None,
                "api" => {
                    let reason = stop.detail.as_deref().unwrap_or("unknown");
                    let detail = format!("The API ended the reply early: {reason}");
                    findings.push(Finding {
                        cause: Cause::CutOff,
                        turn: last_turn,
                        tool: None,
                        detail,
                    });
                    None
                }
                kind => Some(kind),
            },
        };
        // Repetition explains a limit better than a slow step does, except if time ran out.
        let mut heavy = self.heavy_steps();
        let mut stuck: Vec<_> = self
            .repeated_call()
            .into_iter()
            .chain(self.given_up())
            .collect();
        if limit == Some("deadline") {
            findings.append(&mut heavy);
            findings.append(&mut stuck);
        } else {
            findings.append(&mut stuck);
            findings.append(&mut heavy);
        }
        if let (Some(limit), true) = (limit, findings.is_empty()) {
            let detail = format!("The run reached its limit ({limit}), and no step stands out");
            findings.push(Finding {
                cause: Cause::TooMuchWork,
                turn: last_turn,
                tool: None,
                detail,
            });
        }
        findings
    }

    fn sudden_end(&self, last_turn: u32) -> Finding {
        if let Some(failed) = self
            .failed_requests
            .last()
            .filter(|failed| !failed.will_retry)
        {
            let detail = format!("A request failed for good: {}", failed.error);
            return Finding {
                cause: Cause::ApiFailed,
                turn: failed.turn,
                tool: None,
                detail,
            };
        }
        match self.calls.iter().find(|call| call.end_ms.is_none()) {
            Some(call) => call.finding(
                Cause::DiedInTool,
                format!(
                    "The process ended while `{}` was running. It may have taken effect",
                    call.name
                ),
            ),
            None => Finding {
                cause: Cause::Died,
                turn: last_turn,
                tool: None,
                detail: "The process ended between two steps".into(),
            },
        }
    }

    /// The same call with the same result, and nothing changed in between.
    fn repeated_call(&self) -> Option<Finding> {
        let mut seen: BTreeMap<(&str, &str, &str), usize> = BTreeMap::new();
        let mut worst: Option<(&Call, usize)> = None;
        for call in &self.calls {
            if call.changes_something && !call.is_error {
                seen.clear();
            }
            let count = seen
                .entry((&call.name, &call.input, &call.output))
                .or_default();
            *count += 1;
            if *count >= REPEATS && worst.is_none_or(|(_, most)| *count > most) {
                worst = Some((call, *count));
            }
        }
        worst.map(|(call, count)| {
            call.finding(
                Cause::Loop,
                format!(
                    "`{}` ran {count} times with the same input and result",
                    call.name
                ),
            )
        })
    }

    /// Something that the agent tried until the end and never got.
    fn given_up(&self) -> Vec<Finding> {
        let mut findings = Vec::new();
        let mut names: Vec<_> = self.calls.iter().map(|call| call.name.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        for name in names {
            let last: Vec<_> = self
                .calls
                .iter()
                .rev()
                .filter(|call| call.name == name)
                .take_while(|call| call.is_error)
                .collect();
            let Some(latest) = last.first() else { continue };
            if latest.denied {
                findings.push(latest.finding(
                    Cause::Denied,
                    format!("`{name}` was not allowed: {}", latest.output),
                ));
            } else if last.len() >= REPEATS {
                let detail = format!(
                    "`{name}` failed {} times in a row, last with: {}",
                    last.len(),
                    latest.output
                );
                findings.push(latest.finding(Cause::ToolKeepsFailing, detail));
            }
        }
        findings
    }

    /// Steps that took much of the time or of the tokens, the largest share first.
    fn heavy_steps(&self) -> Vec<Finding> {
        let mut heavy: Vec<(f64, Finding)> = Vec::new();
        let whole = (self.end_ms - self.start_ms).max(1);
        let mut slow = |ms: u64, finding: Finding| heavy.push((ms as f64 / whole as f64, finding));

        let own_ms = |call: &Call| {
            call.end_ms
                .unwrap_or(self.end_ms)
                .saturating_sub(call.start_ms + call.approval_ms)
        };
        let usual = median(self.calls.iter().map(own_ms));
        for call in &self.calls {
            let ms = own_ms(call);
            if ms >= SLOW_MS.max(usual * TIMES_USUAL) {
                slow(
                    ms,
                    call.finding(
                        Cause::SlowTool,
                        format!("`{}` took {} s", call.name, ms / 1000),
                    ),
                );
            }
            if call.approval_ms >= SLOW_APPROVAL_MS {
                let detail = format!(
                    "`{}` waited {} s for approval",
                    call.name,
                    call.approval_ms / 1000
                );
                slow(call.approval_ms, call.finding(Cause::SlowApproval, detail));
            }
        }
        let usual = median(self.turns.iter().map(|turn| turn.end_ms - turn.start_ms));
        for turn in &self.turns {
            let ms = turn.end_ms - turn.start_ms;
            if ms >= SLOW_MS.max(usual * TIMES_USUAL) {
                let detail = format!("The reply took {} s", ms / 1000);
                slow(
                    ms,
                    Finding {
                        cause: Cause::SlowModel,
                        turn: turn.number,
                        tool: None,
                        detail,
                    },
                );
            }
        }

        let sent: u64 = self.turns.iter().map(|turn| turn.usage.prompt()).sum();
        for call in &self.calls {
            let later = self
                .turns
                .iter()
                .filter(|turn| turn.number > call.turn)
                .count() as u64;
            let tokens = call.output.len() as u64 / BYTES_PER_TOKEN;
            let share = (tokens * later) as f64 / sent.max(1) as f64;
            if tokens >= BIG_OUTPUT_TOKENS && share >= 0.4 {
                let detail = format!(
                    "The result of `{}` has about {tokens} tokens and was sent {later} times, {:.0}% of all input",
                    call.name,
                    100.0 * share
                );
                heavy.push((share, call.finding(Cause::BigOutput, detail)));
            }
        }
        // Only the first loss: if the cause stays, so do the losses.
        let lost = self.turns.windows(2).filter(|pair| {
            let before = pair[0].usage.cache_read + pair[0].usage.cache_write;
            before >= CACHED_TOKENS && pair[1].usage.cache_read < before / 2
        });
        let lost: Vec<_> = lost.map(|pair| &pair[1]).collect();
        if let Some(first) = lost.first() {
            let tokens: u64 = lost
                .iter()
                .map(|turn| turn.usage.input + turn.usage.cache_write)
                .sum();
            let detail = format!(
                "From turn {}, {tokens} tokens were not read from the cache",
                first.number
            );
            let finding = Finding {
                cause: Cause::CacheLost,
                turn: first.number,
                tool: None,
                detail,
            };
            heavy.push((tokens as f64 / sent.max(1) as f64, finding));
        }

        heavy.retain(|(share, _)| *share >= 0.2);
        heavy.sort_by(|a, b| b.0.total_cmp(&a.0));
        heavy.into_iter().map(|(_, finding)| finding).collect()
    }

    /// The run in the JSON format of OpenTelemetry (OTLP), with the names for generative AI.
    ///
    /// Only names, times, tokens and results as "error" or not. No texts, inputs or outputs.
    pub fn otlp(&self) -> Value {
        let trace_id = &self.id[..32];
        let span_id = |name: &str| audit::hash(&format!("{}{name}", self.id))[..16].to_owned();
        let root = span_id("run");
        let span = |id: String,
                    parent: &str,
                    name: String,
                    times: (u64, u64),
                    attributes: Value,
                    failed: bool| {
            let attributes: Vec<_> = attributes
                .as_object()
                .into_iter()
                .flatten()
                .map(|(key, value)| {
                    let value = match value {
                        // 64-bit numbers are strings in this format.
                        Value::Number(number) => json!({"intValue": number.to_string()}),
                        other => json!({"stringValue": other}),
                    };
                    json!({"key": key, "value": value})
                })
                .collect();
            json!({
                "traceId": trace_id, "spanId": id, "parentSpanId": parent, "name": name, "kind": 1,
                "startTimeUnixNano": format!("{}000000", times.0), "endTimeUnixNano": format!("{}000000", times.1),
                "attributes": attributes, "status": {"code": if failed { 2 } else { 1 }},
            })
        };
        let completed = self
            .stop
            .as_ref()
            .is_some_and(|stop| stop.kind == "completed");
        let mut spans = vec![span(
            root.clone(),
            "",
            "invoke_agent".into(),
            (self.start_ms, self.end_ms),
            json!({"gen_ai.operation.name": "invoke_agent", "gen_ai.request.model": self.model,
                "ai_harness.stop": self.stop.as_ref().map_or("none", |stop| &stop.kind)}),
            !completed,
        )];
        for turn in &self.turns {
            let mut attributes = json!({
                "gen_ai.operation.name": "chat", "gen_ai.provider.name": "anthropic",
                "gen_ai.request.model": self.model, "gen_ai.usage.input_tokens": turn.usage.prompt(),
                "gen_ai.usage.output_tokens": turn.usage.output,
                "gen_ai.usage.cache_read.input_tokens": turn.usage.cache_read,
                "gen_ai.usage.cache_creation.input_tokens": turn.usage.cache_write,
            });
            if let Some(cost) = turn.cost {
                attributes["ai_harness.cost_nano_usd"] = cost.into();
            }
            let id = span_id(&format!("turn {}", turn.number));
            spans.push(span(
                id,
                &root,
                format!("chat {}", self.model),
                (turn.start_ms, turn.end_ms),
                attributes,
                false,
            ));
        }
        for (i, failed) in self.failed_requests.iter().enumerate() {
            let id = span_id(&format!("failed {i}"));
            let attributes =
                json!({"gen_ai.operation.name": "chat", "gen_ai.request.model": self.model});
            spans.push(span(
                id,
                &root,
                format!("chat {}", self.model),
                (failed.start_ms, failed.end_ms),
                attributes,
                true,
            ));
        }
        for call in &self.calls {
            let id = span_id(&format!("call {}", call.id));
            let end = call.end_ms.unwrap_or(self.end_ms);
            if call.approval_ms > 0 {
                let times = (call.start_ms, call.start_ms + call.approval_ms);
                let child = span_id(&format!("approval {}", call.id));
                spans.push(span(
                    child,
                    &id,
                    "wait for approval".into(),
                    times,
                    json!({}),
                    call.denied,
                ));
            }
            let attributes = json!({"gen_ai.operation.name": "execute_tool", "gen_ai.tool.name": call.name,
                "gen_ai.tool.call.id": call.id});
            let failed = call.is_error || call.end_ms.is_none();
            spans.push(span(
                id,
                &root,
                format!("execute_tool {}", call.name),
                (call.start_ms, end),
                attributes,
                failed,
            ));
        }
        json!({"resourceSpans": [{
            "resource": {"attributes": [{"key": "service.name", "value": {"stringValue": "ai-harness"}}]},
            "scopeSpans": [{"scope": {"name": "ai-harness"}, "spans": spans}],
        }]})
    }
}

impl Call {
    fn finding(&self, cause: Cause, detail: String) -> Finding {
        Finding {
            cause,
            turn: self.turn,
            tool: Some(self.name.clone()),
            detail,
        }
    }
}

fn median(values: impl Iterator<Item = u64>) -> u64 {
    let mut values: Vec<_> = values.collect();
    values.sort_unstable();
    values.get(values.len() / 2).copied().unwrap_or(0)
}
