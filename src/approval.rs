//! The gate in front of every tool that is not read-only.

use async_trait::async_trait;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, BufReader};

use crate::Effect;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    Allow,
    /// The reason is sent to the model.
    Deny(String),
}

#[async_trait]
pub trait Approver: Send + Sync {
    /// Called with input that already passed validation. Counts against the run's deadline.
    async fn decide(&self, tool: &str, effect: Effect, input: &Value) -> Decision;
}

/// The default: only read-only tools can run.
pub struct DenyAll;

#[async_trait]
impl Approver for DenyAll {
    async fn decide(&self, _: &str, _: Effect, _: &Value) -> Decision {
        Decision::Deny("This run does not allow tools that make changes".into())
    }
}

/// Asks on the terminal. Anything but `y` or `yes`, including end of input, is a denial.
pub struct StdinApprover;

#[async_trait]
impl Approver for StdinApprover {
    async fn decide(&self, tool: &str, effect: Effect, input: &Value) -> Decision {
        // JSON escaping keeps control characters in the input from reaching the terminal.
        eprintln!("\n{tool} ({effect:?}) wants to run with:\n{input:#}\nAllow? [y/N] ");
        let mut line = String::new();
        match BufReader::new(tokio::io::stdin())
            .read_line(&mut line)
            .await
        {
            Ok(_) if matches!(line.trim().to_lowercase().as_str(), "y" | "yes") => Decision::Allow,
            _ => Decision::Deny("The user declined this call".into()),
        }
    }
}
