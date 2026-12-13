//! Dictation (Telegram Desktop 7.5): the microphone's menu records speech that comes back as text in
//! the message field instead of a voice message.

use super::*;
use crate::backend::Transcript;
use egui::text::{CCursor, CCursorRange};

/// A dictation on its way back.
struct Waiting {
    peer: PeerId,
    /// Byte offset in the field where the text goes: the caret when the recording stopped.
    at: usize,
    /// What the last answer put there, so the next one replaces only that.
    piece: String,
    /// The server's transcription id, known from the first answer.
    id: Option<i64>,
}

#[derive(Default)]
pub(super) struct Dictation {
    /// The voice recording under way is a dictation.
    pub(super) recording: bool,
    waiting: Option<Waiting>,
    /// The message field's caret (in chars), last seen while the field had focus: the mic's menu
    /// takes the focus away before the dictation starts.
    caret: Option<(PeerId, usize)>,
    /// Where to put the caret after a dictated piece, on the next frame.
    move_caret: Option<usize>,
    /// Languages speech is recognised in, for the chat they were asked for; `None` while loading.
    langs: Option<(PeerId, Option<Result<Vec<String>, String>>)>,
}

impl Dictation {
    /// Waiting for text, to show it in the field's hint.
    pub(super) fn busy(&self, peer: PeerId) -> bool {
        self.waiting.as_ref().is_some_and(|w| w.peer == peer)
    }
}

/// `text` as it goes between `before` and `after`: a space on each side where words would touch.
fn piece(before: &str, text: &str, after: &str) -> String {
    let text = text.trim();
    if text.is_empty() {
        return String::new();
    }
    let lead = if before.is_empty() || before.ends_with(char::is_whitespace) { "" } else { " " };
    let glued = after.is_empty() || after.starts_with(|c: char| c.is_whitespace() || matches!(c, '.' | ',' | '!' | '?' | ';' | ':' | ')'));
    format!("{lead}{text}{}", if glued { "" } else { " " })
}

/// Swaps the piece a dictation left at `at` for its newer `text`. The user may have typed meanwhile:
/// the piece is looked for where it was, then anywhere; if it is gone, the text goes at `at` anew.
fn replace(draft: &mut String, at: &mut usize, old: &str, text: &str) -> String {
    if !old.is_empty() && draft.get(*at..*at + old.len()) != Some(old) {
        if let Some(i) = draft.find(old) {
            *at = i;
        }
    }
    if !old.is_empty() && draft.get(*at..*at + old.len()) == Some(old) {
        draft.replace_range(*at..*at + old.len(), "");
    }
    *at = (*at).min(draft.len());
    while !draft.is_char_boundary(*at) {
        *at -= 1;
    }
    let new = piece(&draft[..*at], text, &draft[*at..]);
    draft.insert_str(*at, &new);
    new
}

/// A recognised language by its code: its own name where we know it.
fn lang_name(code: &str) -> String {
    match super::translate::LANGS.iter().find(|(c, _)| *c == code) {
        Some((_, name)) => (*name).to_owned(),
        None if code == "ru" => "Русский".to_owned(),
        None => code.to_uppercase(),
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
        // The caret seen last in this chat's field, or the end of the text.
        let at = match self.dictation.caret {
            Some((p, chars)) if p == peer => self.draft.char_indices().nth(chars).map_or(self.draft.len(), |(i, _)| i),
            _ => self.draft.len(),
        };
        self.dictation.waiting = Some(Waiting { peer, at, piece: String::new(), id: None });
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
            w.piece = replace(&mut self.draft, &mut w.at, &w.piece, &t.text);
            let caret = self.draft[..w.at + w.piece.len()].chars().count();
            self.dictation.move_caret = Some(caret);
            self.dictation.caret = Some((w.peer, caret));
        }
        if !t.pending {
            self.dictation.waiting = None;
        }
        if let Some((left, until)) = t.trial {
            self.toast = Some((super::aitext::trial_note(left, until), 0.0, false));
        }
    }

    /// Called before the message field is drawn: remembers its caret and moves it past dictated text.
    pub(super) fn dictation_field(&mut self, ui: &Ui, peer: PeerId) {
        let id = ui.scope_id().with(("edit", l!("Повідомлення", "Message")));
        let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), id) else { return };
        if let Some(c) = self.dictation.move_caret.take() {
            st.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(c))));
            st.clone().store(ui.ctx(), id);
        }
        if ui.memory(|m| m.has_focus(id))
            && let Some(r) = st.cursor.char_range()
        {
            self.dictation.caret = Some((peer, r.primary.index.0));
        }
    }

    /// "Recognised languages" in the microphone's menu. The server picks the language of each
    /// recording by itself (`transcribeAudioFile` takes none), so this is a list, not a choice.
    pub(super) fn dictation_langs_menu(&mut self, ui: &mut Ui, peer: PeerId) {
        if self.dictation.langs.as_ref().is_none_or(|(p, _)| *p != peer) {
            self.dictation.langs = Some((peer, None));
            self.send(Cmd::LoadDictationLangs(Some(peer)));
        }
        let langs = self.dictation.langs.as_ref().and_then(|(_, l)| l.as_ref());
        ui.menu_button((glass::icon_atom(Icon::Translate), l!("Мови розпізнавання", "Recognised languages")), |ui| {
            match langs {
                None => {
                    ui.label(egui::RichText::new(l!("Завантаження…", "Loading…")).color(ink_dim()));
                }
                Some(Err(e)) => {
                    ui.label(egui::RichText::new(e).color(glass::danger()));
                }
                Some(Ok(list)) => {
                    for code in list {
                        ui.label(lang_name(code));
                    }
                }
            }
            ui.separator();
            ui.label(egui::RichText::new(l!("Мову кожного запису визначає Telegram", "Telegram tells the language of each recording")).size(12.5).color(ink_dim()));
        });
    }


    pub(super) fn on_dictation_langs(&mut self, peer: Option<PeerId>, langs: Result<Vec<String>, String>) {
        if let Some((p, slot)) = self.dictation.langs.as_mut()
            && Some(*p) == peer
        {
            *slot = Some(langs);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{piece, replace};

    #[test]
    fn dictated_text_gets_spaces_where_words_would_touch() {
        assert_eq!(piece("", " Hello ", ""), "Hello");
        assert_eq!(piece("Note:", "hello", ""), " hello");
        assert_eq!(piece("Note: ", "hello", ""), "hello");
        assert_eq!(piece("Hello", "there", " world"), " there");
        assert_eq!(piece("Hello ", "there", "world"), "there ");
        assert_eq!(piece("Hello", "there", "."), " there");
        assert_eq!(piece("Note", "", "x"), "");
    }

    #[test]
    fn a_growing_answer_replaces_only_its_own_piece() {
        let mut draft = "Hello world".to_owned();
        let mut at = 5;
        let p = replace(&mut draft, &mut at, "", "my");
        assert_eq!(draft, "Hello my world");
        let p = replace(&mut draft, &mut at, &p, "my dear");
        assert_eq!(draft, "Hello my dear world");
        // Typed before the piece meanwhile: it is found further on.
        draft.insert_str(0, "Oh, ");
        replace(&mut draft, &mut at, &p, "my dear old");
        assert_eq!(draft, "Oh, Hello my dear old world");
    }
}
