//! Typed tools and the registry that exposes them to the model.

use std::{collections::BTreeMap, time::Duration};

use anthropic::types::messages::{Tool as ApiTool, ToolUseBlock};
use async_trait::async_trait;
use futures::future::BoxFuture;
use schemars::JsonSchema;
use serde::de::DeserializeOwned;

/// What running a tool does to the world. This decides scheduling, approval and retries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    /// Changes nothing. Runs in parallel with adjacent read-only calls, without approval; retryable.
    ReadOnly,
    /// Changes something, but repeating it is harmless. Needs approval, runs alone; retryable.
    Idempotent,
    /// Changes something, and repeating it is not safe. Needs approval, runs alone, never retried.
    SideEffect,
}

impl Effect {
    pub fn needs_approval(self) -> bool {
        self != Self::ReadOnly
    }

    pub fn retryable(self) -> bool {
        self != Self::SideEffect
    }
}

/// A tool failure. The message is sent to the model, so make it something it can act on.
#[derive(Debug, thiserror::Error)]
pub enum ToolError {
    /// Might succeed if repeated. Retried only if the tool's [`Effect`] allows it.
    #[error("{0}")]
    Transient(String),
    #[error("{0}")]
    Failed(String),
}

/// A tool with a typed input. Doc comments on `Input`'s fields become schema descriptions.
#[async_trait]
pub trait Tool: Send + Sync + 'static {
    type Input: DeserializeOwned + JsonSchema + Send;

    const NAME: &'static str;
    const DESCRIPTION: &'static str;
    /// Deliberately has no default: every tool must state its effect.
    const EFFECT: Effect;
    /// Limit for one attempt. The future is dropped when it expires.
    const TIMEOUT: Duration = Duration::from_secs(30);

    async fn call(&self, input: Self::Input) -> Result<String, ToolError>;
}

/// Object-safe form of [`Tool`].
pub(crate) trait ErasedTool: Send + Sync {
    fn effect(&self) -> Effect;
    fn timeout(&self) -> Duration;
    fn definition(&self) -> ApiTool;
    /// Checks the input without running anything.
    fn validate(&self, call: &ToolUseBlock) -> Result<(), String>;
    fn call<'a>(&'a self, call: &'a ToolUseBlock) -> BoxFuture<'a, Result<String, ToolError>>;
}

fn parse<T: DeserializeOwned>(call: &ToolUseBlock) -> Result<T, String> {
    call.parse_input()
        .map_err(|error| format!("Invalid input for {}: {error}", call.name))
}

impl<T: Tool> ErasedTool for T {
    fn effect(&self) -> Effect {
        T::EFFECT
    }

    fn timeout(&self) -> Duration {
        T::TIMEOUT
    }

    fn definition(&self) -> ApiTool {
        // Eager streaming skips server-side input validation; `validate` covers it here.
        ApiTool::for_type::<T::Input>(T::NAME)
            .description(T::DESCRIPTION)
            .eager_input_streaming(true)
    }

    fn validate(&self, call: &ToolUseBlock) -> Result<(), String> {
        parse::<T::Input>(call).map(drop)
    }

    fn call<'a>(&'a self, call: &'a ToolUseBlock) -> BoxFuture<'a, Result<String, ToolError>> {
        Box::pin(async move {
            let input = parse(call).map_err(ToolError::Failed)?;
            Tool::call(self, input).await
        })
    }
}

#[derive(Debug, thiserror::Error)]
#[error("a tool named {0:?} is already registered")]
pub struct DuplicateTool(pub &'static str);

/// The tools an agent can use, in name order so that the prompt prefix stays cacheable.
#[derive(Default)]
pub struct Registry {
    tools: BTreeMap<&'static str, Box<dyn ErasedTool>>,
}

impl Registry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with<T: Tool>(mut self, tool: T) -> Result<Self, DuplicateTool> {
        if self.tools.contains_key(T::NAME) {
            return Err(DuplicateTool(T::NAME));
        }
        self.tools.insert(T::NAME, Box::new(tool));
        Ok(self)
    }

    pub fn names(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.tools.keys().copied()
    }

    pub(crate) fn get(&self, name: &str) -> Option<&dyn ErasedTool> {
        self.tools.get(name).map(|tool| &**tool)
    }

    pub(crate) fn definitions(&self) -> impl Iterator<Item = ApiTool> + '_ {
        self.tools.values().map(|tool| tool.definition())
    }
}
