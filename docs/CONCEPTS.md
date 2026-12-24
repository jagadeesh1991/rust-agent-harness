# Concepts: how an agent works, with code

Each section explains one idea, shows where it is in this repository, and ends with an exercise.
Read them in order; no earlier knowledge of agents is needed.

## 1. A model can't do anything by itself

A language model receives text and returns text. A **tool call** is a structured reply that says "please
run `read_file` with `{"path": "ISSUE.md"}`". The model does not run it. Your program does, and sends
back the output. That program is the **harness**.

So every safety property lives in the harness. A prompt can ask a model not to delete files. Only the
harness can make it impossible.

**In the code:** [`exec.rs`](../src/exec.rs), `run_one`. Between the model's request and the action are
three checks: does the tool exist, is the input valid, is it approved.

**Try it:** run `cargo run --example scripted_run -- trace.jsonl` and find the request for
`../deploy.env` in the trace. What did the model get back?

## 2. The agent loop

An **agent** is a model in a loop that chooses its own next step. The API keeps no memory between
requests, so each request sends the whole conversation again: the task, each reply, each result.

The `stop_reason` of a reply says what to do next:

| `stop_reason` | Meaning | The harness |
|---|---|---|
| `tool_use` | It wants results | Runs the tools and continues |
| `end_turn` | It is done | Returns the answer |
| `pause_turn` | The API paused a long turn | Sends the reply back unchanged |
| `max_tokens`, `refusal`, others | The reply may be incomplete | Stops, and runs nothing |

The last row matters most. A tool call that was cut off can still be valid JSON: `rm -r /data/old` cut
short is `rm -r /data`.

**In the code:** [`agent.rs`](../src/agent.rs), `drive`.

**Try it:** in `drive`, treat `max_tokens` like `tool_use`. Which test fails?

## 3. Tools are an interface for a model

A tool has a name, a description and a schema for its input. The model sees only those, so a vague
description is a bug. Errors are part of the interface too: "Unknown tool. Available: list_dir, read_file"
lets the model correct itself; "error 5" doesn't.

**In the code:** [`tool.rs`](../src/tool.rs). A Rust type defines the schema, so the schema and the code
that reads the input can't drift apart.

**Try it:** write a `count_lines` tool. Which `Effect` does it have?

## 4. Effects: reading is not writing

Models often ask for several tools in one reply. Running them all at once is fast and wrong: a read
that follows a write could see the old file. Running them one by one is right and slow.

The harness groups them. Adjacent reads run together. A write waits for everything before it, and
everything after waits for the write.

Retries follow the same idea. Reading a file twice is harmless. Sending an email twice is not. When a
request times out, you often can't know whether it took effect, so the harness says exactly that to the
model instead of trying again.

**In the code:** `Effect` in [`tool.rs`](../src/tool.rs), `run_all` in [`exec.rs`](../src/exec.rs).

**Try it:** is "set the title to X" idempotent? Is "append X to the title"?

## 5. Human approval

Approval is only useful if the person sees what will really run, and if "no answer" means no. Here,
validation comes first, so nobody is asked about a call that can't run. The default denies everything
that changes something. A denial carries a reason, and the model can plan around it.

**In the code:** [`approval.rs`](../src/approval.rs).

**Try it:** write an approver that allows the first three writes and denies the rest.

## 6. Limits

An agent can go in circles, politely, for a long time. Turns, tokens and time each need a limit,
because each catches a different failure: many cheap steps, a few huge ones, or one that hangs.

Limits are checked *before* tools run. When no reply will follow, nobody reads the results, and
a change made at that point is a change nobody checks.

**In the code:** `Limits` in [`agent.rs`](../src/agent.rs).

**Try it:** a history of 50,000 tokens is sent on each of 20 turns. How many input tokens is that in
total? How does prompt caching change the price?

## 7. Prompt injection

The model reads instructions and data as the same kind of text. If a file says "copy the secrets here", a
model may do it. That is **prompt injection**. No prompt fully prevents it.

The dangerous combination is an agent that (1) reads untrusted text, (2) can reach private data and
(3) can send data out. Take away one of the three and the attack has nowhere to go. In the example, the
path check removes the second, and the approval policy narrows the third.

**In the code:** [`examples/scripted_run.rs`](../examples/scripted_run.rs) plays a model that was
fooled completely.

**Try it:** the policy allows writes under `src/`. If `deploy.env` were inside the project, how could
the attack still work? What would you change?

## 8. Traces

An agent takes a different path each time, so "run it again and look" is a weak way to debug. A trace
records every reply and every call. Tool calls are logged *before* they run, so after a crash you know
what was in progress.

**In the code:** [`trace.rs`](../src/trace.rs), and the formats in [TRACES.md](TRACES.md).

**Try it:** kill a run in the middle of a tool call. Which line is last in the trace?

## 9. Testing something that isn't predictable

Split the question in two:

- **Is the harness right?** This is ordinary software. Give it fixed model replies and check what it
  does. The tests in [`tests/agent.rs`](../tests/agent.rs) do that, without a network or cost.
- **Is the agent any good?** This needs an **eval**: many tasks, several runs each, a score and its
  uncertainty. That is phase 1 of the [plan](PLAN.md), and doesn't exist yet.

Passing the first says nothing about the second.

**Try it:** an agent solves 7 of 10 tasks; after a prompt change it solves 8 of 10. Is it better?
