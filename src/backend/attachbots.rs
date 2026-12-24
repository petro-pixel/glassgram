//! Bots in the attachment menu (`messages.getAttachMenuBots`): their mini apps open for the
//! current chat from the 📎 menu. `t.me/<bot>?startattach` adds a bot after the user agrees.

use eframe::egui::ColorImage;
use grammers_client::peer::{Peer, User};
use grammers_client::session::types::PeerId;
use grammers_client::tl;

use super::convert::peer_title;
use super::loader::DocLoc;
use super::{Cmd, Ev, ImgKey, Worker};
use crate::i18n::lf;

/// Largest SVG icon downloaded for an attachment menu bot.
const MAX_SVG_BYTES: i64 = 64 * 1024;

/// Chat types an attachment menu bot works in (`AttachMenuPeerType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachPeer {
    /// The chat with the bot itself.
    SameBot,
    /// Chats with other bots.
    Bot,
    /// Private chats with people.
    User,
    Group,
    Channel,
}

/// A bot of the attachment menu.
#[derive(Debug, Clone, PartialEq)]
pub struct AttachBot {
    pub bot: PeerId,
    pub name: String,
    pub peer_types: Vec<AttachPeer>,
    /// Not added to the menu by the user yet.
    pub inactive: bool,
    /// Adding it asks to let the bot message us.
    pub write_access: bool,
    /// Shown in the 📎 menu (some bots live only in the side menu).
    pub in_menu: bool,
    /// Shown in the side / new-chat menu (`show_in_side_menu`).
    pub in_side_menu: bool,
}

/// Turns a monochrome SVG into a white-alpha `ColorImage` so egui can tint it with `ink()`.
pub fn svg_icon_image(svg: &str) -> Option<ColorImage> {
    let (mask, w) = crate::wallpaper::pattern_mask(svg, 36)?;
    let h = mask.len() / w as usize;
    let mut rgba = Vec::with_capacity(mask.len() * 4);
    for a in mask {
        rgba.extend_from_slice(&[255, 255, 255, a]);
    }
    Some(ColorImage::from_rgba_unmultiplied([w as usize, h], &rgba))
}

fn pick_svg_icon(icons: &[tl::enums::AttachMenuBotIcon]) -> Option<tl::types::Document> {
    let docs: Vec<(&str, &tl::types::Document)> = icons
        .iter()
        .filter_map(|tl::enums::AttachMenuBotIcon::Icon(i)| match &i.icon {
            tl::enums::Document::Document(d) if d.mime_type == "image/svg+xml" && d.size > 0 && d.size <= MAX_SVG_BYTES => Some((i.name.as_str(), d)),
            _ => None,
        })
        .collect();
    for preferred in ["default_static", "macos_side_menu", "ios_static"] {
        if let Some((_, d)) = docs.iter().find(|(n, _)| *n == preferred) {
            return Some((*d).clone());
        }
    }
    docs.first().map(|(_, d)| (*d).clone())
}

fn spawn_bot_icon(client: grammers_client::Client, out: super::Emitter, bot: PeerId, doc: tl::types::Document) {
    let path = crate::platform::data_dir().join("cache").join(format!("attach_{}.svg", doc.id));
    tokio::spawn(async move {
        if !path.exists() {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let part = path.with_extension("part");
            if client.download_media(&DocLoc { doc, thumb: String::new() }, &part).await.is_err() {
                let _ = std::fs::remove_file(&part);
                return;
            }
            if std::fs::rename(&part, &path).is_err() {
                let _ = std::fs::remove_file(&part);
                return;
            }
        }
        let Ok(svg) = std::fs::read_to_string(&path) else { return };
        if let Some(image) = svg_icon_image(&svg) {
            out.send(Ev::Image { key: ImgKey::AttachIcon(bot), image });
        }
    });
}

