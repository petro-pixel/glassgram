//! Custom emoji inside message text (`messages.getCustomEmojiDocuments`): the documents are
//! looked up in batches and their pictures go through the loader as `ImgKey::Emoji`.

use std::path::PathBuf;

use grammers_client::tl;

use super::loader::DocLoc;
use super::{Cmd, EMOJI_PT, Ev, ImgKey, Worker};
use crate::i18n::lf;

/// The server answers at most this many documents per request.
const BATCH: usize = 200;
/// Sets listed in the panel at most.
const SETS_MAX: usize = 60;
/// Largest `.webm` custom emoji downloaded for playback.
const MAX_WEBM_BYTES: i64 = 2 * 1024 * 1024;
/// Largest standard reaction `.tgs` animation downloaded for playback.
const MAX_REACT_TGS_BYTES: i64 = 512 * 1024;

/// Removes variation selector 16 so `❤` and `❤️` share one animation key.
pub fn norm_reaction(emoji: &str) -> String {
    emoji.replace('\u{fe0f}', "")
}

/// Downloads a document to `path` via a temp file if not already cached.
async fn download_cached(client: grammers_client::Client, doc: tl::types::Document, path: PathBuf) -> Option<PathBuf> {
    if path.exists() {
        return Some(path);
    }
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let part = path.with_extension("part");
    if let Err(e) = client.download_media(&DocLoc { doc, thumb: String::new() }, &part).await {
        let _ = std::fs::remove_file(&part);
        super::log_error(&lf!("Власні емодзі: {e}", "Custom emoji: {e}"));
        return None;
    }
    if std::fs::rename(&part, &path).is_err() {
        let _ = std::fs::remove_file(&part);
        return None;
    }
    Some(path)
}

fn pick_tgs(a: tl::enums::Document, b: tl::enums::Document) -> Option<tl::types::Document> {
    for doc in [a, b] {
        if let tl::enums::Document::Document(d) = doc
            && d.mime_type == "application/x-tgsticker"
            && d.size > 0
            && d.size <= MAX_REACT_TGS_BYTES
        {
            return Some(d);
        }
    }
    None
}

