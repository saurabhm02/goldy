use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    runtime::ToolPolicy,
    services::{
        FilesystemAccessOutcome, FilesystemAccessService, FilesystemAccessServiceError,
        RequestedFilesystemAccess,
    },
    tools::Tool,
};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequestFilesystemAccessArgs {
    pub directory: String,
    pub access: RequestedFilesystemAccess,
    pub reason: String,
}

#[derive(Debug, Serialize)]
pub struct RequestFilesystemAccessOutput {
    pub status: String,
    pub directory: String,
    pub access: String,
    pub approval_id: Option<u64>,
    pub message: String,
}

pub struct RequestFilesystemAccessTool {
    service: FilesystemAccessService,
}

impl RequestFilesystemAccessTool {
    pub fn new(service: FilesystemAccessService) -> Self {
        Self { service }
    }
}

fn access_name(access: RequestedFilesystemAccess) -> &'static str {
    match access {
        RequestedFilesystemAccess::ReadOnly => "read_only",
        RequestedFilesystemAccess::Modify => "modify",
    }
}

#[async_trait]
impl Tool for RequestFilesystemAccessTool {
    type Args = RequestFilesystemAccessArgs;
    type Output = RequestFilesystemAccessOutput;
    type Error = FilesystemAccessServiceError;

    fn name(&self) -> &'static str {
        "request_filesystem_access"
    }

    fn description(&self) -> &'static str {
        "Request explicit user authorization to access a filesystem directory \
        outside the currently approved roots. Accepts known directory aliases \
        such as Downloads, Desktop, Documents, or an absolute directory path. \
        Use this tool instead of ask_user for filesystem permission requests. \
        Wait for its result before accessing the directory."
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "directory": {
                    "type": "string",
                    "description": "Directory alias such as Downloads, Desktop, Documents, or an absolute directory path."
                },
                "access": {
                    "type": "string",
                    "enum": ["read_only", "modify"],
                    "description": "read_only permits listing and reading. modify also permits write operations supported by registered tools."
                },
                "reason": {
                    "type": "string",
                    "description": "Explain why this directory access is necessary for the user's current task."
                }
            },
            "required": [
                "directory",
                "access",
                "reason"
            ],
            "additionalProperties": false
        })
    }

    fn policy(&self) -> ToolPolicy {
        ToolPolicy::filesystem_access_request()
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let access_label = access_name(args.access);

        let outcome = self
            .service
            .request_access(&args.directory, args.access, &args.reason)
            .await?;

        let output = match outcome {
            FilesystemAccessOutcome::AlreadyAuthorized {
                directory,
                access,
            } => RequestFilesystemAccessOutput {
                status: "already_authorized".to_string(),
                directory: directory.display().to_string(),
                access: access_name(access).to_string(),
                approval_id: None,
                message: "The requested filesystem access was already authorized.".to_string(),
            },

            FilesystemAccessOutcome::Granted {
                directory,
                access,
                approval_id,
            } => RequestFilesystemAccessOutput {
                status: "granted".to_string(),
                directory: directory.display().to_string(),
                access: access_name(access).to_string(),
                approval_id: Some(approval_id),
                message: "The user approved the request. The Rust runtime granted the requested filesystem access.".to_string(),
            },

            FilesystemAccessOutcome::Denied {
                directory,
                access,
                approval_id,
            } => RequestFilesystemAccessOutput {
                status: "denied".to_string(),
                directory: directory.display().to_string(),
                access: access_name(access).to_string(),
                approval_id: Some(approval_id),
                message: "The user denied the filesystem access request. Do not access this directory.".to_string(),
            },

            FilesystemAccessOutcome::Cancelled {
                directory,
                access,
                approval_id,
            } => RequestFilesystemAccessOutput {
                status: "cancelled".to_string(),
                directory: directory.display().to_string(),
                access: access_name(access).to_string(),
                approval_id: Some(approval_id),
                message: "The user cancelled the filesystem access request. Do not access this directory.".to_string(),
            },
        };

        let _ = access_label;

        Ok(output)
    }
}
