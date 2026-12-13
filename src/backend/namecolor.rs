//! Name colour, profile colour and emoji status: reading them off users and channels, the
//! server's extra colours (`help.getPeerColors`), and setting our own (`account.updateColor`,
//! `account.updateEmojiStatus`).

use grammers_client::peer::Peer;
use grammers_client::tl;

use super::account::rpc_name;
use super::{Cmd, Ev, PeerId, Worker};
use crate::i18n::{l, lf};

/// A colour the server offers: its stripe (1–3 RGB tones) for the light and the dark theme.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ColorOption {
    pub id: i32,
    pub light: Vec<u32>,
    pub dark: Vec<u32>,
}

/// A profile cover: its colour (a collectible one too) and the emoji repeated over it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProfileCover {
    pub color: Option<i32>,
    pub pattern: Option<i64>,
    /// The collectible gift it comes from, by name.
    pub gift: String,
}

/// An emoji status as it arrives: live updates carry all of this.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StatusLook {
    pub id: Option<i64>,
    pub until: Option<i32>,
    /// A collectible status dresses the whole profile.
    pub cover: Option<ProfileCover>,
}

/// Telegram picks a colour from the id when the peer hasn't chosen one (7 built-in colours).
pub fn default_color(id: PeerId) -> i32 {
    (id.bare_id_unchecked().unsigned_abs() % 7) as i32
}

fn raw_colors(peer: &Peer) -> (Option<&tl::enums::PeerColor>, Option<&tl::enums::EmojiStatus>) {
    match peer {
        Peer::User(u) => match &u.raw {
            tl::enums::User::User(x) => (x.color.as_ref(), x.emoji_status.as_ref()),
            _ => (None, None),
        },
        Peer::Channel(c) => (c.raw.color.as_ref(), c.raw.emoji_status.as_ref()),
        Peer::Group(g) => match &g.raw {
            tl::enums::Chat::Channel(c) => (c.color.as_ref(), c.emoji_status.as_ref()),
            _ => (None, None),
        },
        _ => (None, None),
    }
}

/// A collectible's stripe: the accent first, since the name is drawn in the first tone.
fn collectible_tones(accent: i32, colors: &[i32]) -> Vec<u32> {
    let rest = colors.iter().filter(|c| **c != accent);
    std::iter::once(accent).chain(rest.copied()).take(3).map(|c| c as u32 & 0xff_ffff).collect()
}

/// (colour index, background emoji) of a `PeerColor`. Collectible colours carry their own RGB:
/// the palette keeps it under an index of their own.
pub(super) fn color_parts(c: Option<&tl::enums::PeerColor>) -> (Option<i32>, Option<i64>) {
    match c {
        Some(tl::enums::PeerColor::Color(x)) => (x.color, x.background_emoji_id),
        Some(tl::enums::PeerColor::Collectible(x)) => {
            let idx = crate::glass::collectible_index(x.collectible_id, false);
            let light = collectible_tones(x.accent_color, &x.colors);
            let dark = collectible_tones(x.dark_accent_color.unwrap_or(x.accent_color), x.dark_colors.as_deref().unwrap_or(&x.colors));
            crate::glass::add_collectible(idx, light, dark);
            (Some(idx), Some(x.background_emoji_id))
        }
        _ => (None, None),
    }
}

/// The emoji repeated in a peer's quotes.
pub(super) fn name_pattern(peer: &Peer) -> Option<i64> {
    color_parts(raw_colors(peer).0).1
}

/// The cover a profile colour gives.
pub(super) fn cover_of(c: Option<&tl::enums::PeerColor>) -> ProfileCover {
    let (color, pattern) = color_parts(c);
    ProfileCover { color, pattern, gift: String::new() }
}

