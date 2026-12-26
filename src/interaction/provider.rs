use std::io;

use async_trait::async_trait;
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserQuestion {
    pub question: String,
    pub choices: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserAnswer {
    pub answer: String,
    pub selected_choice: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ApprovedRequest {
    pub action: String,
    pub target: Option<String>,
    pub reasone: String,
}

#[derive(Debug, Clone)]
pub struct ApprovalRequest {
    pub action: String,
    pub target: Option<String>,
    pub reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalDecision {
    Approved,
    Denied,
    Cancelled,
}

#[derive(Debug, Error)]
pub enum InteractionError {
    #[error("Question cannot be empty")]
    EmptyQuestion,

    #[error("A maximum of 10 choices is supported")]
    TooManyChoices,

    #[error("No input received. The input stream may be closed")]
    InputClosed,

    #[error("Terminal I/O failed: {0}")]
    Io(#[from] io::Error),

    #[error("Background interaction task failed: {0}")]
    Worker(#[from] tokio::task::JoinError),
}

#[async_trait]
pub trait UserInteraction: Send + Sync {
    async fn ask_question(&self, question: UserQuestion) -> Result<UserAnswer, InteractionError>;

    async fn request_approval(
        &self,
        request: ApprovalRequest,
    ) -> Result<ApprovalDecision, InteractionError>;
}
