use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;

use serde::Deserialize;

use serde_json::{json, Value};

use thiserror::Error;

use crate::skills::Skill;

use super::Tool;


// Arguments from the model.
#[derive(Debug, Deserialize)]
pub struct InvokeSkillArgs {
    pub name: String,
}


// Errors.
#[derive(Debug, Error)]
pub enum InvokeSkillError {

    #[error("Skill not found: {0}")]
    NotFound(String),
}


// The tool stores access to available skills.
pub struct InvokeSkillTool {
    skills: Arc<HashMap<String, Skill>>,
}


impl InvokeSkillTool {

    pub fn new(
        skills: Arc<HashMap<String, Skill>>,
    ) -> Self {

        Self {
            skills,
        }
    }
}


#[async_trait]
impl Tool for InvokeSkillTool {

    type Args = InvokeSkillArgs;

    type Output = String;

    type Error = InvokeSkillError;


    fn name(&self) -> &'static str {
        "invoke_skill"
    }


    fn description(&self) -> &'static str {
        "Load the complete instructions of an available skill by its name."
    }


    fn parameters(&self) -> Value {

        json!({
            "type": "object",

            "properties": {
                "name": {
                    "type": "string",
                    "description": "Name of the skill to load"
                }
            },

            "required": ["name"],

            "additionalProperties": false
        })
    }


    async fn call(
        &self,
        args: Self::Args,
    ) -> Result<Self::Output, Self::Error> {

        let skill = self.skills
            .get(&args.name)
            .ok_or_else(|| {
                InvokeSkillError::NotFound(args.name.clone())
            })?;


        Ok(format!(
            "Skill: {}\n\nInstructions:\n{}",
            args.name,
            skill.content
        ))
    }
}