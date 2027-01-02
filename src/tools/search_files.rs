use std::path::PathBuf;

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

const MAX_SCANNED_ENTRIES: usize = 20_000;

#[derive(Debug, Deserialize)]
pub struct SearchFilesArgs {
    pub root: String,
    pub query: String,

    pub max_results: Option<usize>,
    pub max_depth: Option<usize>,
}

#[derive(Debug, Serialize)]
pub struct SearchFilesOutput {
    pub root: String,
    pub query: String,
    pub matches: Vec<String>,
    pub scanned_entries: usize,
    pub possibly_truncated: bool,
}

pub struct SearchFilesTool {
    roots: ApprovedRoots,
}

impl SearchFilesTool {
    pub fn new(roots: ApprovedRoots) -> Self {
        Self { roots }
    }
}

#[async_trait]
impl Tool for SearchFilesTool {
    type Args = SearchFilesArgs;
    type Output = SearchFilesOutput;
    type Error = FileToolError;

    fn name(&self) -> &'static str {
        "search_file"
    }

    fn description(&self) -> &'static str {
        "Use search_file to search filenames and folder names. It does not search file contents."
    }

    fn parameters(&self) -> Value {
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

    fn policy(&self) -> ToolPolicy {
        ToolPolicy::filesystem_read()
    }

    fn authorization_request(&self, args: &Self::Args) -> Option<ToolAuthorizationRequest> {
        Some(ToolAuthorizationRequest::filesystem_path(
            args.root.clone().into(),
        ))
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let root = self.roots.resolve_existing(&args.root).await?;

        let metadata = tokio::fs::metadata(&root).await?;

        if !metadata.is_dir() {
            return Err(FileToolError::NotDirectory(root.display().to_string()));
        }

        let query = args.query.trim().to_lowercase();

        if query.is_empty() {
            return Err(FileToolError::InvalidInput(
                "Search query cannot be empty".to_string(),
            ));
        }

        let max_results = args.max_results.unwrap_or(50).clamp(1, 200);
        let max_depth = args.max_depth.unwrap_or(8).clamp(1, 12);

        let root_label = root.display().to_string();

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

        let mut directories: Vec<(PathBuf, usize)> = vec![(root, 0)];

        let mut matches = Vec::new();
        let mut scanned_entries = 0usize;
        let mut possibly_truncated = false;

        'search: while let Some((directory, depth)) = directories.pop() {
            let mut entries = match tokio::fs::read_dir(&directory).await {
                Ok(entries) => entries,
                Err(_) => continue,
            };

            loop {
                let entry = match entries.next_entry().await {
                    Ok(Some(entry)) => entry,
                    Ok(None) => break,
                    Err(_) => break,
                };

                scanned_entries += 1;

                if scanned_entries >= MAX_SCANNED_ENTRIES {
                    possibly_truncated = true;
                    break 'search;
                }

                let file_type = match entry.file_type().await {
                    Ok(file_type) => file_type,
                    Err(_) => continue,
                };

                if file_type.is_symlink() {
                    continue;
                }

                let original_path = entry.path();

                let safe_path = match self.roots.resolve_existing_path(&original_path).await {
                    Ok(path) => path,
                    Err(_) => continue,
                };

                let name = entry.file_name().to_string_lossy().into_owned();
                let name_lowercase = name.to_lowercase();

                if file_type.is_dir() {
                    let ignored = ignored_directories.contains(&name_lowercase.as_str());

                    if depth < max_depth && !ignored {
                        directories.push((safe_path, depth + 1));
                    }
                } else if file_type.is_file() && name_lowercase.contains(&query) {
                    matches.push(safe_path.display().to_string());

                    if matches.len() > max_results {
                        possibly_truncated = true;
                        break 'search;
                    }
                }
            }
        }

        matches.truncate(max_results);

        Ok(SearchFilesOutput {
            root: root_label,
            query,
            matches,
            scanned_entries,
            possibly_truncated,
        })
    }
}
