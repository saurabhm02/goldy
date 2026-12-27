use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use thiserror::Error;
use tokio::sync::Mutex;

use crate::interaction::{
    self, ApprovalDecision, ApprovalRequest, InteractionError, UserInteraction,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalOutcome {
    Approved,
    Denied,
    Cancelled,
    InteractionFailed,
}

#[derive(Debug, Clone)]
pub struct ApprovalRecord {
    pub id: u64,
    pub action: String,
    pub target: Option<String>,
    pub reason: String,
    pub outcome: ApprovalOutcome,
}

#[derive(Debug, Error)]
pub enum ApprovalManagerError {
    #[error("Approval action cannot be empty")]
    EmptyAction,

    #[error("Approval reason cannot be empty")]
    EmptyReason,

    #[error("User interaction failed: {0}")]
    Interaction(#[from] InteractionError),
}

#[derive(Clone)]
pub struct ApprovalManager {
    interaction: Arc<dyn UserInteraction>,
    next_request_id: Arc<AtomicU64>,
    records: Arc<Mutex<Vec<ApprovalRecord>>>,
}

impl ApprovalManager {
    pub fn new(interaction: Arc<dyn UserInteraction>) -> Self {
        Self {
            interaction,
            next_request_id: Arc::new(AtomicU64::new(1)),
            records: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub async fn request_approval(
        &self,
        request: ApprovalRequest,
    ) -> Result<ApprovalRecord, ApprovalManagerError> {
        if request.action.trim().is_empty() {
            return Err(ApprovalManagerError::EmptyAction);
        }

        if request.reason.trim().is_empty() {
            return Err(ApprovalManagerError::EmptyReason);
        }

        let request_id = self.next_request_id.fetch_add(1, Ordering::Relaxed);

        let decision = self.interaction.request_approval(request.clone()).await;

        let outcome = match decision {
            Ok(ApprovalDecision::Approved) => ApprovalOutcome::Approved,
            Ok(ApprovalDecision::Cancelled) => ApprovalOutcome::Cancelled,
            Ok(ApprovalDecision::Denied) => ApprovalOutcome::Denied,

            Err(error) => {
                let record = ApprovalRecord {
                    id: request_id,
                    action: request.action,
                    target: request.target,
                    reason: request.reason,
                    outcome: ApprovalOutcome::InteractionFailed,
                };

                self.records.lock().await.push(record);

                return Err(ApprovalManagerError::Interaction(error));
            }
        };

        let record = ApprovalRecord {
            id: request_id,
            action: request.action,
            target: request.target,
            reason: request.reason,
            outcome,
        };

        self.records.lock().await.push(record.clone());

        Ok(record)
    }

    pub async fn list_records(&self) -> Vec<ApprovalRecord> {
        let mut records = self.records.lock().await.clone();

        records.sort_by_key(|record| record.id);

        records
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use async_trait::async_trait;

    use crate::interaction::{UserAnswer, UserQuestion};

    #[derive(Clone, Copy)]
    enum FakeResponse {
        Decision(ApprovalDecision),
        Fail,
    }

    struct FakeInteraction {
        response: FakeResponse,
    }

    #[async_trait]
    impl UserInteraction for FakeInteraction {
        async fn ask_question(
            &self,
            _question: UserQuestion,
        ) -> Result<UserAnswer, InteractionError> {
            Ok(UserAnswer {
                answer: "test answer".to_string(),
                selected_choice: None,
            })
        }

        async fn request_approval(
            &self,
            _request: ApprovalRequest,
        ) -> Result<ApprovalDecision, InteractionError> {
            match self.response {
                FakeResponse::Decision(decision) => Ok(decision),
                FakeResponse::Fail => Err(InteractionError::InputClosed),
            }
        }
    }

    fn make_request() -> ApprovalRequest {
        ApprovalRequest {
            action: "Read directory".to_string(),
            target: Some("/Users/test/Downloads".to_string()),
            reason: "The user requested a file listing".to_string(),
        }
    }

    fn create_manager(response: FakeResponse) -> ApprovalManager {
        let interaction = Arc::new(FakeInteraction { response });

        ApprovalManager::new(interaction)
    }

    #[tokio::test]
    async fn approved_request_is_recorded() {
        let manager = create_manager(FakeResponse::Decision(ApprovalDecision::Approved));

        let record = manager.request_approval(make_request()).await.unwrap();

        assert_eq!(record.id, 1);
        assert_eq!(record.outcome, ApprovalOutcome::Approved);

        let records = manager.list_records().await;

        assert_eq!(records.len(), 1);
        assert_eq!(records[0].outcome, ApprovalOutcome::Approved);
    }

    #[tokio::test]
    async fn denied_request_is_recorded() {
        let manager = create_manager(FakeResponse::Decision(ApprovalDecision::Denied));

        let record = manager.request_approval(make_request()).await.unwrap();

        assert_eq!(record.outcome, ApprovalOutcome::Denied);
    }

    #[tokio::test]
    async fn cancelled_request_is_recorded() {
        let manager = create_manager(FakeResponse::Decision(ApprovalDecision::Cancelled));

        let record = manager.request_approval(make_request()).await.unwrap();

        assert_eq!(record.outcome, ApprovalOutcome::Cancelled);
    }

    #[tokio::test]
    async fn interaction_failure_is_recorded_and_returns_error() {
        let manager = create_manager(FakeResponse::Fail);

        let result = manager.request_approval(make_request()).await;

        assert!(matches!(
            result,
            Err(ApprovalManagerError::Interaction(
                InteractionError::InputClosed
            ))
        ));

        let records = manager.list_records().await;

        assert_eq!(records.len(), 1);

        assert_eq!(records[0].outcome, ApprovalOutcome::InteractionFailed);
    }

    #[tokio::test]
    async fn empty_action_is_rejected() {
        let manager = create_manager(FakeResponse::Decision(ApprovalDecision::Approved));

        let mut request = make_request();
        request.action.clear();

        let result = manager.request_approval(request).await;

        assert!(matches!(result, Err(ApprovalManagerError::EmptyAction)));
    }

    #[tokio::test]
    async fn empty_reason_is_rejected() {
        let manager = create_manager(FakeResponse::Decision(ApprovalDecision::Approved));

        let mut request = make_request();
        request.reason.clear();

        let result = manager.request_approval(request).await;

        assert!(matches!(result, Err(ApprovalManagerError::EmptyReason)));
    }
}
