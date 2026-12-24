//! Demo AI editor: canned rewrites that show each mode, diff view, rich mode, and custom tones.

use std::sync::atomic::{AtomicI64, Ordering};

use crate::app::App;
use crate::backend::{AiComposeOut, AiDiffKind, AiDiffPart, AiMode, AiTone, AiToneKey, Ev};

static NEXT_ID: AtomicI64 = AtomicI64::new(100);

pub(super) fn tones(app: &mut App) {
    let tone = |key: &str, title: &str| AiTone {
        key: AiToneKey::Default(key.into()),
        title: title.into(),
        creator: false,
        prompt: String::new(),
    };
    let custom = AiTone {
        key: AiToneKey::Id { id: 1, access_hash: 1 },
        title: "Concise".into(),
        creator: true,
        prompt: "Keep it short and clear.".into(),
    };
    app.push_event(Ev::AiTones(vec![tone("formal", "Formal"), tone("friendly", "Friendly"), tone("short", "Shorter"), tone("pirate", "Pirate 🏴‍☠️"), custom]));
}

pub(super) fn create_tone(app: &mut App, title: String, prompt: String, _emoji_id: i64) {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    app.push_event(Ev::AiToneSaved(AiTone {
        key: AiToneKey::Id { id, access_hash: id },
        title,
        creator: true,
        prompt,
    }));
}

pub(super) fn update_tone(app: &mut App, key: AiToneKey, title: String, prompt: String) {
    app.push_event(Ev::AiToneSaved(AiTone { key, title, creator: true, prompt }));
}

pub(super) fn compose(app: &mut App, draft: String, mode: AiMode, rich: bool) {
    let text = draft.trim();
    let result = match &mode {
        AiMode::Proofread => {
            let mut s: String = text.chars().take(1).flat_map(char::to_uppercase).chain(text.chars().skip(1)).collect();
            for (wrong, right) in [(" i ", " I "), ("shoud", "should"), ("tomorow", "tomorrow"), ("  ", " ")] {
                s = s.replace(wrong, right);
            }
            if !s.ends_with(['.', '!', '?']) {
                s.push('.');
            }
            s
        }
        AiMode::Emojify => format!("{text} ✨🙂"),
        AiMode::Translate(to) => format!("[{to}] {text}"),
        AiMode::Tone(AiToneKey::Default(t)) if t == "formal" => format!("Dear colleague, {text}. Kind regards."),
        AiMode::Tone(AiToneKey::Default(t)) if t == "friendly" => format!("Hey! {text} 😊"),
        AiMode::Tone(AiToneKey::Default(t)) if t == "short" => text.split_whitespace().take(6).collect::<Vec<_>>().join(" "),
        AiMode::Tone(_) => format!("Arr, {text}, matey!"),
    };
    let text_out = if rich { format!("**AI:** {result}") } else { result.clone() };
    let diff = if !rich && result != text {
        vec![
            AiDiffPart { text: result, kind: AiDiffKind::Replace { old: text.to_owned() } },
        ]
    } else {
        Vec::new()
    };
    app.push_event(Ev::AiComposed { draft, mode, rich, result: Ok(AiComposeOut { text: text_out, diff }) });
}
