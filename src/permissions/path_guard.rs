use std::path::{Component, Path};

use thiserror::Error;

#[derive(Debug, Error)]
pub enum PathGuardError {
    #[error("Protected path: {path}. Reason: {reason}")]
    ProtectedPath { path: String, reason: &'static str },

    #[error("Filesystem error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, Default)]
pub struct PathGuard;

impl PathGuard {
    pub fn new() -> Self {
        Self
    }

    pub fn protection_reason(&self, path: &Path) -> Option<&'static str> {
        for component in path.components() {
            let Component::Normal(name) = component else {
                continue;
            };

            let name = name.to_string_lossy().to_ascii_lowercase();

            if name == ".env" || name.starts_with(".env.") {
                return Some("Environment files may contain credentials");
            }

            if name == ".git" {
                return Some("Git internal metadata is protected");
            }

            if matches!(name.as_str(), ".ssh" | ".aws" | ".gnupg") {
                return Some("Sensitive credential directory");
            }

            if matches!(
                name.as_str(),
                "id_rsa" | "id_ed25519" | "id_ecdsa" | "id_dsa"
            ) {
                return Some("Private key file");
            }

            if matches!(
                Path::new(name.as_str())
                    .extension()
                    .and_then(|ext| ext.to_str()),
                Some("pem" | "key" | "p12" | "pfx")
            ) {
                return Some("Potentially sensitive key or certificate file");
            }
        }
        None
    }

    pub fn is_protected_path(&self, path: &Path) -> bool {
        self.protection_reason(path).is_some()
    }

    pub async fn validate_existing(
        &self,
        requested: &Path,
    ) -> Result<std::path::PathBuf, PathGuardError> {
        if let Some(reason) = self.protection_reason(requested) {
            return Err(PathGuardError::ProtectedPath {
                path: requested.display().to_string(),
                reason,
            });
        }

        let canonical = tokio::fs::canonicalize(requested).await?;

        if let Some(reason) = self.protection_reason(&canonical) {
            return Err(PathGuardError::ProtectedPath {
                path: canonical.display().to_string(),
                reason,
            });
        }

        Ok(canonical)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

    fn create_test_dir() -> std::path::PathBuf {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);

        let path =
            std::env::temp_dir().join(format!("goldy-path-guard-{}-{}", std::process::id(), id));

        std::fs::create_dir_all(&path).unwrap();
        path
    }

    #[tokio::test]
    async fn blocks_env_file() {
        let root = create_test_dir();
        let env_file = root.join(".env");

        std::fs::write(&env_file, "API_KEY=test-secret").unwrap();

        let guard = PathGuard::new();

        let result = guard.validate_existing(&env_file).await;

        assert!(matches!(result, Err(PathGuardError::ProtectedPath { .. })));

        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn blocks_git_metadata() {
        let root = create_test_dir();
        let git_dir = root.join(".git");

        std::fs::create_dir_all(&git_dir).unwrap();

        let guard = PathGuard::new();

        let result = guard.validate_existing(&git_dir).await;

        assert!(matches!(result, Err(PathGuardError::ProtectedPath { .. })));

        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn allows_normal_source_files() {
        let root = create_test_dir();
        let src = root.join("src");

        std::fs::create_dir_all(&src).unwrap();

        let source_file = src.join("main.rs");
        std::fs::write(&source_file, "fn main() {}").unwrap();

        let guard = PathGuard::new();

        let result = guard.validate_existing(&source_file).await;

        assert!(result.is_ok());

        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn blocks_symlink_pointing_to_env_file() {
        use std::os::unix::fs::symlink;

        let root = create_test_dir();

        let env_file = root.join(".env");
        let public_link = root.join("public.txt");

        std::fs::write(&env_file, "API_KEY=test-secret").unwrap();

        symlink(&env_file, &public_link).unwrap();

        let guard = PathGuard::new();

        let result = guard.validate_existing(&public_link).await;

        assert!(matches!(result, Err(PathGuardError::ProtectedPath { .. })));

        std::fs::remove_dir_all(root).unwrap();
    }
}
