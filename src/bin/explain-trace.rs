//! `explain-trace <trace.jsonl> [--otlp <out.json>]`: where time and money went, and what went wrong.

use std::{error::Error, fs, process::ExitCode};

use ai_harness::explain::Explained;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (trace, otlp) = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [trace] => (trace, None),
        [trace, "--otlp", out] => (trace, Some(out)),
        _ => {
            eprintln!("usage: explain-trace <trace.jsonl> [--otlp <out.json>]");
            return ExitCode::from(2);
        }
    };
    match explain(trace, otlp) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn explain(trace: &str, otlp: Option<&str>) -> Result<(), Box<dyn Error>> {
    let run = Explained::read(&fs::read_to_string(trace)?)?;
    let seconds = |ms: u64| ms as f64 / 1000.0;
    let dollars =
        |cost: Option<u64>| cost.map_or("-".into(), |cost| format!("${:.4}", cost as f64 / 1e9));

    println!(
        "{:>4} {:>9} {:>9} {:>9} {:>9}  calls",
        "turn", "seconds", "input", "cached", "cost"
    );
    for turn in &run.turns {
        let calls = run.calls.iter().filter(|call| call.turn == turn.number);
        let calls: Vec<_> = calls
            .map(|call| {
                format!(
                    "{}{}",
                    call.name,
                    if call.is_error { " (error)" } else { "" }
                )
            })
            .collect();
        println!(
            "{:>4} {:>9.1} {:>9} {:>9} {:>9}  {}",
            turn.number,
            seconds(turn.end_ms - turn.start_ms),
            turn.usage.prompt(),
            turn.usage.cache_read,
            dollars(turn.cost),
            calls.join(", ")
        );
    }
    let times = run.times();
    println!(
        "\n{:.1} s: model {:.1}, tools {:.1}, waiting for approval {:.1}, failed requests {:.1}, other {:.1}",
        seconds(run.end_ms - run.start_ms),
        seconds(times.model_ms),
        seconds(times.tools_ms),
        seconds(times.approval_ms),
        seconds(times.failed_requests_ms),
        seconds(times.other_ms)
    );
    println!("Cost: {}", dollars(run.cost()));
    println!(
        "End: {}\n",
        run.stop
            .as_ref()
            .map_or("none, the trace stops", |stop| &stop.kind)
    );
    let findings = run.findings();
    if findings.is_empty() {
        println!("Nothing stands out. That doesn't mean that the answer is right.");
    }
    for finding in findings {
        println!(
            "{:?}, turn {}: {}",
            finding.cause, finding.turn, finding.detail
        );
    }
    if let Some(out) = otlp {
        fs::write(out, serde_json::to_string_pretty(&run.otlp())? + "\n")?;
    }
    Ok(())
}
