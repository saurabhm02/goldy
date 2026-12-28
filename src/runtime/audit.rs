use std::{default, sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
}};

use chrono::{DateTime, Utc};
use tokio::sync::Mutex;

use crate::runtime::context::ToolExecutionContext;



#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuditEventType{
    Started,

    Succeeded {
        duration_ms: u64
    },

    Failed{
        duration_ms: u64,
        error: String
    }
}

#[derive(Debug, Clone)]
pub struct AuditEvent{
    pub sequence: u64,
    pub execution_id: u64,
    pub tool_name: String,
    pub timestamp: DateTime<Utc>,
    pub kind: AuditEventType,
}


#[derive(Clone)]
pub struct AuditLog {
    events: Arc<Mutex<Vec<AuditEvent>>>,
    next_sequence: Arc<AtomicU64>,
}

impl Default for AuditLog {
    fn default() -> Self {
        Self {
            events: Arc::new(Mutex::new(Vec::new())),
            next_sequence: Arc::new(AtomicU64::new(1)),
        }
    }
}

impl AuditLog {
    pub async fn append(&self, context: &ToolExecutionContext, kind: AuditEventType){
        let mut events = self.events.lock().await;

        let sequence = self.next_sequence.fetch_add(1, Ordering::Relaxed);

        let event = AuditEvent{
            sequence,
            execution_id: context.execution_id,
            tool_name: context.tool_name.clone(),
            timestamp: Utc::now(),
            kind,
        };

        events.push(event);
    }

    pub async fn events(&self) -> Vec<AuditEvent>{
        self.events.lock().await.clone()
    }

}