impl Worker {
    pub(super) async fn attach_bots_cmd(&mut self, cmd: Cmd) -> Result<(), String> {
        let client = self.client()?;
        match cmd {
            Cmd::LoadAttachBots { hash } => self.load_attach_bots(hash).await?,
            Cmd::OpenAttachLink { peer, username, start_param, choose } => {
                let bot = self.resolve(&username).await?;
                let b = self.peer_ref(bot)?;
                let tl::enums::AttachMenuBotsBot::Bot(res) = client
                    .invoke(&tl::functions::messages::GetAttachMenuBot { bot: b.into() })
                    .await
                    .map_err(|e| lf!("@{username} не працює в меню вкладень: {e}", "@{username} doesn't work in the attachment menu: {e}"))?;
                let users = self.remember_users(res.users).await;
                if let Some((bot, icon)) = attach_bot(res.bot, &users) {
                    if let Some(doc) = icon {
                        spawn_bot_icon(client.clone(), self.out.clone(), bot.bot, doc);
                    }
                    self.out.send(Ev::AttachBotFound { peer, bot, start_param, choose });
                }
            }
            Cmd::ToggleAttachBot { bot, enabled, write_allowed } => {
                let b = self.peer_ref(bot)?;
                let req = tl::functions::messages::ToggleBotInAttachMenu { write_allowed, bot: b.into(), enabled };
                client.invoke(&req).await.map_err(|e| lf!("Меню вкладень не змінено: {e}", "Attachment menu not changed: {e}"))?;
                self.out.send(Ev::AttachBotToggled { bot, enabled });
                // The changed list comes with a new hash.
                self.load_attach_bots(0).await?;
            }
            _ => {}
        }
        Ok(())
    }

    /// The list, unless the server says the one with `hash` is still current.
    async fn load_attach_bots(&self, hash: i64) -> Result<(), String> {
        let client = self.client()?;
        let res = client
            .invoke(&tl::functions::messages::GetAttachMenuBots { hash })
            .await
            .map_err(|e| lf!("Меню вкладень: {e}", "Attachment menu: {e}"))?;
        let tl::enums::AttachMenuBots::Bots(res) = res else { return Ok(()) };
        let users = self.remember_users(res.users).await;
        let mut bots = Vec::new();
        for raw in res.bots {
            if let Some((bot, icon)) = attach_bot(raw, &users) {
                if let Some(doc) = icon {
                    spawn_bot_icon(client.clone(), self.out.clone(), bot.bot, doc);
                }
                bots.push(bot);
            }
        }
        self.out.send(Ev::AttachBots { hash: res.hash, bots });
        Ok(())
    }

    /// Access to the bots (for `requestWebView`) and their avatars, which stand for their icons.
    async fn remember_users(&self, raw: Vec<tl::enums::User>) -> Vec<Peer> {
        let Ok(client) = self.client() else { return Vec::new() };
        let mut users = Vec::new();
        for u in raw {
            let peer = Peer::User(User::from_raw(&client, u));
            if self.remember(&peer).await {
                users.push(peer);
            }
        }
        users
    }
}

/// Our view of a bot and its SVG icon document if present; `None` when its user didn't come with it.
fn attach_bot(raw: tl::enums::AttachMenuBot, users: &[Peer]) -> Option<(AttachBot, Option<tl::types::Document>)> {
    let tl::enums::AttachMenuBot::Bot(b) = raw;
    let user = users.iter().find(|p| p.id().bare_id_unchecked() == b.bot_id)?;
    let icon = pick_svg_icon(&b.icons);
    let peer_types = b
        .peer_types
        .unwrap_or_default()
        .into_iter()
        .map(|t| match t {
            tl::enums::AttachMenuPeerType::SameBotPm => AttachPeer::SameBot,
            tl::enums::AttachMenuPeerType::BotPm => AttachPeer::Bot,
            tl::enums::AttachMenuPeerType::Pm => AttachPeer::User,
            tl::enums::AttachMenuPeerType::Chat => AttachPeer::Group,
            tl::enums::AttachMenuPeerType::Broadcast => AttachPeer::Channel,
        })
        .collect();
    Some((
        AttachBot {
            bot: user.id(),
            name: peer_title(user),
            peer_types,
            inactive: b.inactive,
            write_access: b.request_write_access,
            in_menu: b.show_in_attach_menu,
            in_side_menu: b.show_in_side_menu,
        },
        icon,
    ))
}
