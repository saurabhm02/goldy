use std::collections::HashMap;

use anyhow::{Context, Result, anyhow};
use async_openai::types::chat::{ChatCompletionTool, ChatCompletionTools, FunctionObjectArgs};
use async_trait::async_trait;
use serde_json::Value;

use crate::{
    runtime::{AuditLog, ToolPipeline, ToolPolicy},
    tools::Tool,
};

#[async_trait]
trait ErasedTool: Send + Sync {
    fn defination(&self) -> Result<ChatCompletionTools>;

    fn policy(&self) -> ToolPolicy;

    async fn execute(&self, raw_args: &str) -> Result<String>;
}

struct ToolAdapter<T> {
    tool: T,
    policy: ToolPolicy,
}

#[async_trait]
impl<T: Tool> ErasedTool for ToolAdapter<T> {
    fn defination(&self) -> Result<ChatCompletionTools> {
        let function = FunctionObjectArgs::default()
            .name(self.tool.name())
            .description(self.tool.description())
            .parameters(self.tool.parameters())
            .build()?;

        Ok(ChatCompletionTools::Function(ChatCompletionTool {
            function,
        }))
    }

    fn policy(&self) -> ToolPolicy {
        self.policy
    }

    async fn execute(&self, raw_args: &str) -> Result<String> {
        let args: T::Args = serde_json::from_str(raw_args).context("Invalid tool arguments")?;

        let output = self.tool.call(args).await.map_err(anyhow::Error::new)?;

        let value = serde_json::to_value(output)?;

        match value {
            Value::String(text) => Ok(text),
            other => Ok(other.to_string()),
        }
    }
}

#[derive(Default)]
pub struct ToolRegistry {
    tools: HashMap<String, Box<dyn ErasedTool>>,
    pipeline: ToolPipeline,
}

impl ToolRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register<T: Tool>(&mut self, tool: T) -> Result<()> {
        let name = tool.name().to_string();

        if self.tools.contains_key(&name) {
            return Err(anyhow!("Tool already registered: {name}"));
        }

        let policy = tool.policy();

        policy
            .validate()
            .map_err(|reason| anyhow!("Invalid policy for tool {name}: {reason}"))?;

        let adapter = ToolAdapter { tool, policy };

        self.tools.insert(name, Box::new(adapter));

        Ok(())
    }

    pub fn definations(&self) -> Result<Vec<ChatCompletionTools>> {
        self.tools.values().map(|tool| tool.defination()).collect()
    }

    pub async fn execute(&self, name: &str, raw_args: &str) -> Result<String> {
        let tool = self.tools.get(name).map(|tool| tool.as_ref());

        let policy = tool.map(|registered_tool| registered_tool.policy());

        self.pipeline
            .execute(name, policy, || async move {
                let tool = tool.ok_or_else(|| anyhow!("Unknown tool: {name}"))?;

                tool.execute(raw_args).await
            })
            .await
    }

    pub fn audit_log(&self) -> AuditLog {
        self.pipeline.audit_log()
    }
}
