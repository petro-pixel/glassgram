//! The AI editor of the message field (`messages.composeMessageWithAI`,
//! `messages.composeRichMessageWithAI`, `aicompose.*`): proofread, add emoji, translate or
//! rewrite the draft in a tone, view word-level diffs, and manage custom tones.

use grammers_client::tl;

use super::account::rpc_name;
use super::{Cmd, Ev, Worker};
use crate::format;
use crate::i18n::{l, lf};

/// What to do with the draft.
#[derive(Debug, Clone, PartialEq)]
pub enum AiMode {
    Proofread,
    Emojify,
    /// Into a language code.
    Translate(String),
    Tone(AiToneKey),
}

/// How a tone is named to the server.
#[derive(Debug, Clone, PartialEq)]
pub enum AiToneKey {
    /// One of the server's built-in tones, by its name.
    Default(String),
    /// A tone someone made (`aiComposeTone`).
    Id { id: i64, access_hash: i64 },
}

/// A tone for the tone chips.
#[derive(Debug, Clone)]
pub struct AiTone {
    pub key: AiToneKey,
    pub title: String,
    pub creator: bool,
    pub prompt: String,
}

/// Kind of a diff segment from `diff_text`.
#[derive(Debug, Clone, PartialEq)]
pub enum AiDiffKind {
    Same,
    Insert,
    Delete,
    Replace { old: String },
}

/// One segment of the AI editor's diff view.
#[derive(Debug, Clone, PartialEq)]
pub struct AiDiffPart {
    pub text: String,
    pub kind: AiDiffKind,
}

/// Rewritten draft markup plus optional diff segments.
#[derive(Debug, Clone)]
pub struct AiComposeOut {
    pub text: String,
    pub diff: Vec<AiDiffPart>,
}

/// Parses `diff_text` entities (UTF-16 offsets) into contiguous diff segments.
pub(crate) fn parse_diff(text: &str, entities: &[tl::enums::MessageEntity]) -> Vec<AiDiffPart> {
    let mut marks: Vec<(usize, usize, AiDiffKind)> = entities
        .iter()
        .filter_map(|e| {
            let (off, len, kind) = match e {
                tl::enums::MessageEntity::DiffInsert(x) => (x.offset, x.length, AiDiffKind::Insert),
                tl::enums::MessageEntity::DiffDelete(x) => (x.offset, x.length, AiDiffKind::Delete),
                tl::enums::MessageEntity::DiffReplace(x) => (x.offset, x.length, AiDiffKind::Replace { old: x.old_text.clone() }),
                _ => return None,
            };
            if off < 0 || len <= 0 {
                return None;
            }
            let a = format::utf16_to_byte(text, off as usize);
            let b = format::utf16_to_byte(text, (off + len) as usize);
            (a < b && b <= text.len()).then_some((a, b, kind))
        })
        .collect();
    if marks.is_empty() {
        return Vec::new();
    }
    marks.sort_by_key(|(a, _, _)| *a);
    let mut out = Vec::new();
    let mut cur = 0;
    for (a, b, kind) in marks {
        if a < cur {
            continue;
        }
        if cur < a
            && let Some(slice) = text.get(cur..a)
        {
            out.push(AiDiffPart { text: slice.to_owned(), kind: AiDiffKind::Same });
        }
        if let Some(slice) = text.get(a..b) {
            out.push(AiDiffPart { text: slice.to_owned(), kind });
        }
        cur = b;
    }
    if cur < text.len()
        && let Some(slice) = text.get(cur..)
    {
        out.push(AiDiffPart { text: slice.to_owned(), kind: AiDiffKind::Same });
    }
    out
}

/// The server's refusals in words; the rest as they come.
fn compose_error(e: &grammers_client::InvocationError) -> String {
    match rpc_name(e) {
        Some("PREMIUM_ACCOUNT_REQUIRED") => l!("Редактор ШІ доступний з Telegram Premium", "The AI editor needs Telegram Premium").to_owned(),
        Some(n) if n.starts_with("FLOOD_WAIT") || n.contains("LIMIT") => l!("Ліміт запитів до ШІ вичерпано, спробуйте пізніше", "AI request limit reached, try again later").to_owned(),
        Some("MESSAGE_TOO_LONG") => l!("Текст задовгий для редактора ШІ", "The text is too long for the AI editor").to_owned(),
        _ => lf!("Не вдалося змінити текст: {e}", "Could not rewrite the text: {e}"),
    }
}

