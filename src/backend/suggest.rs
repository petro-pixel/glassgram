//! Composer helpers: link previews, members for @mentions, bot commands.

use grammers_client::media::{Media, Photo};
use grammers_client::message::Message;
use grammers_client::peer::Peer;
use grammers_client::session::types::{PeerId, PeerKind};
use grammers_client::{Client, tl};
use serde::{Deserialize, Serialize};

use super::{Ev, ImgKey, Loader, Worker, best_thumb, log_error, PHOTO_PT};
use crate::format;
use crate::i18n::{l, lf};

/// How many members the @mention popup shows.
const MEMBERS_LIMIT: usize = 50;

/// Link preview (`webPage`), shown as a card under the text like in Telegram.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct WebPageInfo {
    pub id: i64,
    pub url: String,
    pub site: String,
    pub title: String,
    pub description: String,
    /// Has a picture: in a bubble it is loaded as the message thumbnail.
    pub photo: bool,
    /// The server has an Instant View of it (`cached_page`): the card gets an "Instant View" button.
    #[serde(default)]
    pub iv: bool,
    /// What the card stands for: a link, or media drawn the same way.
    #[serde(default)]
    pub card: CardKind,
}

/// Media drawn as a link card; a click on it does what the kind says.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CardKind {
    #[default]
    Link,
    /// A bot game (`messageMediaGame`): a click plays it.
    Game,
    /// A giveaway or its results: a click shows where it stands for us.
    Giveaway,
    /// A Premium gift code service message (the slug is in `url`): a click shows the code.
    GiftCode,
    /// A bot's invoice: shown only, paying waits for the payments review.
    Invoice,
}

/// Chat member or guest AI bot for the @mention popup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mentionable {
    pub id: PeerId,
    pub name: String,
    /// Without `@`; empty when the user has no username.
    pub username: String,
    pub bot: bool,
    /// Guest AI bot (`user.bot_guestchat`): shown with an AI badge and available in private chats.
    pub guest_ai: bool,
}

/// Bot command for the `/` menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BotCmd {
    /// Bot username without `@`: in groups with several bots the command goes as `/cmd@bot`.
    pub bot: String,
    pub command: String,
    pub description: String,
    /// Replies are only visible to the sender (`botCommand.ephemeral`).
    pub ephemeral: bool,
}

/// Card from `webPage`; pending or empty pages are not shown.
pub(super) fn web_page(w: &tl::enums::WebPage) -> Option<WebPageInfo> {
    let tl::enums::WebPage::Page(p) = w else { return None };
    let info = WebPageInfo {
        id: p.id,
        url: p.url.clone(),
        site: p.site_name.clone().unwrap_or_else(|| p.display_url.split('/').next().unwrap_or_default().to_owned()),
        title: p.title.clone().or_else(|| p.author.clone()).unwrap_or_default(),
        description: p.description.clone().unwrap_or_default(),
        photo: matches!(p.photo, Some(tl::enums::Photo::Photo(_))),
        iv: p.cached_page.is_some(),
        card: CardKind::Link,
    };
    (!info.title.is_empty() || !info.description.is_empty() || info.photo).then_some(info)
}

pub(super) fn message_web_page(m: &Message) -> Option<WebPageInfo> {
    if let Some(g) = game(m) {
        return Some(WebPageInfo {
            id: g.id,
            url: String::new(),
            site: l!("Гра", "Game").to_owned(),
            title: g.title.clone(),
            description: g.description.clone(),
            photo: matches!(g.photo, tl::enums::Photo::Photo(_)),
            iv: false,
            card: CardKind::Game,
        });
    }
    if let Some(card) = super::giveaways::card(m).or_else(|| super::giftcodes::card(m)).or_else(|| super::invoices::card(m)) {
        return Some(card);
    }
    match m.media() {
        Some(Media::WebPage(w)) => web_page(&w.raw.webpage),
        _ => None,
    }
}

/// A bot game in the message; grammers has no media kind for it.
fn game(m: &Message) -> Option<&tl::types::Game> {
    match &m.raw {
        tl::enums::Message::Message(tl::types::Message { media: Some(tl::enums::MessageMedia::Game(g)), .. }) => {
            let tl::enums::Game::Game(g) = &g.game;
            Some(g)
        }
        _ => None,
    }
}

