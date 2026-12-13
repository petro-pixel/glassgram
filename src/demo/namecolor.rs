//! Demo name colours and statuses: background patterns, other people's covers, collectible
//! colours, a status that runs out and one that changes live.

use super::*;
use crate::backend::{ColorOption, ProfileCover, StatusLook};
use crate::glass;

/// Collectible gifts of the demo: Maksym's name colour, Tech News' cover, Andriy's status.
const NAME_GIFT: i64 = 77;
const COVER_GIFT: i64 = 78;
const STATUS_GIFT: i64 = 79;
/// Maria's status runs out this long after the start, to show it leaving by itself.
const MARIA_STATUS_SECS: i64 = 90;

/// Extra name colours as `help.getPeerColors` sends them: two tones for each theme.
fn peer_colors() -> Vec<ColorOption> {
    [
        (7, [0xe15052, 0xf9ae63], [0xff9380, 0x992f37]),
        (8, [0xe0802b, 0xfac534], [0xecb04e, 0xc35714]),
        (9, [0xa05ff3, 0xf48fff], [0xc697ff, 0x5e31c8]),
        (10, [0x27a910, 0xa7dc57], [0xa7eb6e, 0x167e2d]),
        (11, [0x27acce, 0x82e8d6], [0x40d8d0, 0x045c7f]),
        (12, [0x3391d4, 0x7dd3f0], [0x52bfff, 0x0b5494]),
        (13, [0xdd4371, 0xffbe9f], [0xff86a6, 0x8e366e]),
    ]
    .into_iter()
    .map(|(id, light, dark)| ColorOption { id, light: light.to_vec(), dark: dark.to_vec() })
    .collect()
}

/// Maksym's collectible name colour: three tones of its own.
pub(super) fn maksym_color() -> i32 {
    let idx = glass::collectible_index(NAME_GIFT, false);
    glass::add_collectible(idx, vec![0x1f9d8b, 0x7be0c3, 0xf2d16b], vec![0x63e6c8, 0x1c7f72, 0xf7dd85]);
    idx
}

/// The pattern in quotes of a demo author.
pub(super) fn sender_pattern(sender: &str) -> Option<i64> {
    match sender {
        "Olena" => Some(custom_emoji::PATTERNS[1]),
        "Sofia" => Some(custom_emoji::PATTERNS[0]),
        "Iryna" => Some(custom_emoji::PATTERNS[2]),
        "Maksym" => Some(custom_emoji::PATTERNS[3]),
        _ => None,
    }
}

pub(super) fn chat_status(id: i64) -> Option<i64> {
    match id {
        1 => Some(custom_emoji::STATUS),
        8 => Some(9001),
        _ => None,
    }
}

pub(super) fn chat_until(id: i64) -> Option<i32> {
    (id == 8).then(|| (jiff::Timestamp::now().as_second() + MARIA_STATUS_SECS) as i32)
}

/// Profile covers: a colour with a pattern, a plain colour, and a collectible one.
pub(super) fn cover(id: i64) -> ProfileCover {
    match id {
        1 => ProfileCover { color: Some(5), pattern: Some(custom_emoji::PATTERNS[1]), gift: String::new() },
        8 => ProfileCover { color: Some(1), ..Default::default() },
        4 => {
            let idx = glass::collectible_index(COVER_GIFT, false);
            glass::add_collectible(idx, vec![0x2f6f9f, 0x173d63], vec![0x2f6f9f, 0x173d63]);
            ProfileCover { color: Some(idx), pattern: Some(custom_emoji::PATTERNS[2]), gift: String::new() }
        }
        _ => ProfileCover::default(),
    }
}

/// Andriy puts on a collectible status as his profile opens, the way `updateUserEmojiStatus`
/// would bring it.
pub(super) fn live_status(app: &mut App, peer: PeerId) {
    if peer != PeerId::user_unchecked(5) {
        return;
    }
    let idx = glass::collectible_index(STATUS_GIFT, true);
    glass::add_collectible(idx, vec![0x8a5cd6, 0x3d2470], vec![0x8a5cd6, 0x3d2470]);
    let cover = ProfileCover { color: Some(idx), pattern: Some(custom_emoji::PATTERNS[3]), gift: "Glass Comet #1204".into() };
    app.push_event(Ev::UserEmojiStatus { peer, look: StatusLook { id: Some(9004), until: None, cover: Some(cover) } });
}

pub(super) fn handle(app: &mut App, cmd: Cmd) {
    match cmd {
        Cmd::LoadPeerColors => app.push_event(Ev::PeerColors { names: peer_colors(), profiles: Vec::new() }),
        Cmd::LoadEmojiStatuses => app.push_event(Ev::EmojiStatuses(custom_emoji::statuses())),
        Cmd::LoadBackgroundEmojis => app.push_event(Ev::BackgroundEmojis(custom_emoji::PATTERNS.to_vec())),
        Cmd::SetNameColor { profile, color, emoji } => {
            let p = app.demo_profile();
            let p = if profile { Profile { profile_color: (color, emoji), ..p } } else { Profile { color: (color, emoji), ..p } };
            app.push_event(Ev::Profile(p));
            app.push_event(Ev::Notice(l!("Колір збережено", "Color saved").into()));
        }
        Cmd::SetEmojiStatus { id, until } => app.push_event(Ev::Profile(Profile { emoji_status: id, emoji_until: until, status_gift: false, ..app.demo_profile() })),
        _ => {}
    }
}
