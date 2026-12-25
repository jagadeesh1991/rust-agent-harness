//! `verify-trace <trace.jsonl> [head]`: exits with 1 if the trace was changed.

use std::{fs, process::ExitCode};

use ai_harness::audit::{Intact, verify};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (path, head) = match args.as_slice() {
        [path] => (path, None),
        [path, head] => (path, Some(head.as_str())),
        _ => {
            eprintln!("usage: verify-trace <trace.jsonl> [head]");
            return ExitCode::from(2);
        }
    };
    let trace = match fs::read_to_string(path) {
        Ok(trace) => trace,
        Err(error) => {
            eprintln!("error: can't read {path}: {error}");
            return ExitCode::from(2);
        }
    };
    match verify(&trace, head) {
        Ok(Intact {
            lines,
            head: found,
            finished,
        }) => {
            println!("intact: {lines} lines, head {found}");
            if !finished {
                println!("warning: the run has no end, so lines may be missing");
            }
            if head.is_none() {
                println!(
                    "warning: without the head from the run, a trace that was written again as a whole \
                     also passes"
                );
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            println!("CHANGED: {error}");
            ExitCode::FAILURE
        }
    }
}
