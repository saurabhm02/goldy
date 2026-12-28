use std::collections::HashMap;

use anyhow::{anyhow, Context, Result};
use async_openai::types::chat::{
    ChatCompletionTool,
    ChatCompletionTools,
    FunctionObjectArgs,
};
use async_trait::async_trait;
use serde_json::Value;

use crate::{
    runtime::{AuditLog, ToolPipeline},
    tools::Tool,
};

#[async_trait]
trait ErasedTool: Send + Sync {
    fn defination(&self) -> Result<ChatCompletionTools>;

    async fn execute(&self, raw_args: &str) -> Result<String>;
}

struct ToolAdapter<T>(T);

#[async_trait]
impl<T: Tool> ErasedTool for ToolAdapter<T> {
    fn defination(&self) -> Result<ChatCompletionTools> {
        let function = FunctionObjectArgs::default()
            .name(self.0.name())
            .description(self.0.description())
            .parameters(self.0.parameters())
            .build()?;

        Ok(ChatCompletionTools::Function(ChatCompletionTool {
            function,
        }))
    }

    async fn execute(&self, raw_args: &str) -> Result<String> {
        let args: T::Args = serde_json::from_str(raw_args).context("Invalid tool arguments")?;

        let output = self.0.call(args).await.map_err(anyhow::Error::new)?;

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

        let adapter = ToolAdapter(tool);

        self.tools.insert(name, Box::new(adapter));

        Ok(())
    }

    pub fn definations(&self) -> Result<Vec<ChatCompletionTools>> {
        self.tools.values().map(|tool| tool.defination()).collect()
    }


    pub async fn execute( &self, name: &str, raw_args: &str ) -> Result<String> {
        let pipeline = self.pipeline.clone();
        let tools = &self.tools;

        pipeline
            .execute(name, || async {
                let tool = tools
                    .get(name)
                    .ok_or_else(|| anyhow!("Unknown tool: {name}"))?;

                tool.execute(raw_args).await
            })
            .await
    }

    pub fn audit_log(&self) -> AuditLog {
        self.pipeline.audit_log()
    }
}