use anyhow::{Result, bail};
use async_openai::types::chat::{ ChatCompletionMessageToolCalls, ChatCompletionRequestAssistantMessageArgs, ChatCompletionRequestMessage, ChatCompletionRequestToolMessage};
use tracing::{info, warn};

use crate::{llm::LLMClient, tools::registry::ToolRegistry};



pub async fn run(llm: &LLMClient, registry: &ToolRegistry, mut messages: Vec<ChatCompletionRequestMessage>) -> Result<String>{
    let max_turn = std::env::var("MAX_TURN").ok().and_then(|v| v.parse().ok()).unwrap_or(100);
    for turn in 0..max_turn {

        info!(turn, "starting agent turn");



        let definations = registry.definations()?;


        let res = llm.query(messages.clone(), definations).await?;;

        let tool_calls = res.tool_calls.clone().unwrap_or_default();
        if tool_calls.is_empty(){
            let ans = res.content.unwrap_or_default();
            info!(
                turn,
                "Agent completed"
            );
            return Ok(ans);
        }
        info!(
            tool_count = tool_calls.len(),
            "Model requested tools"
        );


        let mut assisteant_builder = ChatCompletionRequestAssistantMessageArgs::default();

        if let Some(content) = res.content.clone() {
            assisteant_builder.content(content);
        }
        
        if let Some(tool_calls) = &res.tool_calls {
            assisteant_builder.tool_calls(tool_calls.clone());
        }

        messages.push(assisteant_builder.build()?.into());

        for tc in tool_calls{
            match tc {
                ChatCompletionMessageToolCalls::Function(call) => {
                    let tool_name = call.function.name;
                    let args = call.function.arguments;

                    info!(
                        tool = %tool_name,
                        arguments = %args,
                        "Executing tool"
                    );

                    let res = match registry.execute(&tool_name, &args).await {
                        Ok(output) => output,
                        Err(error) => {
                            warn!( tool = %tool_name, error = %error, "Tool execution failed");

                            format!( "Tool execution failed: {error:#}" )
                        }
                    };

                    info!(tool = %tool_name, result_length = %&res.len(), "Tool execution Completed");

                    let tool_message = ChatCompletionRequestToolMessage {
                        content: res.into(),
                        tool_call_id: call.id
                    };

                    messages.push(ChatCompletionRequestMessage::Tool(tool_message));
                }
                ChatCompletionMessageToolCalls::Custom(_) => {

                    bail!(
                        "Custom tool calls are not supported yet"
                    );
                }
            }
        }
    }
    anyhow::bail!("Agent exceeded the maximum number of turns: {max_turn}")
}

