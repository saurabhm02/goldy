
use async_openai::{
    Client, config::OpenAIConfig, types::chat::{ChatCompletionMessageToolCalls, ChatCompletionRequestAssistantMessageArgs, ChatCompletionRequestMessage, ChatCompletionResponseMessage, CreateChatCompletionRequestArgs}
};
use tracing::{debug, info, instrument};



pub struct LLMClient{
    client: Client<OpenAIConfig>,
    model: String,
}

impl LLMClient {
    pub fn new(model: impl Into<String> , base_url: Option<String>, api_key: Option<String>) -> Self {

        let mut config = OpenAIConfig::new();
        let base_url = std::env::var("AI_BASE_URL").ok().or(base_url);
        let api_key = std::env::var("AI_API_KEY").ok().or(api_key);
        let model = std::env::var("AI_MODEL").ok().or(model.into().into()).expect("model is not found");

        if let Some(ref url) = base_url {
            config = config.with_api_base(url);
        }
        if let Some(ref key) = api_key {
            config = config.with_api_key(key);
        }
        info!(model = %model, has_base_url = base_url.is_some(), "LLM Client initialized!");

        Self { client: Client::with_config(config), model: model.into() }
    }



    #[instrument(skip(self, messages), fields(model = %self.model, msg_count = messages.len()))]
    pub async fn query(&self,  messages: Vec<ChatCompletionRequestMessage>) -> anyhow::Result<ChatCompletionResponseMessage> {
        let mut req = CreateChatCompletionRequestArgs::default();

        req.model(&self.model).messages(messages);
        // println!("req: {:?}", req);

        let res = self.client
                                                    .chat()
                                                    .create(req.build()?)
                                                    .await?;                    
        let message = res
                                                    .choices
                                                    .into_iter()
                                                    .next()
                                                    .ok_or_else(|| anyhow::anyhow!("no choices returned from the ai"))?
                                                    .message;   

        let usage = res.usage.as_ref();
        let input_tokens = usage.map_or(0, |u| u.prompt_tokens);
        let output_tokens = usage.map_or(0, |u| u.completion_tokens);

        info!(
            resolved_model = %res.model,
            input_tokens,
            output_tokens,
            has_tool_calls = message.tool_calls.is_some(),
            "LLM completion received"
        );

        debug!(response_content = ?message.content, "Raw assistant message");
        Ok(message)
    }


    #[instrument(skip(self, messages))]
    pub async fn agent(&self, mut messages: Vec<ChatCompletionRequestMessage>) -> anyhow::Result<String> {

        let max_turn = std::env::var("MAX_TURN").ok().and_then(|v| v.parse().ok()).unwrap_or(100);
        for _ in 0..max_turn {
            let res = self.query(messages.clone()).await?;

            let mut assisteant_builder = ChatCompletionRequestAssistantMessageArgs::default();

            if let Some(connect) = &res.content {
                assisteant_builder.content(connect.clone());
            }
            if let Some(tool_calls) = &res.tool_calls {
                assisteant_builder.tool_calls(tool_calls.clone());
            }

            messages.push(assisteant_builder.build()?.into());

            if let Some(tool_calls) = &res.tool_calls {
                for tc in tool_calls {
                    if let ChatCompletionMessageToolCalls::Function(call) = tc {
                        
                    }
                }
            }


            return Ok(res.content.unwrap_or_default());
        }
        anyhow::bail!("Agent exceeded max turns ({max_turn})")
    }
}