use std::{
    future::Future,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

use anyhow::{Result, anyhow};

use crate::runtime::{
    audit::{AuditEventType, AuditLog},
    context::ToolExecutionContext,
    policy::{ApprovalMode, ToolPolicy},
};

#[derive(Clone)]
pub struct ToolPipeline {
    audit_log: AuditLog,
    next_execution_id: Arc<AtomicU64>,
}

impl Default for ToolPipeline {
    fn default() -> Self {
        Self {
            audit_log: AuditLog::default(),
            next_execution_id: Arc::new(AtomicU64::new(1)),
        }
    }
}

impl ToolPipeline {
    pub fn new(audit_log: AuditLog) -> Self {
        Self {
            audit_log,
            next_execution_id: Arc::new(AtomicU64::new(1)),
        }
    }

    pub fn audit_log(&self) -> AuditLog {
        self.audit_log.clone()
    }

    pub async fn execute<F, Fut>(
        &self,
        tool_name: &str,
        policy: Option<ToolPolicy>,
        operation: F,
    ) -> Result<String>
    where
        F: FnOnce() -> Fut + Send,
        Fut: Future<Output = Result<String>> + Send,
    {
        let execution_id = self.next_execution_id.fetch_add(1, Ordering::Relaxed);

        let context = ToolExecutionContext::new(execution_id, tool_name.to_string());

        self.audit_log
            .append(&context, AuditEventType::Started)
            .await;

        let timer = Instant::now();

        let result = match policy {
            // No policy means the tool was not registered
            None => Err(anyhow!("Unknown or unregistered tool: {tool_name}")),

            Some(policy) => match policy.validate() {
                Err(reason) => Err(anyhow!("Execution blocked: invalid tool policy: {reason}")),

                // Never execute a tool requiring mandatory approva;, until the central approval hook is implemented.
                Ok(()) if policy.approval == ApprovalMode::Always => Err(anyhow!(
                    "Execution blocked: explicit approval is required, \
                        but the central approval hook is not connected yet"
                )),

                Ok(()) => operation().await,
            },
        };

        let duration_ms = u64::try_from(timer.elapsed().as_millis()).unwrap_or(u64::MAX);

        match &result {
            Ok(_) => {
                self.audit_log
                    .append(&context, AuditEventType::Succeeded { duration_ms })
                    .await;
            }

            Err(error) => {
                self.audit_log
                    .append(
                        &context,
                        AuditEventType::Failed {
                            duration_ms,
                            error: format!("{error:#}"),
                        },
                    )
                    .await;
            }
        }

        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::runtime::AuditEventType;

    #[tokio::test]
    async fn successful_execution_is_audited() {
        let pipeline = ToolPipeline::default();

        let result = pipeline
            .execute("test_tool", Some(ToolPolicy::utility()), || async {
                Ok("Hello from Goldy".to_string())
            })
            .await
            .unwrap();

        assert_eq!(result, "Hello from Goldy");

        let events = pipeline.audit_log().events().await;

        assert_eq!(events.len(), 2);
        assert_eq!(events[0].execution_id, events[1].execution_id);

        assert!(matches!(events[0].kind, AuditEventType::Started));

        assert!(matches!(events[1].kind, AuditEventType::Succeeded { .. }));
    }

    #[tokio::test]
    async fn failed_execution_is_audited() {
        let pipeline = ToolPipeline::default();

        let result = pipeline
            .execute("failing_tool", Some(ToolPolicy::utility()), || async {
                anyhow::bail!("Intentional test failure");
            })
            .await;

        assert!(result.is_err());

        let events = pipeline.audit_log().events().await;

        assert_eq!(events.len(), 2);

        assert!(matches!(events[0].kind, AuditEventType::Started));

        assert!(matches!(events[1].kind, AuditEventType::Failed { .. }));
    }

    #[tokio::test]
    async fn each_execution_gets_a_unique_id() {
        let pipeline = ToolPipeline::default();

        let _ = pipeline
            .execute("tool_one", Some(ToolPolicy::utility()), || async {
                Ok("one".to_string())
            })
            .await;

        let _ = pipeline
            .execute("tool_two", Some(ToolPolicy::utility()), || async {
                Ok("one".to_string())
            })
            .await;

        let events = pipeline.audit_log().events().await;

        assert_eq!(events.len(), 4);

        assert_ne!(events[0].execution_id, events[2].execution_id);
    }

    #[tokio::test]
    async fn unknown_tool_attempt_is_audited() {
        let pipeline = ToolPipeline::default();

        let result = pipeline
            .execute("unknown_tool", None, || async {
                Ok("This should never execute".to_string())
            })
            .await;

        assert!(result.is_err());

        let events = pipeline.audit_log().events().await;

        assert_eq!(events.len(), 2);

        assert!(matches!(events[0].kind, AuditEventType::Started));

        assert!(matches!(events[1].kind, AuditEventType::Failed { .. }));
    }
}