/// Reads a status, registering a collectible one's colours.
pub(super) fn status_look(s: &tl::enums::EmojiStatus) -> StatusLook {
    let id = status_doc(s);
    let cover = match s {
        tl::enums::EmojiStatus::Collectible(x) if id.is_some() => {
            let idx = crate::glass::collectible_index(x.collectible_id, true);
            let tones = vec![x.center_color as u32 & 0xff_ffff, x.edge_color as u32 & 0xff_ffff];
            crate::glass::add_collectible(idx, tones.clone(), tones);
            Some(ProfileCover { color: Some(idx), pattern: Some(x.pattern_document_id), gift: x.title.clone() })
        }
        _ => None,
    };
    StatusLook { id, until: id.and(status_until(s)), cover }
}

fn status_until(s: &tl::enums::EmojiStatus) -> Option<i32> {
    match s {
        tl::enums::EmojiStatus::Status(x) => x.until,
        tl::enums::EmojiStatus::Collectible(x) => x.until,
        _ => None,
    }
}

/// When a peer's status runs out, so it can leave the screen without a new update.
pub(super) fn emoji_until(peer: &Peer) -> Option<i32> {
    status_until(raw_colors(peer).1?)
}

/// The colour index a peer's name is drawn with.
pub(super) fn name_color(peer: &Peer) -> i32 {
    color_parts(raw_colors(peer).0).0.unwrap_or_else(|| default_color(peer.id()))
}

/// The custom emoji shown after a peer's name, unless it has expired.
pub(super) fn emoji_status(peer: &Peer) -> Option<i64> {
    status_doc(raw_colors(peer).1?)
}

pub(super) fn status_doc(s: &tl::enums::EmojiStatus) -> Option<i64> {
    let now = jiff::Timestamp::now().as_second();
    let alive = |until: Option<i32>| until.is_none_or(|u| u as i64 > now);
    match s {
        tl::enums::EmojiStatus::Status(x) if alive(x.until) => Some(x.document_id),
        tl::enums::EmojiStatus::Collectible(x) if alive(x.until) => Some(x.document_id),
        _ => None,
    }
}

