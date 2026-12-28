//! Who really answered on Central API (T-195). The relay notes it per run token; a chat takes it
//! when its reply ends (`chats::runs::RunForwarder`), shows it under the reply and keeps it
//! (`chats::answers`).

use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use super::route::Failure;

/// More tried models than this aren't named.
const MAX_TRIED: usize = 12;

/// A model that was asked and didn't answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tried {
    pub model: String,
    /// Follows the model's name: "said nothing for 45 seconds".
    pub why: String,
}

/// The model behind a reply, and the ones that were tried before it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnsweredBy {
    pub entry_id: String,
    pub entry_name: String,
    pub model: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tried: Vec<Tried>,
}

#[derive(Default)]
struct Turn {
    answer: AnsweredBy,
    /// The answer is to a request with tools: the agent's own, not a side request (a title).
    main: bool,
}

/// The notes of one run. Shared by the relay, which writes, and the run's owner, who takes.
#[derive(Clone, Default)]
pub struct Log(Arc<Mutex<Turn>>);

impl Log {
    fn turn(&self) -> std::sync::MutexGuard<'_, Turn> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A request was answered. An agent sends one per step: the last one with tools counts, as it
    /// wrote the reply; what was tried adds up over the steps. Called by `relay::serve`.
    pub fn answered(&self, entry: (&str, &str), model: &str, tried: Vec<Tried>, tools: bool) {
        let mut turn = self.turn();
        if turn.main && !tools {
            return;
        }
        if tools && !turn.main {
            // What a side request met isn't part of the reply.
            *turn = Turn {
                main: true,
                ..Turn::default()
            };
        }
        turn.answer.entry_id = entry.0.into();
        turn.answer.entry_name = entry.1.into();
        turn.answer.model = model.into();
        for t in tried {
            let list = &mut turn.answer.tried;
            if list.len() < MAX_TRIED && !list.iter().any(|x| x.model == t.model) {
                list.push(t);
            }
        }
    }

    /// The reply ended: who answered it, once. A model that failed one step and wrote the end is
    /// only the one that answered.
    pub fn take(&self) -> Option<AnsweredBy> {
        let mut answer = std::mem::take(&mut *self.turn()).answer;
        answer.tried.retain(|t| t.model != answer.model);
        (!answer.model.is_empty()).then_some(answer)
    }
}

/// Why a tried model didn't answer, to follow its name.
pub fn why(failure: &Failure) -> String {
    match failure {
        Failure::Silent(waited) => format!("said nothing for {} seconds", waited.as_secs()),
        Failure::Limited(_) => "was out of quota".into(),
        Failure::NoCredit => "needs credit".into(),
        Failure::Refused(_) => "refused the key".into(),
        Failure::Rejected(..) => "didn't take the request".into(),
        Failure::Unavailable(text) => {
            let text = text.to_ascii_lowercase();
            let busy = ["503", "529", "overload", "high demand"];
            if busy.iter().any(|w| text.contains(w)) {
                "was overloaded".into()
            } else {
                "failed".into()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tried(model: &str) -> Vec<Tried> {
        vec![Tried {
            model: model.into(),
            why: "failed".into(),
        }]
    }

    #[test]
    fn the_last_step_with_tools_wrote_the_reply() {
        let log = Log::default();
        log.answered(("g", "G"), "title-model", tried("side"), false);
        log.answered(("g", "G"), "a", tried("b"), true);
        log.answered(("q", "Q"), "b", tried("c"), true);
        log.answered(("g", "G"), "title-model", tried("side"), false);
        let got = log.take().unwrap();
        assert_eq!((got.entry_name.as_str(), got.model.as_str()), ("Q", "b"));
        assert_eq!(got.tried, tried("c"), "b answered in the end");
        assert_eq!(log.take(), None, "the next reply starts afresh");
        log.answered(("g", "G"), "a", Vec::new(), false);
        assert_eq!(log.take().unwrap().model, "a");
    }
}
