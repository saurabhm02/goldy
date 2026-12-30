use std::convert::Infallible;

use async_trait::async_trait;
use chrono::{Local, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{runtime::ToolPolicy, tools::Tool};

#[derive(Debug, Deserialize)]
pub struct EmptyArgs {}

#[derive(Debug, Serialize)]
pub struct CurrentTimeOutput {
    pub local_datetime: String,
    pub utc_datetime: String,
    pub unix_timestamp: i64,
}

pub struct GetCurrentTimeTool;

#[async_trait]
impl Tool for GetCurrentTimeTool {
    type Args = EmptyArgs;
    type Output = CurrentTimeOutput;
    type Error = Infallible;

    fn name(&self) -> &'static str {
        "get_current_time"
    }

    fn description(&self) -> &'static str {
        "Get the current local date and time, UTC date and time, and Unix timestamp."
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {},
            "required": [],
            "additionalProperties": false
        })
    }

    fn policy(&self) -> ToolPolicy {
        ToolPolicy::utility()
    }

    async fn call(&self, _args: Self::Args) -> Result<Self::Output, Self::Error> {
        let local_time = Local::now();
        let utc_now = Utc::now();

        Ok(CurrentTimeOutput {
            local_datetime: local_time.to_rfc3339(),
            utc_datetime: utc_now.to_rfc3339(),
            unix_timestamp: local_time.timestamp(),
        })
    }
}
