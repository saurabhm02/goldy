use async_trait::async_trait;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;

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
}


pub mod current_time;
pub mod fs_policy;
pub mod list_directory;
pub mod read_file;
pub mod search_files;
pub mod invoke_skill; 
pub mod ask_user;