use crate::runtime::ToolPolicy;
use std::sync::Arc;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thiserror::Error;

use crate::interaction::{InteractionError, UserInteraction, UserQuestion};

use crate::tools::Tool;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AskUserArgs {
    pub question: String,
    pub choices: Option<Vec<String>>,
}

#[derive(Debug, Serialize)]
pub struct AskUserOutput {
    pub answer: String,
    pub selected_choice: Option<String>,
}
pub struct AskUserTool {
    interaction: Arc<dyn UserInteraction>,
}

#[derive(Debug, Error)]
pub enum AskUserError {
    #[error("Question cannot be empty")]
    EmptyQuestion,

    #[error("A maximum of 10 choices is supported")]
    TooManyChoices,

    #[error(transparent)]
    Interaction(#[from] InteractionError),
}

impl AskUserTool {
    pub fn new(interaction: Arc<dyn UserInteraction>) -> Self {
        Self { interaction }
    }
}

#[async_trait]
impl Tool for AskUserTool {
    type Args = AskUserArgs;
    type Output = AskUserOutput;
    type Error = AskUserError;

    fn name(&self) -> &'static str {
        "ask_user"
    }

    fn description(&self) -> &'static str {
        "Ask the user a question when clarification or missing information is needed. \
         Optionally provide choices. Do not use this tool to authorize sensitive actions."
    }

    fn parameters(&self) -> Value {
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
                    "description": "Optional choices for the user."
                }
            },
            "required": ["question"],
            "additionalProperties": false
        })
    }

    fn policy(&self) -> ToolPolicy {
        ToolPolicy::utility()
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        if args.question.trim().is_empty() {
            return Err(AskUserError::EmptyQuestion);
        }

        let choices = args.choices.unwrap_or_default();

        if choices.len() > 10 {
            return Err(AskUserError::TooManyChoices);
        }

        let response = self
            .interaction
            .ask_question(UserQuestion {
                question: args.question,
                choices,
            })
            .await?;

        Ok(AskUserOutput {
            answer: response.answer,
            selected_choice: response.selected_choice,
        })
    }
}