fn page_photo(w: &tl::enums::WebPage) -> Option<Photo> {
    match w {
        tl::enums::WebPage::Page(p) => p.photo.clone().map(Photo::from_raw),
        _ => None,
    }
}

impl Loader {
    /// Link preview picture, under the same key as a message photo.
    pub(super) fn web_page_photo(&self, peer: PeerId, m: &Message) {
        if let Some(g) = game(m) {
            let file = format!("g{}_{}.jpg", peer.bot_api_dialog_id_unchecked(), m.id());
            return self.page_photo(ImgKey::Photo(peer, m.id()), file, Photo::from_raw(g.photo.clone()));
        }
        let Some(Media::WebPage(w)) = m.media() else { return };
        let Some(photo) = page_photo(&w.raw.webpage) else { return };
        let file = format!("w{}_{}.jpg", peer.bot_api_dialog_id_unchecked(), m.id());
        self.page_photo(ImgKey::Photo(peer, m.id()), file, photo);
    }

    pub(super) fn page_photo(&self, key: ImgKey, file: String, photo: Photo) {
        match best_thumb(&photo) {
            Some(size) => self.fetch(key, file, PHOTO_PT, size),
            None => self.fetch(key, file, PHOTO_PT, photo),
        }
    }
}

impl Worker {
    /// Preview for the link being typed; always answers so the UI stops waiting.
    pub(super) fn web_preview(&self, text: String) -> Result<(), String> {
        let client = self.client()?;
        let (out, loader) = (self.out.clone(), self.loader.clone());
        tokio::spawn(async move {
            let (message, entities) = format::parse(&text);
            let req = tl::functions::messages::GetWebPagePreview { message, entities: (!entities.is_empty()).then_some(entities) };
            let page = match client.invoke(&req).await {
                Ok(tl::enums::messages::WebPagePreview::Preview(p)) => match p.media {
                    tl::enums::MessageMedia::WebPage(w) => {
                        let info = web_page(&w.webpage);
                        if let (Some(info), Some(photo), Some(loader)) = (&info, page_photo(&w.webpage), &loader) {
                            loader.page_photo(ImgKey::WebPage(info.id), format!("wp{}.jpg", info.id), photo);
                        }
                        info
                    }
                    _ => None,
                },
                Err(e) => {
                    log_error(&format!("webpage preview: {e}"));
                    None
                }
            };
            out.send(Ev::WebPreview { text, page });
        });
        Ok(())
    }

    /// Group or channel members matching a search (for @mentions).
    pub(super) fn load_members(&self, peer: PeerId, query: String) -> Result<(), String> {
        let client = self.client()?;
        let r = self.peer_ref(peer)?;
        let (out, loader, refs) = (self.out.clone(), self.loader.clone(), self.refs.clone());
        tokio::spawn(async move {
            // A basic group returns everyone at once, so we filter locally; supergroups search server-side.
            let filter = tl::types::ChannelParticipantsSearch { q: query.clone() }.into();
            let mut iter = client.iter_participants(r).filter(filter);
            let needle = query.to_lowercase();
            let mut members = Vec::new();
            loop {
                match iter.next().await {
                    Ok(Some(p)) => {
                        let u = p.user;
                        let (name, username) = (u.full_name(), u.username().unwrap_or_default().to_owned());
                        if u.is_self() || !(name.to_lowercase().contains(&needle) || username.to_lowercase().starts_with(&needle)) {
                            continue;
                        }
                        let guest_ai = matches!(&u.raw, tl::enums::User::User(raw) if raw.bot_guestchat);
                        members.push(Mentionable { id: u.id(), name, username, bot: u.is_bot(), guest_ai });
                        let peer = Peer::User(u);
                        // Access for later requests about this member (search by sender).
                        if let Ok(Some(r)) = peer.to_ref().await {
                            refs.lock().unwrap().insert(r.id, r);
                        }
                        if let Some(l) = &loader {
                            l.avatar(&peer);
                        }
                        if members.len() >= MEMBERS_LIMIT {
                            break;
                        }
                    }
                    Ok(None) => break,
                    Err(e) => {
                        log_error(&format!("participants: {e}"));
                        break;
                    }
                }
            }
            out.send(Ev::Mentions { peer, query, members });
        });
        Ok(())
    }

