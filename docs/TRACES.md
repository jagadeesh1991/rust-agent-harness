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
| `approval_decided` | `id`, `name`, `input`, `approver`, `allowed`, `reason` | when a person or policy decided about a call that needs approval |
| `tool_started` | `id`, `name`, `effect`, `input` | after approval, before the tool runs |
| `tool_finished` | `id`, `name`, `is_error`, `output`, `attempts`, `elapsed_ms` | after each call, also for calls that never started |
| `run_finished` | `stop`, `turns`, `usage` | last; missing if the process crashed or the run failed |

A `tool_started` without a `tool_finished` means that the call was in progress when the run ended, so its
outcome is unknown. A replay leaves out `approval_decided`, because it can name a person. `elapsed_ms` includes the wait for approval.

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
