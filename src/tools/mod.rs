use async_trait::async_trait;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::runtime::{ToolAuthorizationRequest, ToolPolicy};

pub mod registry;

#[async_trait]
pub trait Tool: Send + Sync + 'static {
    type Args: DeserializeOwned + Send + 'static;
    type Output: Serialize + Send + 'static;
    type Error: std::error::Error + Send + Sync + 'static;

    fn name(&self) -> &'static str;
    fn description(&self) -> &'static str;
    fn parameters(&self) -> Value;

    async fn call(&self, args: Self::Args) -> std::result::Result<Self::Output, Self::Error>;

    fn policy(&self) -> ToolPolicy;
    fn authorization_request(&self, _args: &Self::Args) -> Option<ToolAuthorizationRequest> {
        None
    }
}

pub mod ask_user;
pub mod current_time;
pub mod fs_policy;
pub mod invoke_skill;
pub mod list_directory;
pub mod read_file;
pub mod request_filesystem_access;
pub mod search_files;

#[cfg(test)]
mod authorization_tests {
    use super::*;

    use std::path::PathBuf;

    use crate::runtime::ToolAuthorizationRequest;

    use crate::tools::{
        fs_policy::ApprovedRoots,
        list_directory::{ListDirectoryArgs, ListDirectoryTool},
        read_file::{ReadFileArgs, ReadFileTool},
        search_files::{SearchFilesArgs, SearchFilesTool},
    };

    fn test_roots() -> ApprovedRoots {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));

        ApprovedRoots::new(vec![root]).unwrap()
    }

    #[test]
    fn read_file_declares_requested_path() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));

        let expected_path = root.join("notes.md");

        let tool = ReadFileTool::new(test_roots());

        let args = ReadFileArgs {
            path: expected_path.to_string_lossy().into_owned(),
            max_bytes: None,
        };

        let request = tool.authorization_request(&args);

        assert_eq!(
            request,
            Some(ToolAuthorizationRequest::filesystem_path(expected_path))
        );
    }

    #[test]
    fn list_directory_declares_requested_path() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));

        let expected_path = root.join("Downloads");

        let tool = ListDirectoryTool::new(test_roots());

        let args = ListDirectoryArgs {
            path: expected_path.to_string_lossy().into_owned(),
            limit: None,
        };

        let request = tool.authorization_request(&args);

        assert_eq!(
            request,
            Some(ToolAuthorizationRequest::filesystem_path(expected_path))
        );
    }

    #[test]
    fn search_files_declares_requested_root() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));

        let expected_path = root.join("documents");

        let tool = SearchFilesTool::new(test_roots());

        let args = SearchFilesArgs {
            root: expected_path.to_string_lossy().into_owned(),
            query: "rust".to_string(),
            max_results: None,
            max_depth: None,
        };

        let request = tool.authorization_request(&args);

        assert_eq!(
            request,
            Some(ToolAuthorizationRequest::filesystem_path(expected_path))
        );
    }
}
