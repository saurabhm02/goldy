use std::{path::PathBuf, sync::Arc};

use anyhow::{Result, bail};
use thiserror::Error;

#[derive(Clone, Debug)]
pub struct ApprovedRoots{
    roots: Arc<Vec<PathBuf>>,
}



#[derive(Debug, Error)]
pub enum FileToolError{

    #[error("Filesystem error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Access denied: path is outside approved folders: {0}")]
    OutsideApprovedRoots(String),

    #[error("Expected a directory: {0}")]
    NotDirectory(String),

    #[error("Expected a regular file: {0}")]
    NotFile(String),

    #[error("File is too large: {path}. Maximum size is {max_bytes} bytes.")]
    FileTooLarge {
        path: String,
        max_bytes: u64,
    },

    #[error("Invalid input: {0}")]
    InvalidInput(String),

    #[error("Search worker failed: {0}")]
    SearchWorker(#[from] tokio::task::JoinError),
}


impl ApprovedRoots {
     pub fn new(roots: Vec<PathBuf>) -> Result<Self> {

        if roots.is_empty() {
            bail!("At least one approved directory is required");
        }


        let mut canonical_roots = Vec::new();


        for root in roots {
            let canonical = std::fs::canonicalize(&root)?;

            if !canonical.is_dir() {
                bail!(
                    "Approved root is not a directory: {}",
                    canonical.display()
                );
            }
            canonical_roots.push(canonical);
        }


        Ok(Self {
            roots: Arc::new(canonical_roots),
        })
    }



    pub async fn resolve_existing(&self, requested: &str) -> Result<PathBuf, FileToolError>{
        let requested_path = PathBuf::from(requested);

        let canonical = tokio::fs::canonicalize(&requested_path).await?;

        let allowed = self.roots.iter().any(|root| {
            canonical.starts_with(root)
        });

        print!("canonical.display().to_string(): {:?}", canonical.display().to_string());

        if !allowed {
            return Err(
                FileToolError::OutsideApprovedRoots(
                    canonical.display().to_string()
                )
            );
        }
        Ok(canonical)
    }
}