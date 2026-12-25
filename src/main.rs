//! `ai-harness <dir> <task>`: runs an agent with file tools confined to `<dir>`.

use std::{
    error::Error,
    process::ExitCode,
    time::{SystemTime, UNIX_EPOCH},
};

use ai_harness::{
    Agent, Config, Registry, StdinApprover, Stop, Trace,
    tools::{ListDir, ReadFile, Root, WriteFile},
};
use anthropic::Client;

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [dir, task] = args.as_slice() else {
        eprintln!("usage: ai-harness <dir> <task>");
        return ExitCode::from(2);
    };
    match run(dir, task).await {
        Ok(Stop::Completed) => ExitCode::SUCCESS,
        Ok(stop) => {
            eprintln!("stopped early: {stop:?}");
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn run(dir: &str, task: &str) -> Result<Stop, Box<dyn Error>> {
    let root = Root::new(dir)?;
    let registry = Registry::new()
        .with(ListDir(root.clone()))?
        .with(ReadFile(root.clone()))?
        .with(WriteFile(root))?;
    let client = Client::from_env()?;
    let started = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
    let trace_path = format!("trace-{started}.jsonl");
    let agent = Agent::new(client, registry, Config::default())
        .approver(StdinApprover)
        .trace(Trace::create(&trace_path)?);

    let outcome = agent.run(task).await?;
    println!("{}", outcome.text);
    eprintln!(
        "\n{} turns, {} tokens, trace in {trace_path}",
        outcome.turns,
        outcome.usage.total()
    );
    if let Some(head) = &outcome.trace_head {
        eprintln!(
            "To prove later that the trace is unchanged, keep this line, for example in a commit:"
        );
        eprintln!("Agent-Run: {head}");
    }
    Ok(outcome.stop)
}
