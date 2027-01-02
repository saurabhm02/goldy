use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    runtime::{ToolAuthorizationRequest, ToolPolicy},
    tools::{
        Tool,
        fs_policy::{ApprovedRoots, FileToolError},
    },
};

const DEFAULT_MAX_BYTES: u64 = 64 * 1024;

const HARD_MAX_BYTES: u64 = 256 * 1024;

#[derive(Debug, Deserialize)]
pub struct ReadFileArgs {
    pub path: String,
    pub max_bytes: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct ReadFileOutptut {
    pub path: String,
    pub content: String,
    pub size_bytes: u64,
}

pub struct ReadFileTool {
    pub roots: ApprovedRoots,
}

impl ReadFileTool {
    pub fn new(roots: ApprovedRoots) -> Self {
        Self { roots }
    }
}

#[async_trait]
impl Tool for ReadFileTool {
    type Args = ReadFileArgs;
    type Output = ReadFileOutptut;
    type Error = FileToolError;

    fn name(&self) -> &'static str {
        "read_file"
    }

    fn description(&self) -> &'static str {
        "Read a UTF-8 text file inside an approved directory. Large files are rejected."
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "Path of the text file",
                },
                "max_bytes": {
                    "type": "integer",
                    "description": "Maximum allowed file size in bytes"
                }
            },
            "required": ["path"],
            "additionalProperties": false
        })
    }

    fn policy(&self) -> ToolPolicy {
        ToolPolicy::filesystem_read()
    }

    fn authorization_request(&self, args: &Self::Args) -> Option<ToolAuthorizationRequest> {
        Some(ToolAuthorizationRequest::filesystem_path(
            args.path.clone().into(),
        ))
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let path = self.roots.resolve_existing(&args.path).await?;

        let metadata = tokio::fs::metadata(&path).await?;

        if !metadata.is_file() {
            return Err(FileToolError::NotFile(path.display().to_string()));
        }

        let max_bytes = args
            .max_bytes
            .unwrap_or(DEFAULT_MAX_BYTES)
            .clamp(1, HARD_MAX_BYTES);

        if metadata.len() > max_bytes {
            return Err(FileToolError::FileTooLarge {
                path: path.display().to_string(),
                max_bytes,
            });
        }

        let content = tokio::fs::read_to_string(&path).await?;

        Ok(ReadFileOutptut {
            path: path.display().to_string(),
            content,
            size_bytes: metadata.len(),
        })
    }
}
