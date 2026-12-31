//! What was said aloud and answered at once stands in the talk like anything
//! they wrote. No model has a part in that any more.
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    /// Where it was said, also when they look elsewhere by now.
    pub scope: Scope,
    pub words: String,
    /// Empty where it was cut off before an answer.
    pub told: String,
    /// What was answered may rest on something of theirs.
    pub private: bool,
}

impl<H: Host + Checkpoints + 'static> RunService<H> {
    pub async fn keep(&self, said: Said) -> Result<Key> {
        let request = Request {
            spoken: false,
            does: false,
            picked: None,
            words: said.words,
            typed: false,
            selected: vec![],
            beside: false,
            workspace: false,
            workflows: vec![],
            before: vec![],
            after: None,
            aside: true,
        };
        require(said.told.is_empty() || safe(&said.told, speech::WRITTEN))?;
        let mut run = self.start(said.scope, request).await?;
        run.state.earlier.private = said.private;
        let shown = run.show(&said.told).await;
        let state = match run.has_answer() {
            true => TaskState::Done,
            false => TaskState::Cancelled,
        };
        run.status(state).await?;
        run.log(match state {
            TaskState::Done => Activity::Finished,
            _ => Activity::Stopped,
        });
        run.save().await?;
        shown?;
        Ok(run.key())
    }
}
