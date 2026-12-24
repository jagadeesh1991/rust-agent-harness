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

## Trace format, version 1

Every line has `ts_ms` (Unix time in milliseconds) and `event`.

| Event | Fields | Written |
|---|---|---|
| `run_started` | `version`, `model`, `task`, `tools` | first |
| `model_reply` | `turn`, `message` (the API's reply) | after each reply |
| `tool_started` | `id`, `name`, `effect`, `input` | after approval, before the tool runs |
| `tool_finished` | `id`, `name`, `is_error`, `output`, `attempts`, `elapsed_ms` | after each call, also for calls that never started |
| `run_finished` | `stop`, `turns`, `usage` | last; missing if the process crashed or the run failed |

A `tool_started` without a `tool_finished` means that the call was in progress when the run ended, so its
outcome is unknown. `elapsed_ms` includes the wait for approval.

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
