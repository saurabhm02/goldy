use std::{
    io::{self, Write},
    sync::Arc,
};

use async_trait::async_trait;
use tokio::sync::Mutex;

use crate::interaction::provider::{
    ApprovalDecision, ApprovalRequest, InteractionError, UserAnswer, UserInteraction, UserQuestion,
};

#[derive(Clone)]
pub struct TerminalInteraction {
    prompt_lock: Arc<Mutex<()>>,
}

impl Default for TerminalInteraction {
    fn default() -> Self {
        Self {
            prompt_lock: Arc::new(Mutex::new(())),
        }
    }
}

impl TerminalInteraction {
    async fn run_prompt<T, F>(&self, operation: F) -> Result<T, InteractionError>
    where
        T: Send + 'static,
        F: FnOnce() -> Result<T, InteractionError> + Send + 'static,
    {
        let _guard = self.prompt_lock.lock().await;

        tokio::task::spawn_blocking(operation).await?
    }
}

/// Read one line from the terminal.
fn read_terminal_line() -> Result<String, InteractionError> {
    let mut input = String::new();

    let bytes = io::stdin().read_line(&mut input)?;

    if bytes == 0 {
        return Err(InteractionError::InputClosed);
    }

    Ok(input.trim().to_string())
}

#[async_trait]
impl UserInteraction for TerminalInteraction {
    async fn ask_question(&self, question: UserQuestion) -> Result<UserAnswer, InteractionError> {
        if question.question.trim().is_empty() {
            return Err(InteractionError::EmptyQuestion);
        }

        if question.choices.len() > 10 {
            return Err(InteractionError::TooManyChoices);
        }

        self.run_prompt(move || {
            let mut stdout = io::stdout().lock();

            writeln!(stdout, "\nGoldy needs your input:")?;
            writeln!(stdout, "{}", question.question)?;

            for (index, choice) in question.choices.iter().enumerate() {
                writeln!(stdout, "{}. {}", index + 1, choice)?;
            }

            write!(stdout, "> ")?;
            stdout.flush()?;

            let answer = read_terminal_line()?;

            let selected_choice = answer
                .parse::<usize>()
                .ok()
                .and_then(|number| number.checked_sub(1))
                .and_then(|index| question.choices.get(index))
                .cloned()
                .or_else(|| {
                    question
                        .choices
                        .iter()
                        .find(|choice| choice.eq_ignore_ascii_case(&answer))
                        .cloned()
                });

            Ok(UserAnswer {
                answer,
                selected_choice,
            })
        })
        .await
    }

    async fn request_approval(
        &self,
        request: ApprovalRequest,
    ) -> Result<ApprovalDecision, InteractionError> {
        self.run_prompt(move || {
            let mut stdout = io::stdout().lock();

            writeln!(stdout, "\nGoldy requests your approval:")?;
            writeln!(stdout, "Action: {}", request.action)?;

            if let Some(target) = &request.target {
                writeln!(stdout, "Target: {}", target)?;
            }

            writeln!(stdout, "Reason: {}", request.reason)?;

            write!(stdout, "Approve? [y/N/cancel]: ")?;
            stdout.flush()?;

            let answer = read_terminal_line()?;

            let decision = match answer.to_ascii_lowercase().as_str() {
                "y" | "yes" => ApprovalDecision::Approved,
                "cancel" | "c" => ApprovalDecision::Cancelled,
                _ => ApprovalDecision::Denied,
            };

            Ok(decision)
        })
        .await
    }
}
