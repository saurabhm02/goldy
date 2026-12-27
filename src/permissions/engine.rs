use std::{
    io,
    path::{Path, PathBuf},
    sync::Arc,
};

use thiserror::Error;
use tokio::sync::RwLock;

use crate::permissions::engine::FilesystemAccess::Modify;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilesystemAccess {
    Denied,
    ReadOnly,
    Modify,
}

impl FilesystemAccess {
    pub fn allows(self, required: Self) -> bool {
        match (self, required) {
            (Self::Denied, _) | (_, Self::Denied) => false,

            (Self::Modify, Self::ReadOnly) => true,
            (Self::Modify, Self::Modify) => true,

            (Self::ReadOnly, Self::ReadOnly) => true,
            (Self::ReadOnly, Self::Modify) => false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PermissionGrant {
    root: PathBuf,
    access: FilesystemAccess,
}

impl PermissionGrant {
    pub fn new(root: PathBuf, access: FilesystemAccess) -> Self {
        Self { root, access }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn access(&self) -> FilesystemAccess {
        self.access
    }
}

#[derive(Debug, Error)]
pub enum PermissionError {
    #[error("Permission denied: {required:?} access is not granted for {path}")]
    AccessDenied {
        path: String,
        required: FilesystemAccess,
    },

    #[error("Filesystem error: {0}")]
    Io(#[from] io::Error),

    #[error("Expected a directory: {0}")]
    NotDirectory(String),
}

#[derive(Clone, Debug)]
pub struct PermissionEngine {
    grants: Arc<RwLock<Vec<PermissionGrant>>>,
}

impl PermissionEngine {
    pub fn new(initial_grants: Vec<PermissionGrant>) -> anyhow::Result<Self> {
        let mut canonical_grants = Vec::new();

        for grant in initial_grants {
            let canonical = std::fs::canonicalize(&grant.root)?;

            if !canonical.is_dir() {
                anyhow::bail!(
                    "Permission root is not a directory: {}",
                    canonical.display()
                );
            }

            canonical_grants.push(PermissionGrant {
                root: canonical,
                access: grant.access,
            });
        }
        Ok(Self {
            grants: Arc::new(RwLock::new(canonical_grants)),
        })
    }

    pub async fn authorize_canonical_path(
        &self,
        path: &Path,
        required: FilesystemAccess,
    ) -> Result<(), PermissionError> {
        let grants = self.grants.read().await;

        let matching_grant = grants
            .iter()
            .filter(|grant| path.starts_with(&grant.root))
            .max_by_key(|grant| grant.root.components().count());

        match matching_grant {
            Some(grant) if grant.access.allows(required) => Ok(()),

            _ => Err(PermissionError::AccessDenied {
                path: path.display().to_string(),
                required,
            }),
        }
    }

    pub async fn grant_directory(
        &self,
        directory: &Path,
        access: FilesystemAccess,
    ) -> Result<PathBuf, PermissionError> {
        let canonical = tokio::fs::canonicalize(directory).await?;

        if !canonical.is_dir() {
            return Err(PermissionError::NotDirectory(
                canonical.display().to_string(),
            ));
        }
        let mut grants = self.grants.write().await;

        if let Some(existing) = grants.iter_mut().find(|grant| grant.root == canonical) {
            existing.access = access;
        } else {
            grants.push(PermissionGrant {
                root: canonical.clone(),
                access,
            });
        }
        Ok(canonical)
    }

    pub async fn revoke_directory(&self, directory: &Path) -> Result<bool, PermissionError> {
        let canonical = tokio::fs::canonicalize(directory).await?;

        if !canonical.is_dir() {
            return Err(PermissionError::NotDirectory(
                canonical.display().to_string(),
            ));
        }

        let mut grants = self.grants.write().await;

        if let Some(existing) = grants.iter_mut().find(|grant| grant.root == canonical) {
            if existing.access == FilesystemAccess::Denied {
                return Ok(false);
            }

            existing.access = FilesystemAccess::Denied;
            return Ok(true);
        }

        grants.push(PermissionGrant {
            root: canonical,
            access: FilesystemAccess::Denied,
        });

        Ok(true)
    }

    pub async fn list_grants(&self) -> Vec<PermissionGrant> {
        self.grants.read().await.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

    fn create_test_dir() -> PathBuf {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);

        let path = std::env::temp_dir().join(format!(
            "goldy-permission-test-{}-{}",
            std::process::id(),
            id
        ));

        std::fs::create_dir_all(&path).unwrap();
        path
    }

    fn create_file(directory: &Path, name: &str) -> PathBuf {
        let path = directory.join(name);
        std::fs::write(&path, "Goldy permission test").unwrap();
        path
    }

    #[tokio::test]
    async fn initial_modify_grant_allows_read_and_modify() {
        let root = create_test_dir();
        let file = create_file(&root, "test.txt");
        let canonical_file = std::fs::canonicalize(&file).unwrap();

        let engine = PermissionEngine::new(vec![PermissionGrant::new(
            root.clone(),
            FilesystemAccess::Modify,
        )])
        .unwrap();

        assert!(
            engine
                .authorize_canonical_path(&canonical_file, FilesystemAccess::ReadOnly,)
                .await
                .is_ok()
        );

        assert!(
            engine
                .authorize_canonical_path(&canonical_file, FilesystemAccess::Modify,)
                .await
                .is_ok()
        );

        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn unapproved_directory_is_denied() {
        let root = create_test_dir();
        let file = create_file(&root, "test.txt");
        let canonical_file = std::fs::canonicalize(&file).unwrap();

        let engine = PermissionEngine::new(vec![]).unwrap();

        let result = engine
            .authorize_canonical_path(&canonical_file, FilesystemAccess::ReadOnly)
            .await;

        assert!(matches!(result, Err(PermissionError::AccessDenied { .. })));

        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn read_only_grant_allows_read_but_denies_modify() {
        let root = create_test_dir();
        let file = create_file(&root, "test.txt");
        let canonical_file = std::fs::canonicalize(&file).unwrap();

        let engine = PermissionEngine::new(vec![]).unwrap();

        engine
            .grant_directory(&root, FilesystemAccess::ReadOnly)
            .await
            .unwrap();

        assert!(
            engine
                .authorize_canonical_path(&canonical_file, FilesystemAccess::ReadOnly,)
                .await
                .is_ok()
        );

        let result = engine
            .authorize_canonical_path(&canonical_file, FilesystemAccess::Modify)
            .await;

        assert!(matches!(result, Err(PermissionError::AccessDenied { .. })));

        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn most_specific_grant_overrides_parent_grant() {
        let root = create_test_dir();

        let child = root.join("private");
        std::fs::create_dir_all(&child).unwrap();

        let parent_file = create_file(&root, "parent.txt");
        let child_file = create_file(&child, "child.txt");

        let parent_file = std::fs::canonicalize(parent_file).unwrap();
        let child_file = std::fs::canonicalize(child_file).unwrap();

        let engine = PermissionEngine::new(vec![PermissionGrant::new(
            root.clone(),
            FilesystemAccess::Modify,
        )])
        .unwrap();

        engine
            .grant_directory(&child, FilesystemAccess::ReadOnly)
            .await
            .unwrap();

        // Parent retains modify access.
        assert!(
            engine
                .authorize_canonical_path(&parent_file, FilesystemAccess::Modify,)
                .await
                .is_ok()
        );

        // The more specific child grant permits reading.
        assert!(
            engine
                .authorize_canonical_path(&child_file, FilesystemAccess::ReadOnly,)
                .await
                .is_ok()
        );

        // But it overrides the parent's modify permission.
        let result = engine
            .authorize_canonical_path(&child_file, FilesystemAccess::Modify)
            .await;

        assert!(matches!(result, Err(PermissionError::AccessDenied { .. })));

        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn revoking_nested_directory_blocks_inherited_access() {
        let root = create_test_dir();

        let private = root.join("private");
        std::fs::create_dir_all(&private).unwrap();

        let public_file = create_file(&root, "public.txt");
        let private_file = create_file(&private, "private.txt");

        let public_file = std::fs::canonicalize(public_file).unwrap();
        let private_file = std::fs::canonicalize(private_file).unwrap();

        let engine = PermissionEngine::new(vec![PermissionGrant::new(
            root.clone(),
            FilesystemAccess::Modify,
        )])
        .unwrap();

        let revoked = engine.revoke_directory(&private).await.unwrap();

        assert!(revoked);

        assert!(
            engine
                .authorize_canonical_path(&public_file, FilesystemAccess::Modify,)
                .await
                .is_ok()
        );

        let result = engine
            .authorize_canonical_path(&private_file, FilesystemAccess::ReadOnly)
            .await;

        assert!(matches!(result, Err(PermissionError::AccessDenied { .. })));

        std::fs::remove_dir_all(root).unwrap();
    }
}
