//! Demo bot previews: WeatherBot is ours here, with four screens of its mini app (the last one a
//! clip) and a shorter Ukrainian set; adding, moving and removing change this run's state.

use std::cell::RefCell;
use std::collections::HashMap;

use grammers_client::session::types::PeerId;

use crate::app::App;
use crate::backend::{BotPreview, Cmd, Ev, ImgKey};
use crate::i18n::l;

/// The demo's WeatherBot.
const WEATHER_BOT: i64 = 6;

thread_local! {
    /// Previews per language code; the default set is under "".
    static SETS: RefCell<HashMap<String, Vec<BotPreview>>> = RefCell::new(HashMap::from([
        (String::new(), (1..=4).map(|k| BotPreview { id: 9000 + k, video: k == 4 }).collect()),
        ("uk".into(), vec![BotPreview { id: 9002, video: false }, BotPreview { id: 9001, video: false }]),
    ]));
    static NEXT: RefCell<i64> = const { RefCell::new(9100) };
}

pub(super) fn handle(app: &mut App, cmd: Cmd) {
    match cmd {
        Cmd::LoadBotPreviews { peer, lang } => send(app, peer, lang),
        Cmd::BotPreviewVideo { id, .. } => match super::media::clip(87) {
            Some(path) => app.push_event(Ev::BotPreviewVideo { id, path }),
            None => app.push_event(Ev::Notice(l!("Для демо-відео потрібен ffmpeg", "The demo video needs ffmpeg").into())),
        },
        Cmd::BotPreviewAdd { peer, lang, path } => {
            let id = NEXT.with_borrow_mut(|n| {
                *n += 1;
                *n
            });
            let video = crate::backend::is_story_video(&path);
            SETS.with_borrow_mut(|s| s.entry(lang.clone()).or_default().push(BotPreview { id, video }));
            app.push_event(Ev::Image { key: ImgKey::Page(id), image: super::media::story_picture(id as i32) });
            send(app, peer, lang);
        }
        Cmd::BotPreviewDelete { peer, lang, id } => {
            SETS.with_borrow_mut(|s| s.entry(lang.clone()).or_default().retain(|b| b.id != id));
            send(app, peer, lang);
        }
        Cmd::BotPreviewMove { peer, lang, id, to } => {
            SETS.with_borrow_mut(|s| {
                let set = s.entry(lang.clone()).or_default();
                if let Some(from) = set.iter().position(|b| b.id == id) {
                    let b = set.remove(from);
                    set.insert(to.min(set.len()), b);
                }
            });
            send(app, peer, lang);
        }
        _ => {}
    }
}

fn send(app: &mut App, peer: PeerId, lang: String) {
    let ours = peer == PeerId::user_unchecked(WEATHER_BOT);
    let (previews, langs) = if ours {
        SETS.with_borrow(|s| {
            let mut langs: Vec<String> = s.iter().filter(|(k, v)| !k.is_empty() && !v.is_empty()).map(|(k, _)| k.clone()).collect();
            langs.sort();
            (s.get(&lang).cloned().unwrap_or_default(), langs)
        })
    } else {
        (Vec::new(), Vec::new())
    };
    for (k, b) in previews.iter().enumerate() {
        if b.id < 9100 {
            app.push_event(Ev::Image { key: ImgKey::Page(b.id), image: super::media::story_picture(k as i32 * 3 + 2) });
        }
    }
    app.push_event(Ev::BotPreviews { peer, previews, langs, lang, own: ours });
}
