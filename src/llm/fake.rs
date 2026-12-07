use std::collections::VecDeque;
use std::sync::Mutex;

use serde_json::Value;

use super::{LlmClient, LlmError, LlmFuture, Prompt};

pub struct Scripted {
    replies: Mutex<VecDeque<Result<Value, LlmError>>>,
}

impl Scripted {
    pub fn new(replies: impl IntoIterator<Item = Result<Value, LlmError>>) -> Self {
        Self {
            replies: Mutex::new(replies.into_iter().collect()),
        }
    }
}

impl LlmClient for Scripted {
    fn complete<'a>(&'a self, _prompt: &'a Prompt) -> LlmFuture<'a> {
        let next = self
            .replies
            .lock()
            .ok()
            .and_then(|mut replies| replies.pop_front());
        Box::pin(async move {
            next.unwrap_or_else(|| Err(LlmError::Transport("script ran out".to_owned())))
        })
    }
}
