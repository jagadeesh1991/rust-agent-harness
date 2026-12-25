//! Plants one fault in each of many runs and checks whether the trace leads to it. Faults of time and size start
//! just above normal, so that the limits of the method show.
//!
//! `cargo run --release --example planted_faults -- <dev|test> [show]`, or `-- example <trace.jsonl>` for one trace
//!
//! The engine, its limits, retries and the trace are real. The model and the tools are simulated, in virtual
//! time, so hours take seconds. Every run also has harmless trouble: errors that are repaired by a second
//! try, replies that break off, tests that take a while and people who need a moment.

use std::{
    io::{self, Write},
    sync::{Arc, Mutex},
    time::Duration,
};

use ai_harness::{
    Agent, Approver, Config, Decision, Effect, Limits, Registry, Tool, ToolError, Trace,
    explain::{Cause, Explained},
};
use anthropic::{
    ClientBuilder,
    transport::{AttemptOptions, Body, HttpClient, TransportError, mock::MockHttpClient},
    types::messages::{ContentBlockParam, Message, StopReason, ToolUseBlockParam},
};
use async_trait::async_trait;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::time::sleep;

const RUNS: u64 = 200;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Fault {
    None,
    ApiDown,
    KilledInTool,
    CutOff,
    Loop,
    BrokenTool,
    Denied,
    SlowTool,
    SlowApproval,
    SlowReply,
    BigOutput,
    CacheLost,
    // These leave no direct sign in the trace.
    HiddenRetries,
    WrongData,
}

const FAULTS: [(Fault, &str); 14] = [
    (Fault::None, "No fault"),
    (Fault::ApiDown, "API refuses requests"),
    (Fault::KilledInTool, "Process killed in a tool"),
    (Fault::CutOff, "Reply cut off"),
    (Fault::Loop, "Same call in a loop"),
    (Fault::BrokenTool, "Tool always fails"),
    (Fault::Denied, "Approval denied"),
    (Fault::SlowTool, "Slow tool"),
    (Fault::SlowApproval, "Slow approval"),
    (Fault::SlowReply, "Slow reply"),
    (Fault::BigOutput, "Huge tool output"),
    (Fault::CacheLost, "Cache not reused"),
    (Fault::HiddenRetries, "API busy, SDK repeats"),
    (Fault::WrongData, "Tool returns wrong data"),
];

/// A small generator (SplitMix64), so that runs repeat exactly.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// From `low` up to `high`, both included.
    fn range(&mut self, low: u64, high: u64) -> u64 {
        low + self.next() % (high - low + 1)
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.range(1, 100) <= percent
    }
}

// ---- The tools: the input says what they do ----

#[derive(Clone, Deserialize, JsonSchema)]
struct Behavior {
    #[allow(dead_code, reason = "makes the call unique")]
    target: String,
    ms: u64,
    bytes: usize,
    fails: bool,
}

async fn behave(name: &str, input: Behavior) -> Result<String, ToolError> {
    sleep(Duration::from_millis(input.ms)).await;
    if input.fails {
        return Err(ToolError::Failed(format!(
            "{name} failed on {}",
            input.target
        )));
    }
    Ok(format!("{}: {}", input.target, "x".repeat(input.bytes)))
}

macro_rules! tool {
    ($type:ident, $name:literal, $effect:expr) => {
        struct $type;

        #[async_trait]
        impl Tool for $type {
            type Input = Behavior;
            const NAME: &'static str = $name;
            const DESCRIPTION: &'static str = "Simulated";
            const EFFECT: Effect = $effect;
            const TIMEOUT: Duration = Duration::from_secs(3600);

            async fn call(&self, input: Behavior) -> Result<String, ToolError> {
                behave($name, input).await
            }
        }
    };
}
tool!(ReadFile, "read_file", Effect::ReadOnly);
tool!(Search, "search", Effect::ReadOnly);
tool!(RunTests, "run_tests", Effect::ReadOnly);
tool!(WriteFile, "write_file", Effect::Idempotent);

