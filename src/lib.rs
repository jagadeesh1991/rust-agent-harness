//! A small single-agent harness on the Claude Messages API.
//!
//! [`Agent::run`] calls the model, executes the tools it asks for, returns the results and repeats
//! until the model finishes or a [`Limits`] value is reached.

mod agent;
mod approval;
pub mod audit;
mod exec;
pub mod explain;
pub mod replay;
mod tool;
pub mod tools;
mod trace;

pub use agent::{Agent, Config, HarnessError, Limits, Outcome, Stop, TokenUsage};
pub use approval::{Approver, Decision, DenyAll, StdinApprover};
pub use tool::{DuplicateTool, Effect, Registry, Tool, ToolError};
pub use trace::{Event, TRACE_VERSION, Trace};
