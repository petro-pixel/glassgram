//! Demo bot previews: WeatherBot shows four screens of its mini app, the last one a clip.

use grammers_client::session::types::PeerId;

use crate::app::App;
use crate::backend::{BotPreview, Ev, ImgKey};

/// The demo's WeatherBot.
const WEATHER_BOT: i64 = 6;

pub(super) fn load(app: &mut App, peer: PeerId) {
    let previews: Vec<BotPreview> = if peer == PeerId::user_unchecked(WEATHER_BOT) {
        (1..=4).map(|k| BotPreview { id: 9000 + k, video: k == 4 }).collect()
    } else {
        Vec::new()
    };
    for (k, b) in previews.iter().enumerate() {
        app.push_event(Ev::Image { key: ImgKey::Page(b.id), image: super::media::story_picture(k as i32 * 3 + 2) });
    }
    app.push_event(Ev::BotPreviews { peer, previews });
}