/// Takes as long as the script says, in order.
struct Person(Mutex<std::vec::IntoIter<(u64, bool)>>);

#[async_trait]
impl Approver for Person {
    fn name(&self) -> String {
        "simulated person".into()
    }

    async fn decide(&self, _: &str, _: Effect, _: &Value) -> Decision {
        let (ms, allowed) = self.0.lock().unwrap().next().unwrap_or((1_000, true));
        sleep(Duration::from_millis(ms)).await;
        if allowed {
            Decision::Allow
        } else {
            Decision::Deny("Not in this directory".into())
        }
    }
}

// ---- The model ----

#[derive(Clone)]
struct Reply {
    ms: u64,
    calls: Vec<(&'static str, Value)>,
    stop: Option<StopReason>,
    /// Replies that break off before this one.
    breaks: u32,
    /// Times that the API says "overloaded" before this one.
    busy: u32,
    refused: bool,
    cached: bool,
}

struct Api {
    script: Mutex<Vec<Reply>>,
    turn: Mutex<usize>,
    cached: Mutex<u64>,
}

struct Shared(Arc<Api>);

impl HttpClient for Shared {
    async fn send(
        &self,
        request: http::Request<Body>,
        options: AttemptOptions,
    ) -> Result<http::Response<Body>, TransportError> {
        let (parts, body) = request.into_parts();
        let bytes = body
            .as_bytes()
            .ok_or_else(|| {
                TransportError::io(io::Error::other("a request is never a stream here"))
            })?
            .to_vec();
        let turn = *self.0.turn.lock().unwrap();
        let mock = MockHttpClient::new();
        let ms = {
            let mut script = self.0.script.lock().unwrap();
            // A model that is never done, if a limit is to end the run.
            let index = turn.min(script.len() - 1);
            let reply = &mut script[index];
            let mut ms = reply.ms;
            if reply.refused {
                mock.push_json(400, json!({"type": "error", "error": {"type": "invalid_request_error", "message": "Your credit balance is too low"}}));
            } else if reply.busy > 0 {
                reply.busy -= 1;
                ms = 40_000;
                mock.push_json(529, json!({"type": "error", "error": {"type": "overloaded_error", "message": "Overloaded"}}));
            } else if reply.breaks > 0 {
                reply.breaks -= 1;
                mock.push_events_then_error(
                    Vec::<(&str, Value)>::new(),
                    TransportError::io(io::Error::other("connection reset")),
                );
            } else {
                let blocks: Vec<ContentBlockParam> = reply
                    .calls
                    .iter()
                    .enumerate()
                    .map(|(i, (name, input))| {
                        ToolUseBlockParam::builder()
                            .id(format!("call_{turn}_{i}"))
                            .name(*name)
                            .input(input.clone())
                            .build()
                            .into()
                    })
                    .collect();
                let mut message = if blocks.is_empty() {
                    Message::mock("Done")
                } else {
                    Message::mock(blocks)
                };
                if let Some(stop) = &reply.stop {
                    message.stop_reason = Some(stop.clone());
                }
                // As in the API: what was sent before is read from the cache, the rest is written.
                let tokens = bytes.len() as u64 / 4;
                let mut cached = self.0.cached.lock().unwrap();
                let read = if reply.cached && *cached >= 1_024 {
                    (*cached).min(tokens)
                } else {
                    0
                };
                *cached = tokens;
                message.usage.input_tokens = 3;
                message.usage.cache_read_input_tokens = Some(read as i64);
                message.usage.cache_creation_input_tokens = Some((tokens - read) as i64);
                message.usage.output_tokens = (reply.ms / 20) as i64;
                mock.push_message_stream(message);
                *self.0.turn.lock().unwrap() += 1;
            }
            ms
        };
        sleep(Duration::from_millis(ms)).await;
        mock.send(http::Request::from_parts(parts, Body::from(bytes)), options)
            .await
    }
}

// ---- One run ----

/// What a correct explanation says. `turn` is `None` where several are right.
struct Truth {
    cause: Option<Cause>,
    tool: Option<&'static str>,
    turn: Option<u32>,
}

struct Plan {
    script: Vec<Reply>,
    approvals: Vec<(u64, bool)>,
    /// Ends the process after this turn, in the middle of its tool.
    killed: bool,
    truth: Truth,
}

fn plan(fault: Fault, random: &mut Random) -> Plan {
    let turns = random.range(7, 16) as usize;
    let mut script = Vec::new();
    let mut approvals = Vec::new();
    let mut count = 0;
    let mut input = |ms: u64, bytes: u64, fails: bool| {
        count += 1;
        json!({"target": format!("src/file_{count}.rs"), "ms": ms, "bytes": bytes, "fails": fails})
    };
    let mut again: Option<&'static str> = None;
    // Start with a real prompt, so that caching has something to do.
    for turn in 0..turns {
        let mut calls = Vec::new();
        if let Some(name) = again.take() {
            calls.push((
                name,
                input(random.range(50, 3_000), random.range(200, 4_000), false),
            ));
        } else {
            match random.range(1, 10) {
                1..=6 => {
                    for _ in 0..random.range(1, 3) {
                        let name = if random.chance(60) {
                            "read_file"
                        } else {
                            "search"
                        };
                        calls.push((
                            name,
                            input(random.range(20, 2_000), random.range(1_000, 12_000), false),
                        ));
                    }
                }
                7 | 8 => calls.push((
                    "run_tests",
                    input(random.range(4_000, 25_000), random.range(300, 6_000), false),
                )),
                _ => calls.push(("write_file", input(random.range(20, 300), 40, false))),
            }
            if random.chance(20) {
                let (name, input) = &mut calls[0];
                input["fails"] = true.into();
                again = Some(name);
            }
        }
        if calls.iter().any(|(name, _)| *name == "write_file") {
            approvals.push((random.range(2_000, 25_000), true));
        }
        let last = turn + 1 == turns;
        script.push(Reply {
            ms: random.range(2_000, 18_000),
            calls: if last { Vec::new() } else { calls },
            stop: None,
            breaks: u32::from(random.chance(5)),
            busy: 0,
            refused: false,
            cached: true,
        });
    }

    // The fault, somewhere in the middle.
    let at = random.range(2, turns as u64 - 3) as usize;
    let number = at as u32 + 1;
    let mut killed = false;
    let mut truth = Truth {
        cause: None,
        tool: None,
        turn: Some(number),
    };
    let approvals_before = |script: &[Reply]| {
        script[..at]
            .iter()
            .flat_map(|reply| &reply.calls)
            .filter(|(name, _)| *name == "write_file")
            .count()
    };
    match fault {
        Fault::None => truth.turn = None,
        Fault::ApiDown => {
            script[at].refused = true;
            truth.cause = Some(Cause::ApiFailed);
        }
        Fault::KilledInTool => {
            script[at].calls = vec![("run_tests", input(random.range(5_000, 20_000), 300, false))];
            script.truncate(at + 1);
            killed = true;
            truth.cause = Some(Cause::DiedInTool);
            truth.tool = Some("run_tests");
        }
        Fault::CutOff => {
            script[at].stop = Some(if random.chance(50) {
                StopReason::MaxTokens
            } else {
                StopReason::Refusal
            });
            truth.cause = Some(Cause::CutOff);
        }
        Fault::Loop => {
            let name = if random.chance(50) {
                "read_file"
            } else {
                "search"
            };
            script[at].calls = vec![(
                name,
                input(random.range(20, 2_000), random.range(500, 4_000), false),
            )];
            script[at].breaks = 0;
            script.truncate(at + 1);
            truth = Truth {
                cause: Some(Cause::Loop),
                tool: Some(name),
                turn: None,
            };
        }
        Fault::BrokenTool => {
            // The agent tries other inputs a few times and then gives up.
            for reply in &mut script[at..turns - 1] {
                reply.calls = vec![("run_tests", input(random.range(500, 5_000), 0, true))];
            }
            while script.len() < at + 5 {
                let mut reply = script[at].clone();
                reply.calls = vec![("run_tests", input(random.range(500, 5_000), 0, true))];
                script.insert(at, reply);
            }
            truth = Truth {
                cause: Some(Cause::ToolKeepsFailing),
                tool: Some("run_tests"),
                turn: None,
            };
        }
        Fault::Denied => {
            approvals.truncate(approvals_before(&script));
            for reply in &mut script[at..] {
                reply.calls.retain(|(name, _)| *name != "write_file");
                if reply.calls.is_empty() {
                    reply.calls.push(("read_file", input(100, 2_000, false)));
                }
            }
            script[at].calls = vec![("write_file", input(50, 40, false))];
            script[turns - 1].calls.clear();
            approvals.push((random.range(2_000, 25_000), false));
            truth.cause = Some(Cause::Denied);
            truth.tool = Some("write_file");
        }
        Fault::SlowTool => {
            script[at].calls = vec![(
                "run_tests",
                input(random.range(30_000, 300_000), 1_000, false),
            )];
            truth.cause = Some(Cause::SlowTool);
            truth.tool = Some("run_tests");
        }
        Fault::SlowApproval => {
            let before = approvals_before(&script);
            approvals.truncate(before);
            script[at].calls = vec![("write_file", input(50, 40, false))];
            approvals.push((random.range(30_000, 300_000), true));
            truth.cause = Some(Cause::SlowApproval);
            truth.tool = Some("write_file");
        }
        Fault::SlowReply | Fault::HiddenRetries => {
            script[at].breaks = 0;
            if fault == Fault::SlowReply {
                script[at].ms = random.range(30_000, 300_000);
                truth.cause = Some(Cause::SlowModel);
            } else {
                script[at].busy = 2;
                truth.cause = Some(Cause::ApiFailed);
            }
        }
        Fault::BigOutput => {
            let early = random.range(0, 2) as usize;
            script[early].calls = vec![(
                "read_file",
                input(100, random.range(20_000, 300_000), false),
            )];
            truth = Truth {
                cause: Some(Cause::BigOutput),
                tool: Some("read_file"),
                turn: Some(early as u32 + 1),
            };
        }
        Fault::CacheLost => {
            for reply in &mut script[at..] {
                reply.cached = false;
            }
            truth.cause = Some(Cause::CacheLost);
        }
        // Nothing in the run looks different: the tool answers in time and without an error.
        Fault::WrongData => truth.cause = Some(Cause::ToolKeepsFailing),
    }
    Plan {
        script,
        approvals,
        killed,
        truth,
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

async fn run(plan: Plan) -> (String, Truth) {
    let turns = plan.script.len();
    let api = Arc::new(Api {
        script: Mutex::new(plan.script),
        turn: Mutex::new(0),
        cached: Mutex::new(0),
    });
    let client = ClientBuilder::new()
        .api_key("none")
        .http_client(Shared(api.clone()))
        .build()
        .unwrap();
    let registry = Registry::new()
        .with(ReadFile)
        .unwrap()
        .with(Search)
        .unwrap()
        .with(RunTests)
        .unwrap()
        .with(WriteFile)
        .unwrap();
    let limits = Limits {
        max_total_tokens: 50_000_000,
        deadline: Duration::from_secs(3600),
        max_tool_output_bytes: 1 << 20,
        ..Limits::default()
    };
    let config = Config {
        limits,
        system: Some("You fix bugs. ".repeat(600)),
        ..Config::default()
    };
    let buffer = Buffer::default();
    let agent = Agent::new(client, registry, config)
        .approver(Person(Mutex::new(plan.approvals.into_iter())))
        .trace(Trace::to_writer(buffer.clone()));
    if plan.killed {
        // Dropping the run is what a killed process looks like in the trace.
        let last_tool = async {
            while *api.turn.lock().unwrap() < turns {
                sleep(Duration::from_millis(500)).await;
            }
            while !String::from_utf8_lossy(&buffer.0.lock().unwrap())
                .lines()
                .last()
                .is_some_and(|line| {
                    line.contains("\"event\":\"tool_started\"")
                        && line.contains(&format!("call_{}_", turns - 1))
                })
            {
                sleep(Duration::from_millis(500)).await;
            }
        };
        tokio::select! {
            _ = agent.run("Fix the bug") => {}
            () = last_tool => {}
        }
    } else {
        // An error of the API is an error here too. The trace has to show it.
        let _ = agent.run("Fix the bug").await;
    }
    let trace = String::from_utf8(buffer.0.lock().unwrap().clone()).unwrap();
    (trace, plan.truth)
}

// ---- The comparison ----

fn right(truth: &Truth, found: Option<(Option<Cause>, Option<&str>, u32)>) -> bool {
    match (truth.cause, found) {
        (None, None) => true,
        (Some(cause), Some((found, tool, turn))) => {
            found.is_none_or(|found| found == cause)
                && truth.tool == tool
                && truth.turn.is_none_or(|t| t == turn)
        }
        _ => false,
    }
}

/// What many people do first: go to the last error, or to the last event if the run has no end. Judged
/// only by the place, not by the cause.
fn last_error(run: &Explained) -> Option<(Option<Cause>, Option<&str>, u32)> {
    if run.stop.is_none() {
        let open = run.calls.iter().find(|call| call.end_ms.is_none());
        let last = run.turns.last().map_or(0, |turn| turn.number);
        return Some(open.map_or((None, None, last), |call| {
            (None, Some(call.name.as_str()), call.turn)
        }));
    }
    let call = run.calls.iter().rev().find(|call| call.is_error)?;
    Some((None, Some(&call.name), call.turn))
}

fn explained(trace: &str, truth: &Truth) -> bool {
    let findings = Explained::read(trace).unwrap().findings();
    right(
        truth,
        findings
            .first()
            .map(|f| (Some(f.cause), f.tool.as_deref(), f.turn)),
    )
}

#[tokio::main(flavor = "current_thread", start_paused = true)]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let first_seed = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["dev", ..] => 0,
        ["test", ..] => 1_000_000,
        ["example", path] => {
            let (trace, _) = run(plan(Fault::SlowApproval, &mut Random(5))).await;
            return std::fs::write(path, trace).expect("can't write the trace");
        }
        _ => panic!("usage: planted_faults <dev|test> [show] | example <trace.jsonl>"),
    };
    let show = args.len() > 1;
    println!(
        "{RUNS} runs for each fault. Share in which the right cause, tool and turn come first.\n"
    );
    println!(
        "{:<26}{:>12}{:>14}{:>14}",
        "", "last error", "older trace", "trace now"
    );
    for (index, (fault, name)) in FAULTS.into_iter().enumerate() {
        let mut score = [0; 3];
        for seed in 0..RUNS {
            let mut random = Random(first_seed + seed + 10_000 * index as u64);
            let (trace, truth) = run(plan(fault, &mut random)).await;
            let read = Explained::read(&trace).unwrap();
            score[0] += u32::from(right(&truth, last_error(&read)));
            // Before this project, failed requests were not recorded.
            let older: Vec<_> = trace
                .lines()
                .filter(|line| !line.contains("\"event\":\"request_failed\""))
                .collect();
            score[1] += u32::from(explained(&older.join("\n"), &truth));
            let good = explained(&trace, &truth);
            score[2] += u32::from(good);
            if show && !good {
                eprintln!(
                    "{name}, seed {seed}: expected {:?} {:?} turn {:?}, found {:?}",
                    truth.cause,
                    truth.tool,
                    truth.turn,
                    read.findings()
                );
            }
        }
        let share = |hits: u32| format!("{:.1}%", 100.0 * f64::from(hits) / RUNS as f64);
        println!(
            "{name:<26}{:>12}{:>14}{:>14}",
            share(score[0]),
            share(score[1]),
            share(score[2])
        );
    }
}
