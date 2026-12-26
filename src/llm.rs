use anyhow::{Context, Result};
use serde_json::Value;

use async_openai::{
    Client,
    config::OpenAIConfig,
    types::chat::{
        ChatCompletionRequestMessage, ChatCompletionResponseMessage, ChatCompletionTools,
        CreateChatCompletionRequestArgs,
    },
};

use tracing::{debug, info, instrument};

pub struct LLMClient {
    client: Client<OpenAIConfig>,
    model: String,
}

impl LLMClient {
    pub fn new(
        model: impl Into<String>,
        base_url: Option<String>,
        api_key: Option<String>,
    ) -> Self {
        let mut config = OpenAIConfig::new();
        let base_url = std::env::var("AI_BASE_URL").ok().or(base_url);
        let api_key = std::env::var("AI_API_KEY").ok().or(api_key);
        let model = std::env::var("AI_MODEL")
            .ok()
            .or(model.into().into())
            .expect("model is not found");

        if let Some(ref url) = base_url {
            config = config.with_api_base(url);
        }
        if let Some(ref key) = api_key {
            config = config.with_api_key(key);
        }
        info!(model = %model, has_base_url = base_url.is_some(), "LLM Client initialized!");

        Self {
            client: Client::with_config(config),
            model: model.into(),
        }
    }

    pub async fn query(
        &self,
        messages: Vec<ChatCompletionRequestMessage>,
        tools: Vec<ChatCompletionTools>,
    ) -> anyhow::Result<ChatCompletionResponseMessage> {
        self.complete(messages, Some(tools)).await
    }

    #[instrument(
        skip(self, messages, tools),
        fields(
            model = %self.model,
            msg_count = messages.len(),
            has_tools = tools.is_some()
        )
    )]
    async fn complete(
        &self,
        messages: Vec<ChatCompletionRequestMessage>,
        tools: Option<Vec<ChatCompletionTools>>,
    ) -> Result<ChatCompletionResponseMessage> {
        let mut request = CreateChatCompletionRequestArgs::default();

        request.model(&self.model).messages(messages);

        if let Some(tools) = tools {
            request.tools(tools).parallel_tool_calls(false);
        }

        let request = request.build()?;

        let response: Value = self.client.chat().create_byot(&request).await?;

        let input_tokens = response
            .pointer("/usage/prompt_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);

        let output_tokens = response
            .pointer("/usage/completion_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);

        let response_model = response
            .get("model")
            .and_then(Value::as_str)
            .unwrap_or(&self.model);

        let message_value = response
            .pointer("/choices/0/message")
            .cloned()
            .context("No assistant message found in LLM response")?;

        let message: ChatCompletionResponseMessage = serde_json::from_value(message_value)
            .context("Failed to deserialize assistant message")?;

        info!(
            response_model = %response_model,
            input_tokens,
            output_tokens,
            has_tool_calls = message.tool_calls.is_some(),
            "LLM completion received"
        );

        debug!(
            response_content = ?message.content,
            "Assistant response"
        );

        Ok(message)
    }
}
