use std::io::{self, Write};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use thiserror::Error;

use crate::tools::Tool;



#[derive(Debug, Deserialize)]
pub struct AskUserArgs{
    pub question: String,
    pub choices: Option<Vec<String>>,
}


#[derive(Debug, Serialize)]
pub struct AskUserOutput {
    pub answer: String,
    pub selected_choice: Option<String>,
}
#[derive(Debug, Error)]
pub enum AskUserError {
    #[error("Failed to read user input: {0}")]
    Io(#[from] io::Error),

    #[error("Interactive input task failed: {0}")]
    Worker(#[from] tokio::task::JoinError),

    #[error("No input received. The input stream may be closed.")]
    InputClosed,

    #[error("Question cannot be empty.")]
    EmptyQuestion,

    #[error("A maximum of 10 choices is supported.")]
    TooManyChoices,
}

pub struct AskUserTool;

#[async_trait]
impl Tool for AskUserTool {
    type Args = AskUserArgs;
    type Output = AskUserOutput;
    type Error = AskUserError;


    fn name(&self) -> &'static str{
        "ask_user"
    }

    fn description(&self) -> &'static str {
        "Ask the user a question when clarification, preferences, or missing information are needed. \
         You may optionally provide choices. Do not use this tool as the security approval mechanism \
         for sensitive operations; runtime permission policies handle those."
    }

    fn parameters(&self) -> Value{
        json!({
            "type": "object",
            "properties": {
                "question": {
                    "type": "string",
                    "description": "The question to ask the user."
                },
                "choices": {
                    "type": "array",
                    "items": {
                        "type": "string"
                    },
                    "maxItems": 10,
                    "description": "Optional choices the user can select."
                }
            },
            "required": ["question"],
            "additionalProperties": false
        })
    }


    async fn call( &self, args: Self::Args ) -> Result<Self::Output, Self::Error> {

        if args.question.trim().is_empty() {
            return Err(AskUserError::EmptyQuestion);
        }

        let choices = args.choices.unwrap_or_default();

        if choices.len() > 10 {
            return Err(AskUserError::TooManyChoices);
        }

        let question = args.question;
        let display_choices = choices.clone();

        let answer = tokio::task::spawn_blocking(move || {
            let mut stdout = io::stdout().lock();

            writeln!(stdout, "\nGoldy needs your input:")?;
            writeln!(stdout, "{}", question)?;

            for (index, choice) in display_choices.iter().enumerate() {
                writeln!(stdout, "{}. {}", index + 1, choice)?;
            }

            write!(stdout, "> ")?;
            stdout.flush()?;

            let mut answer = String::new();

            let bytes = io::stdin().read_line(&mut answer)?;

            if bytes == 0 {
                return Err(AskUserError::InputClosed);
            }

            Ok::<String, AskUserError>(answer.trim().to_string())

        })
        .await??;

        let selected_choice = answer
            .parse::<usize>()
            .ok()
            .and_then(|number| number.checked_sub(1))
            .and_then(|index| choices.get(index))
            .cloned()
            .or_else(|| {
                choices
                    .iter()
                    .find(|choice| choice.eq_ignore_ascii_case(&answer))
                    .cloned()
            });


        Ok(AskUserOutput {
            answer,
            selected_choice,
        })
    }
}