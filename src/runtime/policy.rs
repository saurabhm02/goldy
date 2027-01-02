use std::path::{Path, PathBuf};

use crate::permissions::FilesystemAccess;

/// What capability a tool needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolCapability {
    Utility,
    FilesystemRead,
    FilesystemModify,
    FilesystemDelete,
    FilesystemAccessRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalMode {
    Never,
    IfPermissionMissing,
    Always,
    ManagedByTool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolPolicy {
    pub capability: ToolCapability,
    pub approval: ApprovalMode,
    pub requires_path_guard: bool,
}

impl ToolPolicy {
    pub const fn utility() -> Self {
        Self {
            capability: ToolCapability::Utility,
            approval: ApprovalMode::Never,
            requires_path_guard: false,
        }
    }

    pub const fn filesystem_read() -> Self {
        Self {
            capability: ToolCapability::FilesystemRead,
            approval: ApprovalMode::IfPermissionMissing,
            requires_path_guard: true,
        }
    }

    pub const fn filesystem_modify() -> Self {
        Self {
            capability: ToolCapability::FilesystemModify,
            approval: ApprovalMode::IfPermissionMissing,
            requires_path_guard: true,
        }
    }

    pub const fn filesystem_delete() -> Self {
        Self {
            capability: ToolCapability::FilesystemDelete,
            approval: ApprovalMode::Always,
            requires_path_guard: true,
        }
    }

    pub const fn filesystem_access_request() -> Self {
        Self {
            capability: ToolCapability::FilesystemAccessRequest,
            approval: ApprovalMode::ManagedByTool,
            requires_path_guard: true,
        }
    }

    pub fn required_filesystem_access(self) -> Option<FilesystemAccess> {
        match self.capability {
            ToolCapability::FilesystemRead => Some(FilesystemAccess::ReadOnly),

            ToolCapability::FilesystemModify | ToolCapability::FilesystemDelete => {
                Some(FilesystemAccess::Modify)
            }

            ToolCapability::Utility | ToolCapability::FilesystemAccessRequest => None,
        }
    }

    pub fn validate(self) -> Result<(), &'static str> {
        let valid = match self.capability {
            ToolCapability::Utility => {
                self.approval == ApprovalMode::Never && !self.requires_path_guard
            }

            ToolCapability::FilesystemRead | ToolCapability::FilesystemModify => {
                self.approval == ApprovalMode::IfPermissionMissing && self.requires_path_guard
            }

            ToolCapability::FilesystemDelete => {
                self.approval == ApprovalMode::Always && self.requires_path_guard
            }

            ToolCapability::FilesystemAccessRequest => {
                self.approval == ApprovalMode::ManagedByTool && self.requires_path_guard
            }
        };

        if valid {
            Ok(())
        } else {
            Err("Tool policy contains an invalid capability/approval combination")
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolResource {
    FilesystemPath(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolAuthorizationRequest {
    pub resource: ToolResource,
}

impl ToolAuthorizationRequest {
    pub fn filesystem_path(path: PathBuf) -> Self {
        Self {
            resource: ToolResource::FilesystemPath(path),
        }
    }
}
