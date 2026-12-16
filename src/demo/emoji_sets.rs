//! Demo custom emoji sets, answered like `messages.getEmojiStickers` and `messages.getStickerSet`
//! would. Their pictures are the drawn ones of `custom_emoji.rs`.

use crate::app::App;
use crate::backend::{Cmd, Ev, StickerSetInfo};

/// (set id, title, [(document id, fallback emoji)]).
fn e(items: &[(i64, &str)]) -> Vec<(i64, String)> {
    items.iter().map(|(id, f)| (*id, (*f).to_owned())).collect()
}

fn sets() -> Vec<(i64, &'static str, Vec<(i64, String)>)> {
    vec![(8001, "Shiny things", e(&[(9001, "💎"), (9003, "⭐"), (9004, "🔮")])), (8002, "Warm feelings", e(&[(9002, "❤"), (9003, "⭐")]))]
}

/// Trending (not-installed) sets, answered like `messages.getFeaturedEmojiStickers` would.
fn featured() -> Vec<(i64, &'static str, Vec<(i64, String)>)> {
    vec![(8003, "Crystal ball", e(&[(9004, "🔮"), (9001, "💎")]))]
}

fn info(title: &str, id: i64, stickers: Vec<(i64, String)>, count: usize) -> StickerSetInfo {
    StickerSetInfo { id, title: title.to_owned(), short_name: String::new(), count, installed: true, stickers }
}

pub(super) fn handle(app: &mut App, cmd: Cmd) {
    match cmd {
        Cmd::LoadEmojiSets => {
            let list = sets().into_iter().map(|(id, title, items)| info(title, id, Vec::new(), items.len())).collect();
            app.push_event(Ev::EmojiSets(list));
        }
        Cmd::LoadFeaturedEmoji => {
            let list = featured().into_iter().map(|(id, title, items)| info(title, id, Vec::new(), items.len())).collect();
            app.push_event(Ev::FeaturedEmoji(list));
        }
        Cmd::LoadEmojiSet(id) => {
            if let Some((id, title, items)) = sets().into_iter().chain(featured()).find(|s| s.0 == id) {
                let n = items.len();
                app.push_event(Ev::EmojiSet(info(title, id, items, n)));
            }
        }
        _ => {}
    }
}
