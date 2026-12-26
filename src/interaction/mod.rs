mod provider;
mod terminal;

pub use provider::{
    ApprovalDecision, ApprovalRequest, InteractionError, UserAnswer, UserInteraction, UserQuestion,
};

pub use terminal::TerminalInteraction;
