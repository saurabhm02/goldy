mod agent;
mod approval;
mod interaction;
mod llm;
mod permissions;
mod prompts;
mod services;
mod skills;
mod tools;
mod runtime;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Error;
use async_openai::types::chat::{
    ChatCompletionRequestMessage, ChatCompletionRequestSystemMessageArgs,
    ChatCompletionRequestUserMessageArgs,
};
use tracing_subscriber::{EnvFilter, registry};

use crate::interaction::{TerminalInteraction, UserInteraction};
use crate::llm::LLMClient;
use crate::prompts::system::SYSTEM_PROMPT;
use crate::skills::Skill;

use crate::tools::ask_user::AskUserTool;
use crate::tools::{
    current_time::GetCurrentTimeTool, fs_policy::ApprovedRoots, invoke_skill::InvokeSkillTool,
    list_directory::ListDirectoryTool, read_file::ReadFileTool, registry::ToolRegistry,
    search_files::SearchFilesTool,
};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let query = "List the files in my AgentWorkspace directory";
    let user_msg: ChatCompletionRequestMessage = ChatCompletionRequestUserMessageArgs::default()
        .content(query.to_string())
        .build()?
        .into();

    // Build the system prompt using the currently approved directories.
    fn build_system_prompt(approved_paths: &[PathBuf]) -> String {
        let approved_paths_text = approved_paths
            .iter()
            .map(|path| format!("- {}", path.display()))
            .collect::<Vec<_>>()
            .join("\n");

        format!(
            r#"
            {SYSTEM_PROMPT}

            # Runtime Context

            Operating system: understand the os of the user

            ## Initial Filesystem Permissions

            At the beginning of this session, the following filesystem roots
            are approved:

            {approved_paths_text}

            Additional directories may be approved during the session using
            the request_filesystem_access tool.

            The result of that tool determines whether access was granted
            and which access scope was authorized.

            Never assume access was granted simply because the user said yes.
            Wait for the Rust runtime to confirm authorization.

            The Rust PermissionEngine is the final authority.
            "#
        )
    }

    // configure the agent workspace.
    let workspace = std::env::var_os("AGENT_WORKSPACE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")));

    //if it does not exist, creating it
    std::fs::create_dir_all(&workspace)?;

    // Resolve it to an absolute canonical path.
    let workspace = std::fs::canonicalize(&workspace)?;

    tracing::info!(
        workspace = %workspace.display(),
        "Agent workspace configured"
    );

    let approved_paths = vec![workspace.clone()];

    let approved_roots = ApprovedRoots::new(approved_paths.clone())?;

    let system_prompt = build_system_prompt(&approved_paths);

    let sys_msg: ChatCompletionRequestMessage = ChatCompletionRequestSystemMessageArgs::default()
        .content(system_prompt)
        .build()?
        .into();

    let messages = vec![sys_msg, user_msg];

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

    // 5. Register tools.
    let mut registry = ToolRegistry::new();

    registry.register(GetCurrentTimeTool)?;
    registry.register(ListDirectoryTool::new(approved_roots.clone()))?;
    registry.register(ReadFileTool::new(approved_roots.clone()))?;
    registry.register(SearchFilesTool::new(approved_roots.clone()))?;

    registry.register(InvokeSkillTool::new(skills))?;

    let interaction: Arc<dyn UserInteraction> = Arc::new(TerminalInteraction::default());

    registry.register(AskUserTool::new(interaction.clone()))?;

    // 6. Initializing the LLM instance.
    let llm = LLMClient::new("openrouter/free".to_string(), None, None);

    // 7. Run agent.
    let answer = agent::run(&llm, &registry, messages).await?;

    println!("\nGoldy:\n{answer}");

    Ok(())
}
