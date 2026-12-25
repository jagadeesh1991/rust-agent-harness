//! Checks that a trace was not changed after the run.
//!
//! Each line of a trace holds the SHA-256 hash of the line before it, in `prev`. Changing, deleting,
//! adding or moving a line breaks the chain at the next line.
//!
//! The chain alone has a gap: nothing comes after the last line, and someone who can write the file can
//! make the whole chain again. The hash of the last line, the *head*, closes it if it is kept where that
//! person can't change it. See [`crate::Trace::head`].

use serde::Deserialize;
use sha2::{Digest, Sha256};

/// `prev` of the first line.
pub const START: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// Hash of a line, without its line break.
pub(crate) fn hash(line: &str) -> String {
    let digest = Sha256::digest(line);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A trace whose chain is intact.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Intact {
    pub lines: usize,
    pub head: String,
    /// `false` if the trace doesn't end with the end of a run: the process stopped early, or lines
    /// are missing.
    pub finished: bool,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum AuditError {
    #[error("the trace is empty")]
    Empty,
    #[error("line {0} is not a complete trace line")]
    Unreadable(usize),
    #[error("line {0} does not follow from the line before it")]
    Broken(usize),
    #[error(
        "the trace ends with {found}, but {expected} was expected: it was cut or written again"
    )]
    WrongHead { expected: String, found: String },
}

/// Checks the chain and, if `head` is given, that the trace ends with it.
pub fn verify(trace: &str, head: Option<&str>) -> Result<Intact, AuditError> {
    #[derive(Deserialize)]
    struct Line {
        prev: String,
        event: String,
    }
    let mut intact = Intact {
        lines: 0,
        head: START.into(),
        finished: false,
    };
    for text in trace.split_inclusive('\n') {
        intact.lines += 1;
        let text = text
            .strip_suffix('\n')
            .ok_or(AuditError::Unreadable(intact.lines))?;
        let line: Line =
            serde_json::from_str(text).map_err(|_| AuditError::Unreadable(intact.lines))?;
        if line.prev != intact.head {
            return Err(AuditError::Broken(intact.lines));
        }
        intact.head = hash(text);
        intact.finished = line.event == "run_finished";
    }
    if intact.lines == 0 {
        return Err(AuditError::Empty);
    }
    match head {
        Some(expected) if expected != intact.head => Err(AuditError::WrongHead {
            expected: expected.into(),
            found: intact.head,
        }),
        _ => Ok(intact),
    }
}
