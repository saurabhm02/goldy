use chrono::{DateTime, Utc};

#[derive(Debug, Clone)]
pub struct ToolExecutionContext {
    pub execution_id: u64,
    pub tool_name: String,
    pub started_at: DateTime<Utc>,
}

impl ToolExecutionContext {
    pub fn new(execution_id: u64, tool_name: String) -> Self {
        Self {
            execution_id,
            tool_name,
            started_at: Utc::now(),
        }
    }
}
