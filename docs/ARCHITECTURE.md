# Architecture

## Parts

| Module | Responsibility | Knows about |
|---|---|---|
| [`agent.rs`](../src/agent.rs) | The loop, limits, requests to the API | everything below |
| [`exec.rs`](../src/exec.rs) | Runs the calls of one reply: order, approval, retries, timeouts | tools, approval, trace |
| [`tool.rs`](../src/tool.rs) | The `Tool` trait, effects, the registry | nothing else |
| [`approval.rs`](../src/approval.rs) | The `Approver` trait: deny all, or ask on the terminal | effects |
| [`trace.rs`](../src/trace.rs) | Appends events as JSONL | event types |
| [`audit.rs`](../src/audit.rs) | Checks the chain of hashes in a trace | the hash and `prev` |
| [`replay.rs`](../src/replay.rs) | Turns a trace into a redacted file for publishing | the trace format |
| [`explain.rs`](../src/explain.rs) | Says where time and money went, and why a run went wrong | the trace format |
| [`tools/`](../src/tools) | File tools confined to one directory | `Tool` |

The [`anthropic`](https://crates.io/crates/anthropic) crate handles HTTP, credentials, streaming and the
mock used in tests.

## One turn

1. Send the whole conversation, and wait for the complete reply.
2. Add its usage to the total and write it to the trace.
3. Look at the stop reason. Anything except `tool_use` and `pause_turn` ends the run.
4. Check the token and turn limits. If one is reached, stop here, before any tool runs.
5. Split the calls into groups: adjacent read-only calls form one group, every other call is its own.
6. Run the groups in order. For each call: look up the tool, validate the input, ask for approval if
   needed, write `tool_started`, run it, write `tool_finished`.
7. Append the reply and one message with all results, in the order of the calls.

The history is only ever appended to. That keeps the prompt cache valid, and the API requires the
model's thinking blocks to come back unchanged.

## Guarantees

| Guarantee | Test |
|---|---|
| Every call in a `tool_use` reply gets exactly one result, in order, unless the run ends first | `read_only_calls_run_in_parallel`, `failures_go_back_to_the_model` |
| No tool runs from a reply that did not end with `tool_use` | `never_runs_tools_from_a_reply_that_was_cut_off` |
| No tool runs once the turn or token limit is reached | `turn_limit_…`, `token_limit_…` |
| Without an approver, nothing that changes something runs | `changes_are_denied_by_default` |
| A `SideEffect` tool starts at most once per call | `only_repeatable_tools_are_retried` |
| A read after a write, in the same reply, sees the write | `a_read_after_a_write_sees_the_write` |
| A tool that panics does not end the run | `failures_go_back_to_the_model` |

## When something fails

| Failure | What happens |
|---|---|
| A request fails to start (429, 5xx, connection) | The SDK retries it |
| The reply breaks off in the middle | The harness repeats the request, up to 3 attempts in all. Safe, because no tool has run yet |
| The API rejects the request (4xx) | The run ends with `HarnessError` |
| A tool fails for good | Error result; the model decides |
| A tool fails with `Transient` | Up to 3 attempts, for `ReadOnly` and `Idempotent` tools only |
| A tool times out | Error result. For tools that change something it says that the outcome is unknown |
| The deadline passes | The running tool is dropped; the outcome is `Stop::Deadline` |
| The trace can't be written | The run ends with an error: no unrecorded actions |

**Dropping is not undoing.** When a timeout or the deadline drops a tool, work it handed to the operating
system can still finish. A file write is one example.

## Token accounting

`TokenUsage::total` adds input, cache writes, cache reads and output of every request. The history is
sent again each turn, so it is counted again each turn. This measures how much the model processed, not
the price: cached tokens cost much less. The check comes after each reply, so the last one can go over.

## Where it will grow

The [plan](PLAN.md) adds sub-agents (a tool that starts another `Agent` with its own limits), MCP servers
as a source of tools, checkpoints, and a sandboxed shell. The code has no hooks for these yet, on
purpose.
