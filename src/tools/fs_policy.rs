use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use thiserror::Error;

use crate::permissions::{
    FilesystemAccess, PathGuard, PathGuardError, PermissionEngine, PermissionError, PermissionGrant,
};

#[derive(Clone, Debug)]
pub struct ApprovedRoots {
    engine: PermissionEngine,
    path_guard: PathGuard,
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

    #[error(transparent)]
    PathGuard(#[from] PathGuardError),
}

impl ApprovedRoots {
    pub fn new(roots: Vec<PathBuf>) -> Result<Self> {
        Self::new_with_access(roots, FilesystemAccess::ReadOnly)
    }
    pub fn new_with_access(roots: Vec<PathBuf>, access: FilesystemAccess) -> Result<Self> {
        if roots.is_empty() {
            bail!("At least one approved directory is required");
        }

        if access == FilesystemAccess::Denied {
            bail!("Cannot initialize an approved root with Denied access");
        }

        let initial_grants = roots
            .into_iter()
            .map(|root| PermissionGrant::new(root, access))
            .collect();

        let engine = PermissionEngine::new(initial_grants)?;

        Ok(Self {
            engine,
            path_guard: PathGuard::new(),
        })
    }

    pub fn permission_engine(&self) -> PermissionEngine {
        self.engine.clone()
    }

    pub async fn resolve_existing(&self, requested: &str) -> Result<PathBuf, FileToolError> {
        self.resolve_existing_with_access(Path::new(requested), FilesystemAccess::ReadOnly)
            .await
    }

    pub async fn resolve_existing_for_modify(
        &self,
        requested: &str,
    ) -> Result<PathBuf, FileToolError> {
        self.resolve_existing_with_access(Path::new(requested), FilesystemAccess::Modify)
            .await
    }

    async fn resolve_existing_with_access(
        &self,
        requested: &Path,
        required: FilesystemAccess,
    ) -> Result<PathBuf, FileToolError> {
        let canonical = self.path_guard.validate_existing(requested).await?;

        self.engine
            .authorize_canonical_path(&canonical, required)
            .await?;

        Ok(canonical)
    }

    pub async fn resolve_existing_path(&self, requested: &Path) -> Result<PathBuf, FileToolError> {
        self.resolve_existing_with_access(requested, FilesystemAccess::ReadOnly)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn approved_root_still_blocks_env_files() {
        let root =
            std::env::temp_dir().join(format!("goldy-fs-policy-test-{}", std::process::id()));

        std::fs::create_dir_all(&root).unwrap();

        let normal_file = root.join("main.rs");
        let env_file = root.join(".env");

        std::fs::write(&normal_file, "fn main() {}").unwrap();
        std::fs::write(&env_file, "API_KEY=secret").unwrap();

        let roots = ApprovedRoots::new(vec![root.clone()]).unwrap();

        assert!(
            roots
                .resolve_existing(normal_file.to_str().unwrap())
                .await
                .is_ok()
        );

        let result = roots.resolve_existing(env_file.to_str().unwrap()).await;

        assert!(matches!(result, Err(FileToolError::PathGuard(_))));

        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn default_approved_root_is_read_only() {
        let root = std::env::temp_dir().join(format!("goldy-readonly-test-{}", std::process::id()));

        std::fs::create_dir_all(&root).unwrap();

        let file = root.join("main.rs");
        std::fs::write(&file, "fn main() {}").unwrap();

        let roots = ApprovedRoots::new(vec![root.clone()]).unwrap();

        assert!(roots.resolve_existing(file.to_str().unwrap()).await.is_ok());

        // Modifying should be denied.
        assert!(
            roots
                .resolve_existing_for_modify(file.to_str().unwrap())
                .await
                .is_err()
        );

        std::fs::remove_dir_all(root).unwrap();
    }
}
