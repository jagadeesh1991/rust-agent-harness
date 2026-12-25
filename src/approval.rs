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
    /// Who decides, for the trace: a person or a named, versioned policy.
    fn name(&self) -> String;

    /// Called with input that already passed validation. Counts against the run's deadline.
    async fn decide(&self, tool: &str, effect: Effect, input: &Value) -> Decision;
}

/// The default: only read-only tools can run.
pub struct DenyAll;

#[async_trait]
impl Approver for DenyAll {
    fn name(&self) -> String {
        "deny-all".into()
    }

    async fn decide(&self, _: &str, _: Effect, _: &Value) -> Decision {
        Decision::Deny("This run does not allow tools that make changes".into())
    }
}

/// Asks on the terminal. Anything but `y` or `yes`, including end of input, is a denial.
pub struct StdinApprover;

#[async_trait]
impl Approver for StdinApprover {
    /// The name comes from the environment, which the user controls. It is a note, not a proof.
    fn name(&self) -> String {
        let user = std::env::var("USER").unwrap_or_else(|_| "unknown".into());
        format!("terminal user {user}")
    }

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
