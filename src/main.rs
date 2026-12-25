mod agent;
mod llm;
mod skills;
mod tools;
mod prompts;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Error;
use async_openai::types::chat::{ChatCompletionRequestMessage, ChatCompletionRequestSystemMessageArgs, ChatCompletionRequestUserMessageArgs};
use tracing_subscriber::{EnvFilter, registry};

use crate::llm::LLMClient;
use crate::prompts::system::system_prompt;
use crate::skills::Skill;

use crate::tools::ask_user::AskUserTool;
use crate::tools::{
    registry::ToolRegistry,
    fs_policy::ApprovedRoots,

    current_time::GetCurrentTimeTool,
    list_directory::ListDirectoryTool,
    read_file::ReadFileTool,
    search_files::SearchFilesTool,
    invoke_skill::InvokeSkillTool,
};



#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let query: &str = "what do you think of inference engineering, like how to learn these and get a good job of it?";

    let user_msg: ChatCompletionRequestMessage = ChatCompletionRequestUserMessageArgs::default()
            .content(query.to_string())
            .build()?
            .into();

    // Keep your existing Goldy system prompt here.

    let sys_msg: ChatCompletionRequestMessage = ChatCompletionRequestSystemMessageArgs::default()
            .content(system_prompt.to_string())
            .build()?
            .into();

    let messages = vec![sys_msg, user_msg];

    // 1. Workspace where we are at, or where it should run
    let workspace = std::env::var("AGENT_WORKSPACE")
        .map(PathBuf::from)
        .unwrap_or(std::env::current_dir()?.join("AgentWorkspace"));

    std::fs::create_dir_all(&workspace)?;


    // 2. defautl approved filesystem roots
    let approved_roots =
        ApprovedRoots::new(vec![workspace.clone()])?;

    // 3. registring skills
    let mut skill_map = HashMap::new();

    skill_map.insert(
        "inference-engineering".to_string(),
        Skill {
            description: "Inference engineering learning instructions".to_string(),
            content: "Use this skill when helping with LLM inference engineering. \
                      Explain systems concepts with practical Rust examples."
                .to_string(),
        },
    );

    let skills = Arc::new(skill_map);

    // 4. register tools
    let mut registry = ToolRegistry::new();

    registry.register(GetCurrentTimeTool)?;
    registry.register(ListDirectoryTool::new(approved_roots.clone()))?;
    registry.register(ReadFileTool::new(approved_roots.clone()))?;
    registry.register(SearchFilesTool::new(approved_roots.clone()))?;

    registry.register(InvokeSkillTool::new(skills))?;

    registry.register(AskUserTool)?;

    // 5. Initializing the LLM instance
    let llm = LLMClient::new(
        "openrouter/free".to_string(),
        None,
        None,
    );

    // 6. run agent
    let answer = agent::run(&llm, &registry, messages).await?;

    println!("\nGoldy:\n{answer}");

    Ok(())
}