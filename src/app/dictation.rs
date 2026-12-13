//! Dictation (Telegram Desktop 7.5): the microphone's menu records speech that comes back as text in
//! the message field instead of a voice message.

use super::*;
use crate::backend::Transcript;

/// A dictation on its way back.
struct Waiting {
    peer: PeerId,
    /// The field as it was: the text goes after it.
    base: String,
    /// The server's transcription id, known from the first answer.
    id: Option<i64>,
}

#[derive(Default)]
pub(super) struct Dictation {
    /// The voice recording under way is a dictation.
    pub(super) recording: bool,
    waiting: Option<Waiting>,
}

impl Dictation {
    /// Waiting for text, to show it in the field's hint.
    pub(super) fn busy(&self, peer: PeerId) -> bool {
        self.waiting.as_ref().is_some_and(|w| w.peer == peer)
    }
}

/// Text goes after the field's own, a space between.
fn joined(base: &str, text: &str) -> String {
    let text = text.trim();
    if base.is_empty() || base.ends_with(char::is_whitespace) || text.is_empty() {
        format!("{base}{text}")
    } else {
        format!("{base} {text}")
    }
}

impl App {
    pub(super) fn start_dictation(&mut self, peer: PeerId) {
        self.start_recording(peer);
        self.dictation.recording = self.rec.voice.is_some();
    }

    /// Stops the recording and sends it off to become text.
    pub(super) fn finish_dictation(&mut self) {
        self.dictation.recording = false;
        let Some((peer, voice)) = self.finish_recording() else { return };
        self.dictation.waiting = Some(Waiting { peer, base: self.draft.clone(), id: None });
        self.send(Cmd::Dictate(voice.path));
    }

    pub(super) fn on_dictated(&mut self, result: Result<(i64, Transcript), String>) {
        let Some(w) = self.dictation.waiting.as_mut() else { return };
        let (id, t) = match result {
            Ok(r) => r,
            Err(e) => {
                self.dictation.waiting = None;
                self.toast = Some((e, 0.0, true));
                return;
            }
        };
        if w.id.is_some_and(|known| known != id) {
            return;
        }
        w.id = Some(id);
        // Gone to another chat: the text would land in the wrong field.
        if self.selected == Some(w.peer) {
            self.draft = joined(&w.base, &t.text);
        }
        if !t.pending {
            self.dictation.waiting = None;
        }
        if let Some((left, until)) = t.trial {
            self.toast = Some((super::aitext::trial_note(left, until), 0.0, false));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::joined;

    #[test]
    fn dictated_text_follows_the_field_with_one_space() {
        assert_eq!(joined("", " Hello "), "Hello");
        assert_eq!(joined("Note:", "hello"), "Note: hello");
        assert_eq!(joined("Note: ", "hello"), "Note: hello");
        assert_eq!(joined("Note", ""), "Note");
    }
}