fn input_tone(key: &AiToneKey) -> tl::enums::InputAiComposeTone {
    match key {
        AiToneKey::Default(tone) => tl::types::InputAiComposeToneDefault { tone: tone.clone() }.into(),
        AiToneKey::Id { id, access_hash } => tl::types::InputAiComposeToneId { id: *id, access_hash: *access_hash }.into(),
    }
}

impl Worker {
    pub(super) async fn aicompose_cmd(&mut self, cmd: Cmd) -> Result<(), String> {
        let client = self.client()?;
        let out = self.out.clone();
        match cmd {
            Cmd::AiCompose { draft, mode, rich } => {
                if rich {
                    let req = tl::functions::messages::ComposeRichMessageWithAi {
                        proofread: mode == AiMode::Proofread,
                        emojify: mode == AiMode::Emojify,
                        text: Some(tl::types::InputRichMessageMarkdown { rtl: false, noautolink: false, markdown: draft.clone(), files: None }.into()),
                        translate_to_lang: match &mode {
                            AiMode::Translate(to) => Some(to.clone()),
                            _ => None,
                        },
                        tone: match &mode {
                            AiMode::Tone(key) => Some(input_tone(key)),
                            _ => None,
                        },
                    };
                    tokio::spawn(async move {
                        let result = match client.invoke(&req).await {
                            Ok(tl::enums::messages::ComposedRichMessageWithAi::Ai(r)) => {
                                let tl::enums::RichMessage::Message(msg) = r.result;
                                Ok(AiComposeOut { text: super::rich_message::plain_text_of_raw(&msg), diff: Vec::new() })
                            }
                            Err(e) => Err(compose_error(&e)),
                        };
                        out.send(Ev::AiComposed { draft, mode, rich, result });
                    });
                } else {
                    let (text, entities) = format::parse(&draft);
                    let req = tl::functions::messages::ComposeMessageWithAi {
                        proofread: mode == AiMode::Proofread,
                        emojify: mode == AiMode::Emojify,
                        text: tl::types::TextWithEntities { text, entities }.into(),
                        translate_to_lang: match &mode {
                            AiMode::Translate(to) => Some(to.clone()),
                            _ => None,
                        },
                        tone: match &mode {
                            AiMode::Tone(key) => Some(input_tone(key)),
                            _ => None,
                        },
                    };
                    tokio::spawn(async move {
                        let result = match client.invoke(&req).await {
                            Ok(tl::enums::messages::ComposedMessageWithAi::Ai(r)) => {
                                let tl::enums::TextWithEntities::Entities(t) = r.result_text;
                                let text = format::to_markup(&t.text, &format::from_entities(&t.text, &t.entities, 0));
                                let diff = r
                                    .diff_text
                                    .map(|tl::enums::TextWithEntities::Entities(d)| parse_diff(&d.text, &d.entities))
                                    .unwrap_or_default();
                                Ok(AiComposeOut { text, diff })
                            }
                            Err(e) => Err(compose_error(&e)),
                        };
                        out.send(Ev::AiComposed { draft, mode, rich, result });
                    });
                }
            }
            Cmd::LoadAiTones => {
                tokio::spawn(async move {
                    match client.invoke(&tl::functions::aicompose::GetTones { hash: 0 }).await {
                        Ok(tl::enums::aicompose::Tones::Tones(t)) => out.send(Ev::AiTones(t.tones.into_iter().map(tone).collect())),
                        Ok(tl::enums::aicompose::Tones::NotModified) => {}
                        Err(e) => out.send(Ev::Error(lf!("Не вдалося завантажити тони: {e}", "Could not load the tones: {e}"))),
                    }
                });
            }
            Cmd::AiCreateTone { title, prompt, emoji_id } => {
                let req = tl::functions::aicompose::CreateTone { display_author: false, emoji_id, title, prompt };
                tokio::spawn(async move {
                    match client.invoke(&req).await {
                        Ok(t) => {
                            out.send(Ev::AiToneSaved(tone(t)));
                            out.send(Ev::Notice(l!("Тон створено", "Tone created").into()));
                        }
                        Err(e) => out.send(Ev::Error(lf!("Не вдалося створити тон: {e}", "Could not create the tone: {e}"))),
                    }
                });
            }
            Cmd::AiUpdateTone { key, title, prompt } => {
                let req = tl::functions::aicompose::UpdateTone {
                    tone: input_tone(&key),
                    display_author: None,
                    emoji_id: None,
                    title: Some(title),
                    prompt: Some(prompt),
                };
                tokio::spawn(async move {
                    match client.invoke(&req).await {
                        Ok(t) => {
                            out.send(Ev::AiToneSaved(tone(t)));
                            out.send(Ev::Notice(l!("Тон оновлено", "Tone updated").into()));
                        }
                        Err(e) => out.send(Ev::Error(lf!("Не вдалося оновити тон: {e}", "Could not update the tone: {e}"))),
                    }
                });
            }
            Cmd::AiDeleteTone(key) => {
                let req = tl::functions::aicompose::DeleteTone { tone: input_tone(&key) };
                tokio::spawn(async move {
                    match client.invoke(&req).await {
                        Ok(_) => {
                            out.send(Ev::AiToneRemoved(key));
                            out.send(Ev::Notice(l!("Тон видалено", "Tone deleted").into()));
                        }
                        Err(e) => out.send(Ev::Error(lf!("Не вдалося видалити тон: {e}", "Could not delete the tone: {e}"))),
                    }
                });
            }
            Cmd::AiSaveTone { key, unsave } => {
                let req = tl::functions::aicompose::SaveTone { tone: input_tone(&key), unsave };
                tokio::spawn(async move {
                    match client.invoke(&req).await {
                        Ok(_) if unsave => {
                            out.send(Ev::AiToneRemoved(key));
                            out.send(Ev::Notice(l!("Тон прибрано", "Tone removed").into()));
                        }
                        Ok(_) => out.send(Ev::Notice(l!("Тон збережено", "Tone saved").into())),
                        Err(e) => out.send(Ev::Error(lf!("Не вдалося зберегти тон: {e}", "Could not save the tone: {e}"))),
                    }
                });
            }
            _ => {}
        }
        Ok(())
    }
}

