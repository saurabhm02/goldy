use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::tools::{Tool, fs_policy::{ApprovedRoots, FileToolError}};


#[derive(Debug, Deserialize)]
pub struct ListDirectoryArgs{
    pub path: String,
    pub limit: Option<usize>
}

#[derive(Debug, Serialize)]
pub struct DirectoryEntry{
    pub name: String,
    pub kind: String,
    pub size_bytes: Option<u64>
}


#[derive(Debug, Serialize)]
pub struct DirectoryListing{
    pub path: String,
    pub entries: Vec<DirectoryEntry>,
    pub truncated: bool
}

pub struct ListDirectoryTool{
    roots: ApprovedRoots
}

impl ListDirectoryTool{
    pub fn new(roots: ApprovedRoots) -> Self{
        Self { roots }
    }
}

#[async_trait]
impl Tool for ListDirectoryTool{
    
    type Args = ListDirectoryArgs;
    type Output = DirectoryListing;
    type Error = FileToolError;


    fn name(&self) -> &'static str{
        "list_directory"
    }

    fn description(&self) -> &'static str {
        "List files and folders inside an approved directory."
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "Path of the approved directory",
                },
                "limit": {
                    "type": "integer",
                    "description": "Maximum entries to return"
                }
            },
            "required": ["path"],
            "additionalProperties": false,
        })
    }

    async fn call(
        &self,
        args: Self::Args,
    ) -> Result<Self::Output, Self::Error> {


        let path = self.roots
            .resolve_existing(&args.path)
            .await?;



        let metadata = tokio::fs::metadata(&path).await?;

        if !metadata.is_dir() {
            return Err(
                FileToolError::NotDirectory(
                    path.display().to_string()
                )
            );
        }


        let limit = args.limit
            .unwrap_or(100)
            .clamp(1, 200);


        let mut directory = tokio::fs::read_dir(&path).await?;

        let mut entries = Vec::new();


        while let Some(entry) = directory.next_entry().await? {

            let file_type = entry.file_type().await?;


            let kind = if file_type.is_dir() {
                "directory"
            } else if file_type.is_file() {
                "file"
            } else if file_type.is_symlink() {
                "symlink"
            } else {
                "other"
            };


            let size_bytes = if file_type.is_file() {
                Some(entry.metadata().await?.len())
            } else {
                None
            };


            entries.push(DirectoryEntry {

                name: entry.file_name()
                    .to_string_lossy()
                    .into_owned(),

                kind: kind.to_string(),

                size_bytes,
            });


            if entries.len() > limit {
                break;
            }
        }

        let truncated = entries.len() > limit;

        entries.truncate(limit);

        entries.sort_by(|a, b| a.name.cmp(&b.name));


        Ok(DirectoryListing {

            path: path.display().to_string(),

            entries,

            truncated,
        })
    }
}