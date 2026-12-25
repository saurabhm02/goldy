use std::path::PathBuf;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::tools::{Tool, fs_policy::{ApprovedRoots, FileToolError}};





const MAX_SCANNED_ENTRIES: usize = 20_000;

#[derive(Debug, Deserialize)]
pub struct SearchFilesArgs{
    pub root: String,
    pub query: String,

    pub max_results: Option<usize>,
    pub max_depth: Option<usize>
}

#[derive(Debug, Serialize)]
pub struct SearchFilesOutput{
    pub root: String,
    pub query: String,
    pub matches: Vec<String>,
    pub scanned_entries: usize,
    pub possibly_truncated: bool,
}


pub struct SearchFilesTool{
    roots: ApprovedRoots
}


impl SearchFilesTool {
    pub fn new(roots: ApprovedRoots) -> Self{
        Self {roots}
    }
}

#[async_trait]
impl Tool for SearchFilesTool{

    type Args = SearchFilesArgs;
    type Output = SearchFilesOutput;
    type Error = FileToolError;

    fn name(&self) -> &'static str{
        "search_file"
    }

    fn description(&self) -> &'static str{
        "Search filenames inside an approved directory. Matches are case-insensitive."
    }

    fn parameters(&self) -> Value{
        json!({
            "type": "object",
            "properties": {
                "root": {
                    "type": "string",
                    "description": "Approved directory to search"
                },
                "query": {
                    "type": "string",
                    "description": "Text to find in file or folder names"
                },
                "max_results": {
                    "type": "integer"
                },
                "max_depth": {
                    "type": "integer"
                }
            },
            "required": ["root", "query"],
            "additionalProperties": false,
        })
    }


    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let root = self.roots.resolve_existing(&args.root).await?;

        let metadata = tokio::fs::metadata(&root).await?;

        if !metadata.is_dir() {
            return Err(
                FileToolError::NotDirectory(root.display().to_string())
            );
        }


        let query = args.query.trim().to_lowercase();

        if query.is_empty() {
            return Err(
                FileToolError::InvalidInput(
                    "Search query cannot be empty".to_string()
                )
            );
        }

        let max_results = args.max_results
            .unwrap_or(50)
            .clamp(1, 200);


        let max_depth = args.max_depth
            .unwrap_or(8)
            .clamp(1, 12);

        let root_label = root.display().to_string();

        let output = tokio::task::spawn_blocking(move || {
            let mut directories: Vec<(PathBuf, usize)> = vec![(root, 0)];


            let mut matches = Vec::new();

            let mut scanned_entries = 0usize;

            let mut possibly_truncated = false;

            let ignored_directories = [
                ".git",
                "node_modules",
                "target",
                ".next",
                "dist",
                "build",
                ".venv",
                "vendor",
            ];

            'search: while let Some((directory, depth)) = directories.pop() {
                let entries = match std::fs::read_dir(&directory) {
                    Ok(entries) => entries,
                    Err(_) => continue,
                };

                for entry in entries{
                    let entry = match entry {
                        Ok(entry) => entry,
                        Err(_) => continue,
                    };

                    scanned_entries += 1;

                    if scanned_entries >= MAX_SCANNED_ENTRIES {
                        possibly_truncated = true;
                        break 'search;
                    }

                    let path = entry.path();
                    let name = entry.file_name().to_string_lossy().into_owned();

                    let file_type = match entry.file_type(){
                        Ok(file_type) => file_type,
                        Err(_) => continue,
                    };

                    if file_type.is_dir(){
                        let ignored = ignored_directories.contains(&name.as_str());

                        if depth < max_depth && !ignored{
                            directories.push((path, depth + 1));
                        }
                    }

                    else if file_type.is_file(){

                        if name.to_lowercase().contains(&query) {
                            matches.push(path.display().to_string());


                            if matches.len() > max_results{
                                possibly_truncated = true;
                                break 'search;
                            }
                        } 
                    }
                }
            }

            SearchFilesOutput{
                root : root_label,
                query,
                matches,
                scanned_entries,
                possibly_truncated
            }
        }).await?;
        Ok(output)

    }
}