    /// Frequent guest AI bots from `contacts.getTopPeers(bots_guestchat)`.
    pub(super) fn load_guest_bots(&self) -> Result<(), String> {
        let client = self.client()?;
        let (out, loader, refs) = (self.out.clone(), self.loader.clone(), self.refs.clone());
        tokio::spawn(async move {
            let req = tl::functions::contacts::GetTopPeers {
                correspondents: false,
                bots_pm: false,
                bots_inline: false,
                phone_calls: false,
                forward_users: false,
                forward_chats: false,
                groups: false,
                channels: false,
                bots_app: false,
                bots_guestchat: true,
                offset: 0,
                limit: MEMBERS_LIMIT as i32,
                hash: 0,
            };
            let bots = match client.invoke(&req).await {
                Ok(res) => {
                    let (bots, raw_users) = guest_bots_from_top_peers(&res);
                    remember_guest_users(&client, &refs, loader.as_ref(), raw_users).await;
                    bots
                }
                Err(e) => {
                    log_error(&format!("guest bots: {e}"));
                    Vec::new()
                }
            };
            out.send(Ev::GuestBots(bots));
        });
        Ok(())
    }

    /// Searches guest AI bots via `contacts.search`, keeping only `bot_guestchat` users.
    pub(super) fn search_guest_bots(&self, query: String) -> Result<(), String> {
        let client = self.client()?;
        let (out, loader, refs) = (self.out.clone(), self.loader.clone(), self.refs.clone());
        tokio::spawn(async move {
            let req = tl::functions::contacts::Search { broadcasts: false, bots: true, q: query.clone(), limit: 30 };
            let bots = match client.invoke(&req).await {
                Ok(res) => {
                    let (bots, raw_users) = guest_bots_from_found(&res);
                    remember_guest_users(&client, &refs, loader.as_ref(), raw_users).await;
                    bots
                }
                Err(e) => {
                    log_error(&format!("search guest bots: {e}"));
                    Vec::new()
                }
            };
            out.send(Ev::GuestBotsFound { query, bots });
        });
        Ok(())
    }

    /// Chat bot commands, from `bot_info` of the full user or chat.
    pub(super) fn load_bot_commands(&self, peer: PeerId) -> Result<(), String> {
        let client = self.client()?;
        let r = self.peer_ref(peer)?;
        let out = self.out.clone();
        tokio::spawn(async move {
            match bot_commands(&client, r).await {
                Ok((commands, menu)) => {
                    if let Some((text, url)) = menu {
                        out.send(Ev::BotMenuApp { peer, text, url });
                    }
                    out.send(Ev::BotCommands { peer, commands });
                }
                Err(e) => {
                    log_error(&e);
                    out.send(Ev::BotCommands { peer, commands: Vec::new() });
                }
            }
        });
        Ok(())
    }
}

async fn remember_guest_users(client: &Client, refs: &super::Refs, loader: Option<&Loader>, users: Vec<tl::enums::User>) {
    for raw in users {
        let peer = Peer::User(grammers_client::peer::User::from_raw(client, raw));
        if let Ok(Some(r)) = peer.to_ref().await {
            refs.lock().unwrap().insert(r.id, r);
        }
        if let Some(l) = loader {
            l.avatar(&peer);
        }
    }
}

fn mentionable_of_user(u: &tl::types::User) -> Mentionable {
    let full = format!("{} {}", u.first_name.as_deref().unwrap_or_default(), u.last_name.as_deref().unwrap_or_default()).trim().to_owned();
    let username = u.username.clone().unwrap_or_default();
    let name = if full.is_empty() { username.clone() } else { full };
    Mentionable { id: PeerId::user_unchecked(u.id), name, username, bot: u.bot, guest_ai: u.bot_guestchat }
}

