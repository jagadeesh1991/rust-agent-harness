//! `publish-trace <trace.jsonl> <replay.json> <title> [text to remove]...`

use std::{error::Error, fs, process::ExitCode};

use ai_harness::replay::{Redactor, Replay};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [trace, out, title, literals @ ..] = args.as_slice() else {
        eprintln!("usage: publish-trace <trace.jsonl> <replay.json> <title> [text to remove]...");
        return ExitCode::from(2);
    };
    match publish(trace, out, title, literals) {
        Ok(replay) => {
            eprintln!(
                "{} steps, {} redactions. Read {out} before you publish it: redaction only finds \
                 known patterns.",
                replay.steps.len(),
                replay.redactions
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn publish(
    trace: &str,
    out: &str,
    title: &str,
    literals: &[String],
) -> Result<Replay, Box<dyn Error>> {
    let mut redactor = Redactor::new(literals.iter().cloned());
    let replay = Replay::from_trace(&fs::read_to_string(trace)?, title, &mut redactor)?;
    fs::write(out, serde_json::to_string_pretty(&replay)? + "\n")?;
    Ok(replay)
}
