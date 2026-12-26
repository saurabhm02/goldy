use std::{path::PathBuf, sync::Arc};

use anyhow::{Result, bail};
use thiserror::Error;

use crate::permissions::{FilesystemAccess, PermissionEngine, PermissionError, PermissionGrant};

#[derive(Clone, Debug)]
pub struct ApprovedRoots {
    engine: PermissionEngine,
}

#[derive(Debug, Error)]
pub enum FileToolError {
    #[error("Filesystem error: {0}")]
    Io(#[from] std::io::Error),

    #[error(transparent)]
    Permission(#[from] PermissionError),

    #[error("Access denied: path is outside approved folders: {0}")]
    OutsideApprovedRoots(String),

    #[error("Expected a directory: {0}")]
    NotDirectory(String),

    #[error("Expected a regular file: {0}")]
    NotFile(String),

    #[error("File is too large: {path}. Maximum size is {max_bytes} bytes.")]
    FileTooLarge { path: String, max_bytes: u64 },

    #[error("Invalid input: {0}")]
    InvalidInput(String),

    #[error("Search worker failed: {0}")]
    SearchWorker(#[from] tokio::task::JoinError),
}

impl ApprovedRoots {
    pub fn new(roots: Vec<PathBuf>) -> Result<Self> {
        let initial_grants = roots
            .into_iter()
            .map(|root| PermissionGrant::new(root, FilesystemAccess::Modify))
            .collect();

        let engine = PermissionEngine::new(initial_grants)?;

        Ok(Self { engine })
    }

    pub fn permission_engine(&self) -> PermissionEngine {
        self.engine.clone()
    }

    pub async fn resolve_existing(&self, requested: &str) -> Result<PathBuf, FileToolError> {
        self.resolve_existing_with_access(requested, FilesystemAccess::ReadOnly)
            .await
    }

    pub async fn resolve_existing_for_modify(
        &self,
        requested: &str,
    ) -> Result<PathBuf, FileToolError> {
        self.resolve_existing_with_access(requested, FilesystemAccess::Modify)
            .await
    }

    async fn resolve_existing_with_access(
        &self,
        requested: &str,
        required: FilesystemAccess,
    ) -> Result<PathBuf, FileToolError> {
        let requested_path = PathBuf::from(requested);
        let canonical = tokio::fs::canonicalize(&requested_path).await?;

        self.engine
            .authorize_canonical_path(&canonical, required)
            .await?;

        Ok(canonical)
    }
}
