use async_trait::async_trait;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::runtime::ToolPolicy;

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
}

pub mod ask_user;
pub mod current_time;
pub mod fs_policy;
pub mod invoke_skill;
pub mod list_directory;
pub mod read_file;
pub mod request_filesystem_access;
pub mod search_files;
