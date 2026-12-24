# ai-harness

A small single-agent harness in Rust on the Claude Messages API, using the official
[`anthropic`](https://crates.io/crates/anthropic) crate.

```sh
ant auth login   # or set ANTHROPIC_API_KEY, ant CLI: https://platform.claude.com/docs/en/cli-sdks-libraries/cli/quickstart
cargo run -- ./some-dir "Summarize the notes in this directory into SUMMARY.md"
```

The CLI gives the model `list_dir`, `read_file` and `write_file`, confined to that directory. It asks
before each write and logs the run to `trace-<ms>.jsonl` in the current directory. It exits with 0
only if the model finished.

## Adding a tool

```rust
#[derive(serde::Deserialize, schemars::JsonSchema)]
struct WeatherInput {
    /// A city, such as Paris
    city: String,
}

struct Weather;

#[async_trait::async_trait]
impl Tool for Weather {
    type Input = WeatherInput;
    const NAME: &'static str = "get_weather";
    const DESCRIPTION: &'static str = "Get the current weather in a city.";
    const EFFECT: Effect = Effect::ReadOnly;

    async fn call(&self, input: WeatherInput) -> Result<String, ToolError> {
        Ok(format!("Sunny in {}", input.city))
    }
}

let agent = Agent::new(Client::from_env()?, Registry::new().with(Weather)?, Config::default());
let outcome = agent.run("What's the weather in Paris?").await?;
```

A tool's `EFFECT` decides how it runs:

| Effect | Approval | Scheduling | Retried on `ToolError::Transient` |
|---|---|---|---|
| `ReadOnly` | no | parallel with adjacent read-only calls | yes |
| `Idempotent` | yes | alone, in the model's order | yes |
| `SideEffect` | yes | alone, in the model's order | never |

Without an `Approver`, every call that needs approval is denied.

## Behavior

- **Limits:** turns, total tokens, wall-clock time and tool output size (`Limits`). Reaching one is
  a normal `Outcome` with a `Stop` reason, not an error.
- **Tool failures:** unknown tools, bad input, denials, timeouts, errors and panics all go back to the
  model as error results.
- **Incomplete replies:** tools run only when the stop reason is `tool_use`, never after
  `max_tokens`, `refusal` or similar.
- **Traces:** JSONL with every model reply and tool call. They contain full file contents and prompts,
  so treat them as sensitive.

## Not included

Sub-agents, multi-turn chat, compaction for very long runs, fallback to another model after a refusal,
and OS-level sandboxing. The file tools' path check guards against mistakes, not against hostile
processes on the same machine.

The default model, `claude-opus-5-6`, requires 30-day data retention. Under zero data retention, set
`Config::model` to `claude-opus-5-5`.