fn tone(t: tl::enums::AiComposeTone) -> AiTone {
    match t {
        tl::enums::AiComposeTone::Default(d) => AiTone {
            key: AiToneKey::Default(d.tone),
            title: d.title,
            creator: false,
            prompt: String::new(),
        },
        tl::enums::AiComposeTone::Tone(t) => AiTone {
            key: AiToneKey::Id { id: t.id, access_hash: t.access_hash },
            title: t.title,
            creator: t.creator,
            prompt: t.prompt.unwrap_or_default(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_diff_handles_utf16_and_all_kinds() {
        let text = "Привіт world";
        let entities = vec![
            tl::types::MessageEntityDiffDelete { offset: 0, length: 6 }.into(),
            tl::types::MessageEntityDiffReplace { offset: 7, length: 5, old_text: "світ".into() }.into(),
        ];
        assert_eq!(
            parse_diff(text, &entities),
            vec![
                AiDiffPart { text: "Привіт".into(), kind: AiDiffKind::Delete },
                AiDiffPart { text: " ".into(), kind: AiDiffKind::Same },
                AiDiffPart { text: "world".into(), kind: AiDiffKind::Replace { old: "світ".into() } },
            ]
        );
        let ins = vec![tl::types::MessageEntityDiffInsert { offset: 2, length: 2 }.into()];
        assert_eq!(
            parse_diff("😀ok", &ins),
            vec![
                AiDiffPart { text: "😀".into(), kind: AiDiffKind::Same },
                AiDiffPart { text: "ok".into(), kind: AiDiffKind::Insert },
            ]
        );
        assert!(parse_diff("plain", &[]).is_empty());
    }
}
