mod agent;
mod approval;
mod interaction;
mod llm;
mod permissions;
mod prompts;
mod runtime;
mod services;
mod skills;
mod tools;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_openai::types::chat::{
    ChatCompletionRequestMessage, ChatCompletionRequestSystemMessageArgs,
    ChatCompletionRequestUserMessageArgs,
};
use tracing_subscriber::EnvFilter;

use crate::approval::ApprovalManager;
use crate::interaction::{TerminalInteraction, UserInteraction};
use crate::llm::LLMClient;
use crate::prompts::system::SYSTEM_PROMPT;
use crate::services::FilesystemAccessService;
use crate::skills::Skill;

use crate::tools::ask_user::AskUserTool;
use crate::tools::request_filesystem_access::RequestFilesystemAccessTool;
use crate::tools::{
    current_time::GetCurrentTimeTool, fs_policy::ApprovedRoots, invoke_skill::InvokeSkillTool,
    list_directory::ListDirectoryTool, read_file::ReadFileTool, registry::ToolRegistry,
    search_files::SearchFilesTool,
};

fn build_system_prompt(workspace: &Path, approved_paths: &[PathBuf]) -> String {
    let approved_paths_text = approved_paths
        .iter()
        .map(|path| format!("- {}", path.display()))
        .collect::<Vec<_>>()
        .join("\n");

    let operating_system = std::env::consts::OS;

    let workspace_path = workspace.display().to_string();

    format!(
        r#"
        {SYSTEM_PROMPT}

        # Runtime Context

        Operating system: {operating_system}

        ## Initial Filesystem Permissions

        At the beginning of this session, the following filesystem roots
        are approved:

        {approved_paths_text}

        Additional directories may be approved during the session using
        the request_filesystem_access tool, when it is registered and available.

        The result of that tool determines whether access was granted
        and which access scope was authorized.

        Never assume access was granted simply because the user said yes.
        Wait for the Rust runtime to confirm authorization.

        The Rust PermissionEngine is the final authority.

        ## Workspace Navigation Rules

        The active agent workspace is exactly:

        {workspace_path}

        When the user says "workspace", "my project", or "project root",
        refer to this exact directory.

        Do not assume that there is another folder named AgentWorkspace
        inside the active workspace.

        When the user requests a named child directory:

        1. List its parent directory using list_directory.
        2. Inspect the returned directory entries.
        3. If the requested directory exists, use its full path
        with list_directory.
        4. If it does not exist, explain that it was not found.

        Do not use search_file to navigate directories.
        Use search_file for searching filenames or file contents,
        not as a replacement for directory navigation.

        Do not invent possible paths or suggest guessed locations.
        Never ask the user to identify a directory if its location
        is already established by runtime context.

        "#
    )
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let query = "List the files in my Downloads folder";
    let user_msg: ChatCompletionRequestMessage = ChatCompletionRequestUserMessageArgs::default()
        .content(query.to_string())
        .build()?
        .into();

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

    let system_prompt = build_system_prompt(&workspace, &approved_paths);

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

    // 1. Create the user interaction provider. Both ordinary questions and approval requests use this instance.
    let interaction: Arc<dyn UserInteraction> = Arc::new(TerminalInteraction::default());

    // 2. Create the ApprovalManager.
    let approval_manager = ApprovalManager::new(interaction.clone());

    // 3. Obtain a shared PermissionEngine. This is the SAME engine used by ListDirectoryTool,
    // ReadFileTool and SearchFilesTool through ApprovedRoots.
    let permission_engine = approved_roots.permission_engine();

    // 4. Create the filesystem access orchestration service.
    let filesystem_access_service =
        FilesystemAccessService::new(permission_engine, approval_manager);

    // 5. Register the model-facing filesystem permission tool.
    registry.register(RequestFilesystemAccessTool::new(filesystem_access_service))?;

    // 6. Keep the ordinary ask_user tool.
    registry.register(AskUserTool::new(interaction.clone()))?;

    // 6. Initializing the LLM instance.
    let llm = LLMClient::new("openrouter/free".to_string(), None, None);

    // 7. Run agent.
    let answer = agent::run(&llm, &registry, messages).await?;

    // Inspect the audit history generated during this agent run.
    let audit_events = registry.audit_log().events().await;

    for event in audit_events {
        tracing::info!(
            sequence = event.sequence,
            execution_id = event.execution_id,
            tool = %event.tool_name,
            timestamp = %event.timestamp,
            event = ?event.kind,
            "Tool audit event"
        );
    }

    println!("\nGoldy:\n{answer}");

    Ok(())
}
