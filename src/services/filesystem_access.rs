use std::path::{Path, PathBuf};

use serde::Deserialize;
use thiserror::Error;

use crate::approval::{ApprovalManager, ApprovalManagerError, ApprovalOutcome};

use crate::interaction::ApprovalRequest;

use crate::permissions::{
    FilesystemAccess, PathGuard, PathGuardError, PermissionEngine, PermissionError,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RequestedFilesystemAccess {
    ReadOnly,
    Modify,
}

impl RequestedFilesystemAccess {
    fn to_permission(self) -> FilesystemAccess {
        match self {
            Self::ReadOnly => FilesystemAccess::ReadOnly,
            Self::Modify => FilesystemAccess::Modify,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilesystemAccessOutcome {
    AlreadyAuthorized {
        directory: PathBuf,
        access: RequestedFilesystemAccess,
    },
    Granted {
        directory: PathBuf,
        access: RequestedFilesystemAccess,
        approval_id: u64,
    },
    Denied {
        directory: PathBuf,
        access: RequestedFilesystemAccess,
        approval_id: u64,
    },
    Cancelled {
        directory: PathBuf,
        access: RequestedFilesystemAccess,
        approval_id: u64,
    },
}

#[derive(Debug, Error)]
pub enum FilesystemAccessServiceError {
    #[error("Directory cannot be empty")]
    EmptyDirectory,

    #[error("Approval reason cannot be empty")]
    EmptyReason,

    #[error("HOME environment variable is not set")]
    HomeDirectoryUnavailable,

    #[error("Unknown relative directory: {0}")]
    UnknownDirectory(String),

    #[error("Directory does not exist: {0}")]
    DirectoryNotFound(String),

    #[error("Path escapes its directory boundary: {0}")]
    AliasBoundaryViolation(String),

    #[error("Expected a directory: {0}")]
    NotDirectory(String),

    #[error("Approval interaction failed")]
    ApprovalInteractionFailed,

    #[error(transparent)]
    Permission(#[from] PermissionError),

    #[error(transparent)]
    Approval(#[from] ApprovalManagerError),

    #[error("Filesystem error: {0}")]
    Io(#[from] std::io::Error),

    #[error(transparent)]
    PathGuard(#[from] PathGuardError),

    #[error("Requested directory scope is too broad: {0}")]
    BroadAccessScope(String),
}

#[derive(Clone)]
pub struct FilesystemAccessService {
    permission_engine: PermissionEngine,
    approval_manager: ApprovalManager,
    path_guard: PathGuard,
}

impl FilesystemAccessService {
    pub fn new(permission_engine: PermissionEngine, approval_manager: ApprovalManager) -> Self {
        Self {
            permission_engine,
            approval_manager,
            path_guard: PathGuard::new(),
        }
    }

    pub async fn request_access(
        &self,
        directory: &str,
        access: RequestedFilesystemAccess,
        reason: &str,
    ) -> Result<FilesystemAccessOutcome, FilesystemAccessServiceError> {
        if directory.trim().is_empty() {
            return Err(FilesystemAccessServiceError::EmptyDirectory);
        }

        if reason.trim().is_empty() {
            return Err(FilesystemAccessServiceError::EmptyReason);
        }

        // Resolve the requested directory locally.
        let canonical_directory = Self::resolve_directory(directory).await?;
        Self::validate_access_scope(&canonical_directory).await?;

        let canonical_directory = self
            .path_guard
            .validate_existing(&canonical_directory)
            .await?;

        let permission = access.to_permission();

        // First check whether this access has already been granted.
        match self
            .permission_engine
            .authorize_canonical_path(&canonical_directory, permission)
            .await
        {
            Ok(()) => {
                return Ok(FilesystemAccessOutcome::AlreadyAuthorized {
                    directory: canonical_directory,
                    access,
                });
            }

            Err(PermissionError::AccessDenied { .. }) => {}

            Err(error) => return Err(error.into()),
        }

        // Ask the user for explicit approval.
        let approval = self
            .approval_manager
            .request_approval(ApprovalRequest {
                action: format!("Grant {access:?} filesystem access"),
                target: Some(canonical_directory.display().to_string()),
                reason: reason.to_string(),
            })
            .await?;

        match approval.outcome {
            ApprovalOutcome::Approved => {
                let granted_directory = self
                    .permission_engine
                    .grant_directory(&canonical_directory, permission)
                    .await?;

                Ok(FilesystemAccessOutcome::Granted {
                    directory: granted_directory,
                    access,
                    approval_id: approval.id,
                })
            }

            ApprovalOutcome::Denied => Ok(FilesystemAccessOutcome::Denied {
                directory: canonical_directory,
                access,
                approval_id: approval.id,
            }),

            ApprovalOutcome::Cancelled => Ok(FilesystemAccessOutcome::Cancelled {
                directory: canonical_directory,
                access,
                approval_id: approval.id,
            }),

            ApprovalOutcome::InteractionFailed => {
                Err(FilesystemAccessServiceError::ApprovalInteractionFailed)
            }
        }
    }

    async fn resolve_directory(requested: &str) -> Result<PathBuf, FilesystemAccessServiceError> {
        let requested = requested.trim();

        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or(FilesystemAccessServiceError::HomeDirectoryUnavailable)?;

        let home = tokio::fs::canonicalize(&home).await?;

        let requested_path = Path::new(requested);

        // Absolute paths are allowed as requests,
        // but still require permission if not already authorized.
        if requested_path.is_absolute() {
            return Self::canonicalize_directory(requested_path).await;
        }

        // Support ~ and ~/Downloads.
        if requested == "~" || requested.starts_with("~/") {
            let relative = requested.strip_prefix("~/").unwrap_or("");
            let candidate = home.join(relative);

            return Self::canonicalize_within(&candidate, &home).await;
        }

        // Resolve known directory aliases.
        let (alias, remainder) = requested.split_once('/').unwrap_or((requested, ""));

        let alias_directory = match alias.to_ascii_lowercase().as_str() {
            "downloads" => "Downloads",
            "desktop" => "Desktop",
            "documents" => "Documents",
            "pictures" => "Pictures",
            "movies" => "Movies",
            "music" => "Music",
            "home" => "",
            _ => {
                return Err(FilesystemAccessServiceError::UnknownDirectory(
                    requested.to_string(),
                ));
            }
        };

        let alias_root = if alias_directory.is_empty() {
            home.clone()
        } else {
            home.join(alias_directory)
        };

        let candidate = if remainder.is_empty() {
            alias_root.clone()
        } else {
            alias_root.join(remainder)
        };

        Self::canonicalize_within(&candidate, &alias_root).await
    }

    async fn canonicalize_directory(path: &Path) -> Result<PathBuf, FilesystemAccessServiceError> {
        let canonical = tokio::fs::canonicalize(path).await.map_err(|_| {
            FilesystemAccessServiceError::DirectoryNotFound(path.display().to_string())
        })?;

        let metadata = tokio::fs::metadata(&canonical).await?;

        if !metadata.is_dir() {
            return Err(FilesystemAccessServiceError::NotDirectory(
                canonical.display().to_string(),
            ));
        }

        Ok(canonical)
    }

    async fn canonicalize_within(
        candidate: &Path,
        boundary: &Path,
    ) -> Result<PathBuf, FilesystemAccessServiceError> {
        let canonical_boundary = tokio::fs::canonicalize(boundary).await.map_err(|_| {
            FilesystemAccessServiceError::DirectoryNotFound(boundary.display().to_string())
        })?;

        let canonical_candidate = Self::canonicalize_directory(candidate).await?;

        if !canonical_candidate.starts_with(&canonical_boundary) {
            return Err(FilesystemAccessServiceError::AliasBoundaryViolation(
                canonical_candidate.display().to_string(),
            ));
        }

        Ok(canonical_candidate)
    }

    async fn validate_access_scope(directory: &Path) -> Result<(), FilesystemAccessServiceError> {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or(FilesystemAccessServiceError::HomeDirectoryUnavailable)?;

        let home = tokio::fs::canonicalize(&home).await?;

        // rejecting filesystem root and any directory that contains the entire home directory.
        if directory == Path::new("/") || home.starts_with(directory) {
            return Err(FilesystemAccessServiceError::BroadAccessScope(
                directory.display().to_string(),
            ));
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::Arc;

    use async_trait::async_trait;

    use crate::interaction::{
        ApprovalDecision, InteractionError, UserAnswer, UserInteraction, UserQuestion,
    };

    struct FakeInteraction {
        decision: ApprovalDecision,
    }

    #[async_trait]
    impl UserInteraction for FakeInteraction {
        async fn ask_question(
            &self,
            _question: UserQuestion,
        ) -> Result<UserAnswer, InteractionError> {
            Ok(UserAnswer {
                answer: "test".to_string(),
                selected_choice: None,
            })
        }

        async fn request_approval(
            &self,
            _request: ApprovalRequest,
        ) -> Result<ApprovalDecision, InteractionError> {
            Ok(self.decision)
        }
    }

    fn create_directory() -> PathBuf {
        let path = std::env::temp_dir().join(format!("goldy-access-test-{}", uuid_free_id()));

        std::fs::create_dir_all(&path).unwrap();
        path
    }

    fn uuid_free_id() -> u64 {
        use std::sync::atomic::{AtomicU64, Ordering};

        static NEXT_ID: AtomicU64 = AtomicU64::new(0);

        NEXT_ID.fetch_add(1, Ordering::Relaxed)
    }

    fn create_service(decision: ApprovalDecision) -> (FilesystemAccessService, PermissionEngine) {
        let engine = PermissionEngine::new(vec![]).unwrap();

        let interaction: Arc<dyn UserInteraction> = Arc::new(FakeInteraction { decision });

        let approval_manager = ApprovalManager::new(interaction);

        let service = FilesystemAccessService::new(engine.clone(), approval_manager);

        (service, engine)
    }

    #[tokio::test]
    async fn approved_request_grants_read_access() {
        let directory = create_directory();

        let (service, engine) = create_service(ApprovalDecision::Approved);

        let outcome = service
            .request_access(
                directory.to_str().unwrap(),
                RequestedFilesystemAccess::ReadOnly,
                "Find a downloaded PDF",
            )
            .await
            .unwrap();

        assert!(matches!(outcome, FilesystemAccessOutcome::Granted { .. }));

        let canonical = std::fs::canonicalize(&directory).unwrap();

        assert!(
            engine
                .authorize_canonical_path(&canonical, FilesystemAccess::ReadOnly,)
                .await
                .is_ok()
        );

        // ReadOnly must not permit modification.
        assert!(
            engine
                .authorize_canonical_path(&canonical, FilesystemAccess::Modify,)
                .await
                .is_err()
        );

        std::fs::remove_dir_all(directory).unwrap();
    }

    #[tokio::test]
    async fn denied_request_does_not_grant_access() {
        let directory = create_directory();

        let (service, engine) = create_service(ApprovalDecision::Denied);

        let outcome = service
            .request_access(
                directory.to_str().unwrap(),
                RequestedFilesystemAccess::ReadOnly,
                "Inspect downloaded files",
            )
            .await
            .unwrap();

        assert!(matches!(outcome, FilesystemAccessOutcome::Denied { .. }));

        let canonical = std::fs::canonicalize(&directory).unwrap();

        assert!(
            engine
                .authorize_canonical_path(&canonical, FilesystemAccess::ReadOnly,)
                .await
                .is_err()
        );

        std::fs::remove_dir_all(directory).unwrap();
    }

    #[tokio::test]
    async fn protected_directory_cannot_be_granted() {
        let root = create_directory();

        let protected = root.join(".git");
        std::fs::create_dir_all(&protected).unwrap();

        let (service, engine) = create_service(ApprovalDecision::Approved);

        let result = service
            .request_access(
                protected.to_str().unwrap(),
                RequestedFilesystemAccess::ReadOnly,
                "Inspect repository metadata",
            )
            .await;

        // PathGuard must reject the request before asking for approval.
        assert!(matches!(
            result,
            Err(FilesystemAccessServiceError::PathGuard(_))
        ));

        let canonical = std::fs::canonicalize(&protected).unwrap();

        // No permission must have been granted.
        assert!(
            engine
                .authorize_canonical_path(&canonical, FilesystemAccess::ReadOnly,)
                .await
                .is_err()
        );

        std::fs::remove_dir_all(root).unwrap();
    }
}