/// Extracts `bot_guestchat` users in `BotsGuestChat` top-peer rating order.
fn guest_bots_from_top_peers(res: &tl::enums::contacts::TopPeers) -> (Vec<Mentionable>, Vec<tl::enums::User>) {
    let tl::enums::contacts::TopPeers::Peers(p) = res else { return (Vec::new(), Vec::new()) };
    let ordered: Vec<i64> = p
        .categories
        .iter()
        .filter_map(|tl::enums::TopPeerCategoryPeers::Peers(cat)| {
            matches!(cat.category, tl::enums::TopPeerCategory::BotsGuestChat).then_some(&cat.peers)
        })
        .flatten()
        .filter_map(|tl::enums::TopPeer::Peer(tp)| match &tp.peer {
            tl::enums::Peer::User(u) => Some(u.user_id),
            _ => None,
        })
        .collect();
    let mut bots = Vec::new();
    let mut raw = Vec::new();
    let mut push = |u_enum: &tl::enums::User| {
        if let tl::enums::User::User(u) = u_enum
            && u.bot_guestchat
            && !bots.iter().any(|b: &Mentionable| b.id == PeerId::user_unchecked(u.id))
        {
            bots.push(mentionable_of_user(u));
            raw.push(u_enum.clone());
        }
    };
    for id in ordered {
        if let Some(u) = p.users.iter().find(|u| matches!(u, tl::enums::User::User(x) if x.id == id)) {
            push(u);
        }
    }
    (bots, raw)
}

/// Extracts `bot_guestchat` users from `contacts.search` results.
fn guest_bots_from_found(res: &tl::enums::contacts::Found) -> (Vec<Mentionable>, Vec<tl::enums::User>) {
    let tl::enums::contacts::Found::Found(f) = res;
    let mut bots = Vec::new();
    let mut raw = Vec::new();
    for u_enum in &f.users {
        if let tl::enums::User::User(u) = u_enum
            && u.bot_guestchat
            && !bots.iter().any(|b: &Mentionable| b.id == PeerId::user_unchecked(u.id))
        {
            bots.push(mentionable_of_user(u));
            raw.push(u_enum.clone());
        }
    }
    (bots, raw)
}

fn bot_cmd_from_tl(bot: String, c: tl::types::BotCommand) -> BotCmd {
    BotCmd { bot, command: c.command, description: c.description, ephemeral: c.ephemeral }
}

/// Commands, and the bot's mini app menu button (text, URL) when it has one instead of commands.
async fn bot_commands(client: &Client, r: grammers_client::session::types::PeerRef) -> Result<(Vec<BotCmd>, Option<(String, String)>), String> {
    let err = |e| lf!("Команди бота: {e}", "Bot commands: {e}");
    let (infos, users) = match r.id.kind() {
        PeerKind::User => {
            let tl::enums::users::UserFull::Full(f) = client.invoke(&tl::functions::users::GetFullUser { id: r.into() }).await.map_err(err)?;
            let tl::enums::UserFull::Full(full) = f.full_user;
            (full.bot_info.into_iter().collect::<Vec<_>>(), f.users)
        }
        PeerKind::Chat => {
            let req = tl::functions::messages::GetFullChat { chat_id: r.id.bare_id_unchecked() };
            let tl::enums::messages::ChatFull::Full(f) = client.invoke(&req).await.map_err(err)?;
            (chat_bot_info(f.full_chat), f.users)
        }
        PeerKind::Channel => {
            let tl::enums::messages::ChatFull::Full(f) = client.invoke(&tl::functions::channels::GetFullChannel { channel: r.into() }).await.map_err(err)?;
            (chat_bot_info(f.full_chat), f.users)
        }
    };
    let username = |id: i64| {
        users.iter().find_map(|u| match u {
            tl::enums::User::User(u) if u.id == id => u.username.clone(),
            _ => None,
        })
    };
    let mut out = Vec::new();
    let mut menu = None;
    for tl::enums::BotInfo::Info(info) in infos {
        if let Some(tl::enums::BotMenuButton::Button(b)) = &info.menu_button {
            menu = Some((b.text.clone(), b.url.clone()));
        }
        let bot = info.user_id.and_then(username).unwrap_or_default();
        for tl::enums::BotCommand::Command(c) in info.commands.unwrap_or_default() {
            out.push(bot_cmd_from_tl(bot.clone(), c));
        }
    }
    Ok((out, menu))
}

