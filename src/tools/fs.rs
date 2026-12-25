//! File tools confined to one directory.

use std::{
    io,
    path::{Component, Path, PathBuf},
    sync::Arc,
};

use async_trait::async_trait;
use schemars::JsonSchema;
use serde::Deserialize;
use tokio::fs;

use crate::{Effect, Tool, ToolError};

/// The directory the file tools can reach.
///
/// Paths that lead outside, also through symlinks, are refused. This guards against a model's
/// mistakes; it is not a sandbox, since another process can swap a path between check and use.
#[derive(Clone)]
pub struct Root(Arc<PathBuf>);

impl Root {
    pub fn new(dir: impl AsRef<Path>) -> io::Result<Self> {
        let dir = dir.as_ref().canonicalize()?;
        if !dir.is_dir() {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        Ok(Self(Arc::new(dir)))
    }

    async fn existing(&self, path: &str) -> Result<PathBuf, ToolError> {
        let real = fs::canonicalize(self.0.join(path))
            .await
            .map_err(|e| failed(path, e))?;
        if real.starts_with(&*self.0) {
            Ok(real)
        } else {
            Err(ToolError::Failed(format!(
                "{path}: outside the working directory"
            )))
        }
    }

    /// Resolves a path to write. The file may be new, but its directory must exist.
    async fn writable(&self, path: &str) -> Result<PathBuf, ToolError> {
        // `symlink_metadata` also sees a dangling symlink, which `existing` then refuses.
        if fs::symlink_metadata(self.0.join(path)).await.is_ok() {
            return self.existing(path).await;
        }
        let relative = Path::new(path);
        let Some(Component::Normal(name)) = relative.components().next_back() else {
            return Err(ToolError::Failed(format!("{path}: not a file path")));
        };
        let parent = relative.parent().and_then(Path::to_str).unwrap_or("");
        Ok(self.existing(parent).await?.join(name))
    }
}

fn failed(path: &str, error: io::Error) -> ToolError {
    ToolError::Failed(format!("{path}: {error}"))
}

#[derive(Deserialize, JsonSchema)]
pub struct PathInput {
    /// Path relative to the working directory, such as src/main.rs. Use . for the directory itself.
    pub path: String,
}

#[derive(Deserialize, JsonSchema)]
pub struct WriteInput {
    /// Path relative to the working directory. Its parent directory must exist.
    pub path: String,
    /// The complete new contents of the file.
    pub contents: String,
}

pub struct ReadFile(pub Root);

#[async_trait]
impl Tool for ReadFile {
    type Input = PathInput;
    const NAME: &'static str = "read_file";
    const DESCRIPTION: &'static str = "Read a UTF-8 text file in the working directory.";
    const EFFECT: Effect = Effect::ReadOnly;

    async fn call(&self, input: PathInput) -> Result<String, ToolError> {
        let path = self.0.existing(&input.path).await?;
        fs::read_to_string(path)
            .await
            .map_err(|e| failed(&input.path, e))
    }
}

pub struct ListDir(pub Root);

#[async_trait]
impl Tool for ListDir {
    type Input = PathInput;
    const NAME: &'static str = "list_dir";
    const DESCRIPTION: &'static str = "List the entries of one directory in the working directory, not recursively. Directories end with a slash.";
    const EFFECT: Effect = Effect::ReadOnly;

    async fn call(&self, input: PathInput) -> Result<String, ToolError> {
        let fail = |e| failed(&input.path, e);
        let path = self.0.existing(&input.path).await?;
        let mut entries = fs::read_dir(path).await.map_err(fail)?;
        let mut names = Vec::new();
        while let Some(entry) = entries.next_entry().await.map_err(fail)? {
            let mut name = entry.file_name().to_string_lossy().into_owned();
            if entry.file_type().await.map_err(fail)?.is_dir() {
                name.push('/');
            }
            names.push(name);
        }
        names.sort();
        Ok(if names.is_empty() {
            "(empty directory)".into()
        } else {
            names.join("\n")
        })
    }
}

pub struct WriteFile(pub Root);

#[async_trait]
impl Tool for WriteFile {
    type Input = WriteInput;
    const NAME: &'static str = "write_file";
    const DESCRIPTION: &'static str = "Create a text file in the working directory, or replace all of its contents. Read an existing file before you replace it.";
    const EFFECT: Effect = Effect::Idempotent;

    async fn call(&self, input: WriteInput) -> Result<String, ToolError> {
        let path = self.0.writable(&input.path).await?;
        fs::write(path, &input.contents)
            .await
            .map_err(|e| failed(&input.path, e))?;
        Ok(format!(
            "Wrote {} bytes to {}",
            input.contents.len(),
            input.path
        ))
    }
}