/// Document ids of a status list, without repeats.
fn status_ids(list: Result<tl::enums::account::EmojiStatuses, grammers_client::InvocationError>, ids: &mut Vec<i64>) {
    if let Ok(tl::enums::account::EmojiStatuses::Statuses(s)) = list {
        // A collectible can't be set by its document id, so it isn't offered here.
        let plain = s.statuses.iter().filter(|x| matches!(x, tl::enums::EmojiStatus::Status(_)));
        for id in plain.filter_map(status_doc) {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
}

fn options(list: Result<tl::enums::help::PeerColors, grammers_client::InvocationError>, profile: bool) -> Vec<ColorOption> {
    let tones = |set: Option<tl::enums::help::PeerColorSet>| match set {
        Some(tl::enums::help::PeerColorSet::Set(s)) if !profile => s.colors,
        Some(tl::enums::help::PeerColorSet::PeerColorProfileSet(s)) if profile => s.bg_colors,
        _ => Vec::new(),
    }
    .into_iter()
    .map(|c| c as u32)
    .collect::<Vec<u32>>();
    match list {
        Ok(tl::enums::help::PeerColors::Colors(c)) => c
            .colors
            .into_iter()
            .filter_map(|tl::enums::help::PeerColorOption::Option(o)| {
                (!o.hidden).then(|| {
                    let light = tones(o.colors);
                    let dark = tones(o.dark_colors);
                    ColorOption { id: o.color_id, dark: if dark.is_empty() { light.clone() } else { dark }, light }
                })
            })
            .collect(),
        Ok(_) => Vec::new(),
        Err(e) => {
            super::log_error(&lf!("Кольори імен: {e}", "Name colours: {e}"));
            Vec::new()
        }
    }
}

/// Name colours and statuses are Premium: say so instead of the bare error code.
fn premium_error(e: &grammers_client::InvocationError, what: &str) -> String {
    match rpc_name(e) {
        Some("PREMIUM_ACCOUNT_REQUIRED") => lf!("{what}: потрібен Telegram Premium", "{what}: this needs Telegram Premium"),
        Some("COLOR_INVALID") => lf!("{what}: цей колір недоступний", "{what}: this colour is not available"),
        _ => format!("{what}: {e}"),
    }
}

impl Worker {
    pub(super) async fn namecolor_cmd(&mut self, cmd: Cmd) -> Result<(), String> {
        let client = self.client()?;
        match cmd {
            Cmd::LoadPeerColors => {
                let out = self.out.clone();
                tokio::spawn(async move {
                    let names = options(client.invoke(&tl::functions::help::GetPeerColors { hash: 0 }).await, false);
                    let profiles = options(client.invoke(&tl::functions::help::GetPeerProfileColors { hash: 0 }).await, true);
                    out.send(Ev::PeerColors { names, profiles });
                });
            }
            Cmd::LoadEmojiStatuses => {
                let out = self.out.clone();
                tokio::spawn(async move {
                    let mut ids = Vec::new();
                    status_ids(client.invoke(&tl::functions::account::GetRecentEmojiStatuses { hash: 0 }).await, &mut ids);
                    status_ids(client.invoke(&tl::functions::account::GetDefaultEmojiStatuses { hash: 0 }).await, &mut ids);
                    out.send(Ev::EmojiStatuses(ids));
                });
            }
            Cmd::LoadBackgroundEmojis => {
                let out = self.out.clone();
                tokio::spawn(async move {
                    match client.invoke(&tl::functions::account::GetDefaultBackgroundEmojis { hash: 0 }).await {
                        Ok(tl::enums::EmojiList::List(l)) => out.send(Ev::BackgroundEmojis(l.document_id)),
                        Ok(_) => {}
                        Err(e) => super::log_error(&lf!("Візерунки профілю: {e}", "Profile patterns: {e}")),
                    }
                });
            }
            Cmd::SetNameColor { profile, color, emoji } => {
                let what = if profile { l!("Колір профілю", "Profile colour") } else { l!("Колір імені", "Name colour") };
                let color = (color.is_some() || emoji.is_some()).then(|| tl::types::PeerColor { color, background_emoji_id: emoji }.into());
                client.invoke(&tl::functions::account::UpdateColor { for_profile: profile, color }).await.map_err(|e| premium_error(&e, what))?;
                self.load_profile().await?;
                self.out.send(Ev::Notice(lf!("{what} збережено", "{what} saved")));
            }
            Cmd::SetEmojiStatus { id, until } => {
                let emoji_status = match id {
                    Some(document_id) => tl::types::EmojiStatus { document_id, until }.into(),
                    None => tl::enums::EmojiStatus::Empty,
                };
                let what = l!("Емодзі-статус", "Emoji status");
                client.invoke(&tl::functions::account::UpdateEmojiStatus { emoji_status }).await.map_err(|e| premium_error(&e, what))?;
                self.load_profile().await?;
            }
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gift(collectible_id: i64, until: i32) -> tl::enums::EmojiStatus {
        tl::types::EmojiStatusCollectible {
            collectible_id,
            document_id: 1,
            title: "Gift".into(),
            slug: String::new(),
            pattern_document_id: 2,
            center_color: 0x102030,
            edge_color: 0x405060,
            pattern_color: 0,
            text_color: 0,
            until: Some(until),
        }
        .into()
    }

    #[test]
    fn collectible_stripe_starts_with_the_accent_once() {
        assert_eq!(collectible_tones(0x112233, &[0x445566, 0x112233, 0x778899]), vec![0x112233, 0x445566, 0x778899]);
        assert_eq!(collectible_tones(-1, &[]), vec![0xff_ffff]);
    }

    #[test]
    fn expired_status_is_gone_with_its_cover() {
        assert_eq!(status_look(&gift(7, 1)), StatusLook::default());
    }

    #[test]
    fn live_status_keeps_its_expiry_and_cover() {
        let until = jiff::Timestamp::now().as_second() as i32 + 600;
        let look = status_look(&gift(8, until));
        assert_eq!((look.id, look.until), (Some(1), Some(until)));
        let cover = look.cover.expect("a collectible status has a cover");
        assert_eq!((cover.pattern, cover.gift.as_str()), (Some(2), "Gift"));
        assert!(cover.color.is_some_and(crate::glass::is_collectible));
    }
}