fn chat_bot_info(full: tl::enums::ChatFull) -> Vec<tl::enums::BotInfo> {
    match full {
        tl::enums::ChatFull::Full(c) => c.bot_info.unwrap_or_default(),
        tl::enums::ChatFull::ChannelFull(c) => c.bot_info,
        tl::enums::ChatFull::CommunityFull(_) => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_user(id: i64, first: &str, username: &str, bot: bool, guest: bool) -> tl::enums::User {
        tl::types::User {
            is_self: false,
            contact: false,
            mutual_contact: false,
            deleted: false,
            bot,
            bot_chat_history: false,
            bot_nochats: false,
            verified: false,
            restricted: false,
            min: false,
            bot_inline_geo: false,
            support: false,
            scam: false,
            apply_min_photo: false,
            fake: false,
            bot_attach_menu: false,
            premium: false,
            attach_menu_enabled: false,
            bot_can_edit: false,
            close_friend: false,
            stories_hidden: false,
            stories_unavailable: false,
            contact_require_premium: false,
            bot_business: false,
            bot_has_main_app: false,
            bot_forum_view: false,
            bot_forum_can_manage_topics: false,
            bot_can_manage_bots: false,
            bot_guestchat: guest,
            bot_guard: false,
            bot_forum_sidebar: false,
            id,
            access_hash: Some(1),
            first_name: Some(first.into()),
            last_name: None,
            username: Some(username.into()),
            phone: None,
            photo: None,
            status: None,
            bot_info_version: None,
            restriction_reason: None,
            bot_inline_placeholder: None,
            lang_code: None,
            emoji_status: None,
            usernames: None,
            stories_max_id: None,
            color: None,
            profile_color: None,
            bot_active_users: None,
            bot_verification_icon: None,
            send_paid_messages_stars: None,
            linked_community_id: None,
        }
        .into()
    }

    #[test]
    fn extracts_guest_bots_from_top_peers_and_search() {
        let regular = test_user(1, "Plain Bot", "plainbot", true, false);
        let ai_first = test_user(2, "AI Alpha", "ai_alpha", true, true);
        let ai_second = test_user(3, "AI Beta", "ai_beta", true, true);
        let top = tl::enums::contacts::TopPeers::Peers(tl::types::contacts::TopPeers {
            categories: vec![tl::types::TopPeerCategoryPeers {
                category: tl::enums::TopPeerCategory::BotsGuestChat,
                count: 2,
                peers: vec![
                    tl::types::TopPeer { peer: tl::types::PeerUser { user_id: 3 }.into(), rating: 2.0 }.into(),
                    tl::types::TopPeer { peer: tl::types::PeerUser { user_id: 1 }.into(), rating: 1.5 }.into(),
                    tl::types::TopPeer { peer: tl::types::PeerUser { user_id: 2 }.into(), rating: 1.0 }.into(),
                ],
            }
            .into()],
            chats: Vec::new(),
            users: vec![regular.clone(), ai_first.clone(), ai_second.clone()],
        });
        let (bots, _) = guest_bots_from_top_peers(&top);
        assert_eq!(bots.len(), 2);
        assert_eq!(bots[0].username, "ai_beta");
        assert_eq!(bots[1].username, "ai_alpha");
        assert!(bots.iter().all(|b| b.guest_ai));

        let found = tl::enums::contacts::Found::Found(tl::types::contacts::Found {
            my_results: Vec::new(),
            results: Vec::new(),
            chats: Vec::new(),
            users: vec![regular, ai_first.clone(), ai_first],
        });
        let (searched, _) = guest_bots_from_found(&found);
        assert_eq!(searched.len(), 1);
        assert_eq!(searched[0].username, "ai_alpha");
    }

    #[test]
    fn bot_command_preserves_ephemeral_flag() {
        let eph = bot_cmd_from_tl("helper".into(), tl::types::BotCommand { ephemeral: true, command: "secret".into(), description: "Only you".into() });
        let pub_cmd = bot_cmd_from_tl("helper".into(), tl::types::BotCommand { ephemeral: false, command: "help".into(), description: "Public".into() });
        assert!(eph.ephemeral);
        assert!(!pub_cmd.ephemeral);
    }
}
