use std::sync::{Arc, Mutex};

use serde_json::json;

use super::context::strip_forged_tool_markers;
use crate::events::bus::LumardEvent;
use crate::server::{publish_event, SharedState};

/// One LLM round of a voice turn: the model's text is cut into sentences as
/// it streams in and each finished sentence goes out as `assistant.sentence`,
/// so lumard-ear can start talking before the round (and the tools after
/// it) are done. `finish` releases the last, unterminated sentence.
pub(super) struct SpokenRound {
    pub(super) sink: crate::llm::TextSink,
    splitter: Arc<Mutex<crate::speech_text::SentenceSplitter>>,
    state: SharedState,
    session_id: String,
}

impl SpokenRound {
    pub(super) fn new(state: &SharedState, session_id: &str) -> Self {
        let splitter = Arc::new(Mutex::new(crate::speech_text::SentenceSplitter::default()));
        let sink = {
            let (state, session_id, splitter) =
                (state.clone(), session_id.to_string(), splitter.clone());
            crate::llm::TextSink::new(move |text| {
                let sentences = splitter.lock().expect("splitter mutex poisoned").push(text);
                for sentence in sentences {
                    publish_sentence(&state, &session_id, &sentence);
                }
            })
        };
        SpokenRound {
            sink,
            splitter,
            state: state.clone(),
            session_id: session_id.to_string(),
        }
    }

    pub(super) fn finish(&self) {
        let tail = self
            .splitter
            .lock()
            .expect("splitter mutex poisoned")
            .flush();
        if let Some(tail) = tail {
            publish_sentence(&self.state, &self.session_id, &tail);
        }
    }
}

pub(super) fn publish_sentence(state: &SharedState, session_id: &str, sentence: &str) {
    let sentence = strip_forged_tool_markers(sentence);
    if sentence.trim().is_empty() {
        return;
    }
    publish_event(
        state,
        LumardEvent::new(
            "assistant.sentence",
            Some(session_id.to_string()),
            json!({ "text": sentence }),
        ),
    );
}
