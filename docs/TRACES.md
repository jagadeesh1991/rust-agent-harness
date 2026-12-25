# Traces and replays

| | Trace | Replay |
|---|---|---|
| File | JSONL, one event per line | One JSON document |
| Content | Everything, thinking blocks included | Selected fields, redacted |
| Audience | You | Anyone |
| Written by | `Trace` during a run | `publish-trace` afterwards |

## Publish a run

```sh
cargo run --bin publish-trace -- trace-123.jsonl replay.json "Title of the run" "Acme Corp"
```

Arguments after the title are extra texts to remove, such as a customer's name. **Then read
`replay.json`.** Redaction finds known patterns, and an unusual secret is not a known pattern.

It removes:

- API keys and tokens in the formats of Anthropic, GitHub, AWS, Google and Slack, JWTs, private keys
- passwords in URLs, `Bearer` and `Basic` credentials
- values assigned to names such as `api_key`, `token` or `password`
- email addresses
- absolute paths that can reveal a user name or a machine's layout

It never copies thinking blocks, signatures or message ids.

## Explain a run

```sh
cargo run --bin explain-trace -- trace-123.jsonl [--otlp spans.json]
```

It shows time and cost for each turn, where the time went, and the likely cause if something went wrong. This run had
one planted fault ([complete output](../results/explain-example.txt)):

```text
turn   seconds     input    cached      cost  calls
   1      15.7      2458         0   $0.0280  search, read_file, read_file
   2      10.8      6768      2455   $0.0328  run_tests
   3       7.6      7773      6765   $0.0140  write_file
   4      11.5      7848      7770   $0.0134  read_file
   …
  14      12.0     32543     31661   $0.0227  read_file, search, search
  15       2.6     37664     32540   $0.0347  

352.6 s: model 134.6, tools 41.2, waiting for approval 176.7, failed requests 0.0, other 0.0
Cost: $0.3727
End: completed

SlowApproval, turn 3: `write_file` waited 176 s for approval
```

With `--otlp` it also writes the run for tools that read OpenTelemetry, with the standard names for generative AI. That
file has names, times and token counts, but no prompts, inputs or outputs. It was checked against the official schema, but
not yet loaded into a tracing tool.

### Does it find the cause?

The engine ran 2,800 times in virtual time, with a simulated model and simulated tools. Each kind of run had harmless trouble,
and most had one planted fault. A result counts only if the right cause, tool and turn come first:

| Planted fault | Reading the last error | Trace before this change | `explain-trace` |
|---|---|---|---|
| None (it must stay silent) | 9.5% | 99.5% | 100.0% |
| API refuses requests | 0.0% | 0.0% | 100.0% |
| Process killed in a tool | 100.0% | 100.0% | 100.0% |
| Reply cut off | 0.0% | 100.0% | 100.0% |
| Same call in a loop | 18.5% | 100.0% | 100.0% |
| Tool always fails | 100.0% | 100.0% | 100.0% |
| Approval denied | 59.0% | 100.0% | 100.0% |
| Slow tool | 0.0% | 96.5% | 96.5% |
| Slow approval | 0.0% | 89.0% | 89.0% |
| Slow reply | 0.0% | 93.5% | 94.0% |
| Huge tool output | 0.0% | 94.0% | 94.0% |
| Cache not reused | 0.0% | 100.0% | 100.0% |
| **API busy, SDK repeats** | 0.0% | 0.0% | **0.0%** |
| **Tool returns wrong data** | 0.0% | 0.0% | **0.0%** |

- **Record what failed, not only what worked.** Before, a refused request left no line in the trace, so it looked like a crash.
- **Two faults stay invisible.** Repeats inside the SDK look like a slow reply: the right turn, but the wrong cause. Wrong
  data without an error looks like a good run. Only a check of the result can find that.
- **The misses among slow steps are the small ones.** Faults start just above normal, at 30 seconds or 5,000 tokens.
- **Read the numbers with care.** I planted the faults and wrote the rules, so this shows that the rules survive noise, not
  that they know every fault. A loop with slightly different calls, for example, is not recognized.

Repeat it with `cargo run --release --example planted_faults -- test`. All numbers, also for the development runs:
[`results/planted-faults.txt`](../results/planted-faults.txt).

## Check that a trace is unchanged

```sh
cargo run --bin verify-trace -- trace-123.jsonl <head>
```

Each line holds the SHA-256 hash of the line before it, in `prev`. The hash of the last line is the *head*. A run prints
it as `Agent-Run: <head>`. Keep that line somewhere else, for example at the end of the commit message with the agent's
work, next to `Reviewed-by:`. The program exits with 0 if the trace is intact, 1 if it was changed, and 2 if it can't be read.

| Change | Without the head | With the head |
|---|---|---|
| A line was edited, moved or deleted in the middle | Found | Found |
| The last line was edited, or lines are missing at the end | A missing end is only a warning; an edit isn't found | Found |
| The whole file was written again with a new chain | Not found | Found |

**What it doesn't prove:** that the trace was true when it was written. A changed harness can log anything. And the head is
only as safe as the place where you keep it: someone who can rewrite the Git history can replace it too.

## Trace format, version 1

Every line has `ts_ms` (Unix time in milliseconds), `prev` (see above) and `event`.

| Event | Fields | Written |
|---|---|---|
| `run_started` | `version`, `model`, `task`, `tools` | first |
| `model_reply` | `turn`, `message` (the API's reply) | after each reply |
| `request_failed` | `turn`, `error`, `will_retry` | when a request fails or its reply breaks off; repeats inside the SDK are not recorded |
| `approval_decided` | `id`, `name`, `input`, `approver`, `allowed`, `reason` | when a person or policy decided about a call that needs approval |
| `tool_started` | `id`, `name`, `effect`, `input` | after approval, before the tool runs |
| `tool_finished` | `id`, `name`, `is_error`, `output`, `attempts`, `elapsed_ms` | after each call, also for calls that never started |
| `run_finished` | `stop`, `turns`, `usage` | last; missing if the process crashed or the run failed |

A `tool_started` without a `tool_finished` means that the call was in progress when the run ended, so its
outcome is unknown. A trace without `run_finished` whose last `request_failed` has `will_retry: false` ended because of the API. A replay leaves out
`approval_decided`, because it can name a person, and `request_failed`, because errors can name internal systems. `elapsed_ms` includes the wait for approval.

## Replay format, version 1

| Field | Meaning |
|---|---|
| `format`, `version` | `"ai-harness-replay"`, `1` |
| `title`, `model`, `task`, `tools` | About the run |
| `scripted` | `true` if the model's replies were written by hand |
| `steps` | `reply` steps (`turn`, `text`, `calls`, `usage`) and `tool` steps (`call_id`, `name`, `effect`, `is_error`, `output`, `attempts`, `elapsed_ms`), each with `at_ms` since the start |
| `stop` | Why the run ended, or `null` if the trace has no end |
| `usage` | Tokens for the run; zero in scripted runs |
| `redactions` | How many removals were made |

In a `tool` step, `effect: null` means that the call never started: it was denied, invalid or unknown.

The version goes up when a field changes meaning or disappears. New fields don't change it.