impl Worker {
    pub(super) async fn custom_emoji_cmd(&mut self, cmd: Cmd) -> Result<(), String> {
        let client = self.client()?;
        let ids = match cmd {
            Cmd::LoadCustomEmoji(ids) => ids,
            Cmd::LoadAvailableReactions => {
                if !self.reaction_docs.is_empty() {
                    return Ok(());
                }
                let res = client.invoke(&tl::functions::messages::GetAvailableReactions { hash: 0 }).await;
                if let Ok(tl::enums::messages::AvailableReactions::Reactions(list)) = res {
                    for tl::enums::AvailableReaction::Reaction(r) in list.reactions {
                        if r.inactive {
                            continue;
                        }
                        if let Some(doc) = pick_tgs(r.activate_animation, r.select_animation) {
                            self.reaction_docs.insert(norm_reaction(&r.reaction), doc);
                        }
                    }
                } else if let Err(e) = res {
                    super::log_error(&lf!("Реакції: {e}", "Reactions: {e}"));
                }
                return Ok(());
            }
            Cmd::LoadReactionAnim(emoji) => {
                let Some(doc) = self.reaction_docs.get(&norm_reaction(&emoji)).cloned() else { return Ok(()) };
                let path = crate::platform::data_dir().join("cache").join(format!("str{}.tgs", doc.id));
                let out = self.out.clone();
                if path.exists() {
                    out.send(Ev::ReactionAnim { emoji, path });
                    return Ok(());
                }
                tokio::spawn(async move {
                    if let Some(path) = download_cached(client, doc, path).await {
                        out.send(Ev::ReactionAnim { emoji, path });
                    }
                });
                return Ok(());
            }
            Cmd::LoadEmojiSets => {
                let all = client.invoke(&tl::functions::messages::GetEmojiStickers { hash: 0 }).await.map_err(|e| lf!("Власні емодзі: {e}", "Custom emoji: {e}"))?;
                let mut sets = Vec::new();
                if let tl::enums::messages::AllStickers::Stickers(all) = all {
                    for tl::enums::StickerSet::Set(set) in all.sets.into_iter().filter(|tl::enums::StickerSet::Set(s)| !s.archived).take(SETS_MAX) {
                        sets.push(self.set_info(set, Vec::new()));
                    }
                }
                self.out.send(Ev::EmojiSets(sets));
                return Ok(());
            }
            Cmd::LoadEmojiSet(id) => {
                let input = self.set_input(id)?;
                let set = self.full_set(&client, input).await?;
                self.out.send(Ev::EmojiSet(set));
                return Ok(());
            }
            Cmd::LoadFeaturedEmoji => {
                let res = client.invoke(&tl::functions::messages::GetFeaturedEmojiStickers { hash: 0 }).await.map_err(|e| lf!("Власні емодзі: {e}", "Custom emoji: {e}"))?;
                let mut sets = Vec::new();
                if let tl::enums::messages::FeaturedStickers::Stickers(f) = res {
                    for covered in f.sets.into_iter().take(SETS_MAX) {
                        let set = match covered {
                            tl::enums::StickerSetCovered::Covered(c) => c.set,
                            tl::enums::StickerSetCovered::StickerSetMultiCovered(c) => c.set,
                            tl::enums::StickerSetCovered::StickerSetFullCovered(c) => c.set,
                            tl::enums::StickerSetCovered::StickerSetNoCovered(c) => c.set,
                        };
                        let tl::enums::StickerSet::Set(set) = set;
                        // Only emoji sets, and not ones already installed (those are in the strip).
                        if set.emojis && !set.archived && set.installed_date.is_none() {
                            sets.push(self.set_info(set, Vec::new()));
                        }
                    }
                }
                self.out.send(Ev::FeaturedEmoji(sets));
                return Ok(());
            }
            _ => return Ok(()),
        };
        let Some(loader) = self.loader.clone() else { return Ok(()) };
        let out = self.out.clone();
        tokio::spawn(async move {
            for chunk in ids.chunks(BATCH) {
                let req = tl::functions::messages::GetCustomEmojiDocuments { document_id: chunk.to_vec() };
                match client.invoke(&req).await {
                    Ok(docs) => {
                        for doc in docs {
                            if let tl::enums::Document::Document(d) = doc
                                && let Some(thumb) = picture(&d)
                            {
                                // "st…" counts as stickers in Data and storage.
                                let file = format!("ste{}{}.img", d.id, if thumb.is_empty() { "" } else { "_t" });
                                if d.mime_type == "application/x-tgsticker" {
                                    // The loader writes the file before its first frame reaches the UI.
                                    out.send(Ev::CustomEmojiFile { id: d.id, path: crate::platform::data_dir().join("cache").join(&file) });
                                } else if d.mime_type == "video/webm" && d.size > 0 && d.size <= MAX_WEBM_BYTES {
                                    let webm_path = crate::platform::data_dir().join("cache").join(format!("ste{}.webm", d.id));
                                    let (client, doc, out, id) = (client.clone(), d.clone(), out.clone(), d.id);
                                    tokio::spawn(async move {
                                        if let Some(path) = download_cached(client, doc, webm_path).await {
                                            out.send(Ev::CustomEmojiFile { id, path });
                                        }
                                    });
                                }
                                loader.fetch(ImgKey::Emoji(d.id), file, EMOJI_PT, DocLoc { doc: d, thumb });
                            }
                        }
                    }
                    // The fallback emoji stays in the text: nothing is lost.
                    Err(e) => super::log_error(&lf!("Власні емодзі: {e}", "Custom emoji: {e}")),
                }
            }
        });
        Ok(())
    }
}

/// What to download for a still picture: `""` is the file itself (webp, or `.tgs` whose first
/// frame `loader::decode` draws), otherwise a thumbnail size of a video emoji.
fn picture(d: &tl::types::Document) -> Option<String> {
    match d.mime_type.as_str() {
        "image/webp" | "application/x-tgsticker" => Some(String::new()),
        _ => d.thumbs.iter().flatten().find_map(|t| match t {
            tl::enums::PhotoSize::Size(s) => Some(s.r#type.clone()),
            _ => None,
        }),
    }
}
