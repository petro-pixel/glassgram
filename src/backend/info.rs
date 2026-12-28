//! Chat info: profile, members, shared media, notifications, leaving and deleting.

use std::path::PathBuf;

use grammers_client::Client;
use grammers_client::media::Downloadable;
use grammers_client::peer::Peer;
use grammers_client::session::types::{PeerId, PeerKind, PeerRef};
use grammers_client::tl;

use super::{AdminRights, Birthday, ChatInfo, ChatRights, Cmd, Ev, ReactionMode, Worker, clock, convert, data_dir, found_chat, local, log_error, peer_title, remember_name};
use crate::i18n::{l, lf, lp};

/// Smallest group whose member list may be hidden (`hidden_members_group_size_min` in the app config).
const HIDDEN_MEMBERS_MIN: i32 = 100;
/// How many members we show at once; beyond that, search.
const MEMBERS_LIMIT: usize = 200;
/// Shared media page size.
pub const SHARED_PAGE: usize = 60;
/// Mute with no end date, as Telegram does it.
pub const MUTE_FOREVER: i32 = i32::MAX;

/// Shared media tabs, as in the Telegram Desktop profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SharedKind {
    Media,
    Files,
    Links,
    Voice,
    Gifs,
}

impl SharedKind {
    pub const ALL: [Self; 5] = [Self::Media, Self::Files, Self::Links, Self::Voice, Self::Gifs];

    pub fn title(self) -> &'static str {
        match self {
            Self::Media => l!("Медіа", "Media"),
            Self::Files => l!("Файли", "Files"),
            Self::Links => l!("Посилання", "Links"),
            Self::Voice => l!("Голосові", "Voice"),
            Self::Gifs => "GIF",
        }
    }

    pub(super) fn filter(self) -> tl::enums::MessagesFilter {
        use tl::enums::MessagesFilter as F;
        match self {
            Self::Media => F::InputMessagesFilterPhotoVideo,
            Self::Files => F::InputMessagesFilterDocument,
            Self::Links => F::InputMessagesFilterUrl,
            // Telegram Desktop lists round videos together with voice messages.
            Self::Voice => F::InputMessagesFilterRoundVoice,
            Self::Gifs => F::InputMessagesFilterGif,
        }
    }
}

/// Notification settings of one chat.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct NotifyState {
    /// Unix time muted until (0 = on, `MUTE_FOREVER` = forever).
    pub mute_until: i32,
    pub silent: bool,
    /// The chat has no mute setting of its own and follows its category.
    pub inherit: bool,
    /// The chat's own sound; `None` follows its category.
    pub sound: Option<super::Sound>,
}

impl NotifyState {
    pub fn muted(&self) -> bool {
        self.mute_until as i64 > jiff::Timestamp::now().as_second()
    }

    /// Caption: "On", "Muted until 14:30", "Off".
    pub fn label(&self) -> String {
        if !self.muted() {
            return if self.silent { l!("Увімкнено, без звуку", "On, silent").to_owned() } else { l!("Увімкнено", "On").to_owned() };
        }
        // Telegram stores "forever" as a date years ahead, so we just say "Off".
        let Ok(t) = jiff::Timestamp::from_second(self.mute_until as i64) else { return l!("Вимкнено", "Off").to_owned() };
        if self.mute_until as i64 - jiff::Timestamp::now().as_second() > 365 * 86400 {
            return l!("Вимкнено", "Off").to_owned();
        }
        let (z, now) = (local(t), jiff::Zoned::now());
        if z.date() == now.date() {
            lf!("Вимкнено до {}", "Muted until {}", clock(t))
        } else {
            lf!("Вимкнено до {} {}", "Muted until {} {}", z.strftime("%d.%m"), clock(t))
        }
    }

    pub(super) fn from_raw(raw: &tl::enums::PeerNotifySettings) -> Self {
        let tl::enums::PeerNotifySettings::Settings(n) = raw;
        // Desktops read `other_sound`; the phone ones have their own.
        let sound = n.other_sound.as_ref().map(super::Sound::from_raw);
        Self { mute_until: n.mute_until.unwrap_or(0), silent: n.silent.unwrap_or(false), inherit: n.mute_until.is_none(), sound }
    }
}

/// Full data for the info panel.
#[derive(Debug, Clone, Default)]
pub struct ChatDetails {
    /// Group/channel description or user bio.
    pub about: String,
    /// Without the "@".
    pub username: String,
    pub phone: String,
    /// Invite link (admins have one).
    pub invite: String,
    pub members: Option<i32>,
    pub online: Option<i32>,
    pub admins: Option<i32>,
    /// May invite: can create a link when there is none yet.
    pub admin: bool,
    /// We own the group or channel: "Delete" removes it for everyone instead of leaving.
    pub creator: bool,
    /// Member list is visible (in channels, only to admins).
    pub can_view_members: bool,
    /// Groups in common with the user.
    pub common: i32,
    /// We blocked this user (or stopped this bot).
    pub blocked: bool,
    /// A user's birthday, if they share it.
    pub birthday: Option<Birthday>,
    /// A business account's address and opening hours.
    pub business: Option<super::BusinessInfo>,
    /// A user's other active usernames, without "@".
    pub usernames: Vec<String>,
    /// The channel a user shows in their profile.
    pub channel: Option<ChatInfo>,
    /// Gifts shown in the profile.
    pub gifts: i32,
    /// We may change the title, photo, description and permissions.
    pub can_edit: bool,
    /// Default member permissions (groups only).
    pub rights: Option<ChatRights>,
    /// Slow mode in seconds (supergroups only).
    pub slowmode: Option<i32>,
    /// Allowed reactions, when we may change them.
    pub reactions: Option<ReactionMode>,
    /// Member list hidden from members (supergroups we edit).
    pub members_hidden: Option<bool>,
    /// Aggressive anti-spam (supergroups we edit).
    pub antispam: Option<bool>,
    /// Author signatures under posts (channels we edit).
    pub signatures: Option<bool>,
    /// Automatic translation for channel posts (broadcast channels we edit).
    pub autotranslation: Option<bool>,
    /// Sponsored messages turned off in the channel (broadcast channels we edit).
    pub restricted_sponsored: Option<bool>,
    /// The channel's discussion group, or the group's channel.
    pub linked: Option<(PeerId, String)>,
    /// We may link or unlink a discussion group (channels we edit).
    pub can_link: bool,
    /// "Recent actions" is there for us (admins of channels and supergroups).
    pub admin_log: bool,
    /// Statistics are there for us (`can_view_stats`), with the DC that keeps them, if the server named it.
    pub stats: Option<Option<i32>>,
    pub notify: NotifyState,
    /// Item counts per shared media tab.
    pub counts: Vec<(SharedKind, i32)>,
    /// Messages here delete themselves after this many seconds (0 — never).
    pub ttl: i32,
    /// We may change that timer.
    pub can_ttl: bool,
    /// Our admin rights here (the owner has them all); `None` for members.
    pub my_rights: Option<AdminRights>,
    /// A basic group: admins have no separate rights, members no restrictions.
    pub basic_group: bool,
    /// Members may set their own tag (`edit_rank` is not banned by default).
    pub tag_self: bool,
    /// Join requests waiting for approval (admins who may invite).
    pub requests: i32,
    /// The group has welcome messages for new members (`has_welcome_messages`).
    pub has_welcome_messages: bool,
    /// The cover from the profile colour.
    pub cover: super::ProfileCover,
    /// The cover of a collectible status, which goes over that one while it's worn.
    pub status_cover: Option<super::ProfileCover>,
    /// The price per message (or a channel's direct messages), when we may change it.
    pub paid_price: Option<super::PaidPrice>,
    /// A bot vouches for this account (`bot_verification`): the badge's custom emoji and what it says.
    pub verification: Option<(i64, String)>,
    /// A bot's affiliate program: commission in permille and how many months it lasts.
    pub referral: Option<(i32, Option<i32>)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberRole {
    Member,
    Admin,
    Owner,
}

/// Group member, carried as a chat row so a click can open the private chat.
#[derive(Debug, Clone)]
pub struct Member {
    pub chat: ChatInfo,
    pub role: MemberRole,
    /// Admin title (custom rank).
    pub rank: String,
}

impl Worker {
    /// Info panel commands. Slow requests run in the background so the queue keeps moving.
    pub(super) async fn chat_info_cmd(&mut self, cmd: Cmd) -> Result<(), String> {
        let client = self.client()?;
        let out = self.out.clone();
        match cmd {
            Cmd::LoadChatInfo(peer) => {
                let r = self.peer_ref(peer)?;
                let notifs = self.notifs.clone();
                let (refs, names, loader) = (self.refs.clone(), self.names.clone(), self.loader.clone());
                tokio::spawn(async move {
                    let (res, video) = match details(&client, r, loader.as_ref()).await {
                        Ok((d, channel, video)) => (Ok((d, channel)), video),
                        Err(e) => (Err(e), None),
                    };
                    out.send(match res {
                        Ok((mut details, channel)) => {
                            details.notify = notifs.lock().unwrap().resolve(peer, details.notify);
                            // The personal channel opens from the profile without joining: keep access to it.
                            if let Some(ch) = channel
                                && let Ok(Some(cr)) = ch.to_ref().await
                            {
                                refs.lock().unwrap().insert(cr.id, cr);
                                names.lock().unwrap().insert(ch.id(), peer_title(&ch));
                                if let Some(l) = &loader {
                                    l.avatar(&ch);
                                }
                                let label = match &ch {
                                    Peer::Channel(c) => c.raw.participants_count.map(|n| lp!(n, ["{n} підписник", "{n} підписники", "{n} підписників"], ["{n} subscriber", "{n} subscribers"])),
                                    _ => None,
                                };
                                details.channel = Some(found_chat(&ch, label.unwrap_or_default()));
                            }
                            Ev::ChatDetails { peer, details }
                        }
                        Err(e) => Ev::Error(lf!("Інформація про чат: {e}", "Chat info: {e}")),
                    });
                    // After the details: the panel is useful at once, the video comes when it is ready.
                    if let Some(v) = video {
                        match fetch_avatar_video(&client, peer, v).await {
                            Ok(path) => out.send(Ev::AvatarVideo { peer, path }),
                            Err(e) => log_error(&lf!("Відеоаватар: {e}", "Video avatar: {e}")),
                        }
                    }
                });
            }
            Cmd::LoadMembers { peer, query, admins } => {
                let r = self.peer_ref(peer)?;
                let (refs, names, loader) = (self.refs.clone(), self.names.clone(), self.loader.clone());
                tokio::spawn(async move {
                    // Raw participants: the iterator keeps only admins' titles, not members' tags.
                    let (raw, users) = match super::member_tags::members(&client, r, &query, admins, MEMBERS_LIMIT as i32).await {
                        Ok(x) => x,
                        Err(e) => {
                            out.send(Ev::Error(lf!("Учасники: {e}", "Members: {e}")));
                            return;
                        }
                    };
                    let q = query.to_lowercase();
                    let mut list = Vec::new();
                    for (id, role, rank) in raw {
                        if admins && role == MemberRole::Member {
                            continue;
                        }
                        let Some(raw_user) = users.iter().find(|u| u.id() == id) else { continue };
                        let user = Peer::User(grammers_client::peer::User::from_raw(&client, raw_user.clone()));
                        let name = peer_title(&user);
                        let username = user.username().unwrap_or_default().to_lowercase();
                        if peer.kind() != PeerKind::Channel && !q.is_empty() && !name.to_lowercase().contains(&q) && !username.contains(&q) {
                            continue;
                        }
                        if let Ok(Some(r)) = user.to_ref().await {
                            refs.lock().unwrap().entry(user.id()).or_insert(r);
                        }
                        names.lock().unwrap().insert(user.id(), name);
                        if let Some(l) = &loader {
                            l.avatar(&user);
                        }
                        list.push(Member { chat: found_chat(&user, String::new()), role, rank });
                    }
                    // Like Telegram: owner, admins, then everyone else.
                    list.sort_by_key(|m| match m.role {
                        MemberRole::Owner => 0,
                        MemberRole::Admin => 1,
                        MemberRole::Member => 2,
                    });
                    out.send(Ev::Members { peer, query, admins, list });
                });
            }
            Cmd::ExportInvite(peer) => {
                let r = self.peer_ref(peer)?;
                let req = tl::functions::messages::ExportChatInvite {
                    legacy_revoke_permanent: false,
                    request_needed: false,
                    peer: r.into(),
                    expire_date: None,
                    usage_limit: None,
                    title: None,
                    subscription_pricing: None,
                };
                let res = client.invoke(&req).await.map_err(|e| lf!("Посилання не створено: {e}", "Link not created: {e}"))?;
                if let tl::enums::ExportedChatInvite::ChatInviteExported(x) = res {
                    out.send(Ev::Invite { peer, link: x.link });
                }
            }
            Cmd::LoadShared { peer, kind, before } => {
                let r = self.peer_ref(peer)?;
                let (names, loader) = (self.names.clone(), self.loader.clone());
                tokio::spawn(async move {
                    let mut iter = client.search_messages(r).filter(kind.filter()).limit(SHARED_PAGE);
                    if let Some(id) = before {
                        iter = iter.offset_id(id);
                    }
                    let mut msgs = Vec::new();
                    loop {
                        match iter.next().await {
                            Ok(Some(m)) => {
                                if let Some(l) = &loader {
                                    l.message_photo(peer, &m);
                                }
                                remember_name(&names, &m);
                                let mut msg = convert(&m, &names);
                                msg.peer = peer;
                                msgs.push(msg);
                            }
                            Ok(None) => break,
                            Err(e) => {
                                out.send(Ev::Error(lf!("Спільні медіа: {e}", "Shared media: {e}")));
                                return;
                            }
                        }
                    }
                    out.send(Ev::Shared { peer, kind, msgs, older: before.is_some() });
                });
            }
            Cmd::SetNotify { peer, mute_until, silent, sound } => {
                let r = self.peer_ref(peer)?;
                let req = tl::functions::account::UpdateNotifySettings {
                    peer: tl::types::InputNotifyPeer { peer: r.into() }.into(),
                    settings: tl::types::InputPeerNotifySettings {
                        show_previews: None,
                        silent: Some(silent),
                        mute_until: Some(mute_until),
                        // Sent every time: settings without it would drop the chat's sound.
                        sound: sound.map(super::Sound::to_raw),
                        stories_muted: None,
                        stories_hide_sender: None,
                        stories_sound: None,
                    }
                    .into(),
                };
                client.invoke(&req).await.map_err(|e| lf!("Не вдалося змінити сповіщення: {e}", "Could not change notifications: {e}"))?;
                // The server may round the time, so read back what it stored.
                let get = tl::functions::account::GetNotifySettings { peer: tl::types::InputNotifyPeer { peer: r.into() }.into() };
                let state = match client.invoke(&get).await {
                    Ok(raw) => self.notifs.lock().unwrap().resolve(peer, NotifyState::from_raw(&raw)),
                    Err(_) => NotifyState { mute_until, silent, inherit: false, sound },
                };
                out.send(Ev::Notify { peer, state });
            }
            Cmd::LeaveChat(peer) => {
                let r = self.peer_ref(peer)?;
                leave(&client, r).await?;
                out.send(Ev::ChatRemoved(peer));
            }
            Cmd::ClearHistory { peer, revoke } => {
                let r = self.peer_ref(peer)?;
                if peer.kind() == PeerKind::Channel {
                    let req = tl::functions::channels::DeleteHistory { for_everyone: false, channel: r.into(), max_id: 0 };
                    client.invoke(&req).await.map_err(|e| lf!("Історію не очищено: {e}", "History not cleared: {e}"))?;
                } else {
                    delete_history(&client, r, true, revoke).await?;
                }
                out.send(Ev::HistoryCleared(peer));
            }
            Cmd::DeleteChat { peer, revoke } => {
                let r = self.peer_ref(peer)?;
                // `revoke` in a group or channel: the owner deletes it for everyone (otherwise it would stay orphaned).
                match peer.kind() {
                    PeerKind::Channel if revoke => {
                        let req = tl::functions::channels::DeleteChannel { channel: r.into() };
                        client.invoke(&req).await.map_err(|e| lf!("Не вдалося видалити: {e}", "Could not delete: {e}"))?;
                    }
                    PeerKind::Chat if revoke => {
                        let req = tl::functions::messages::DeleteChat { chat_id: r.id.bare_id_unchecked() };
                        client.invoke(&req).await.map_err(|e| lf!("Не вдалося видалити: {e}", "Could not delete: {e}"))?;
                    }
                    PeerKind::Channel => leave(&client, r).await?,
                    PeerKind::Chat => {
                        // Leave first, then drop the dialog from the list.
                        leave(&client, r).await?;
                        delete_history(&client, r, false, false).await?;
                    }
                    PeerKind::User => delete_history(&client, r, false, revoke).await?,
                }
                out.send(Ev::ChatRemoved(peer));
            }
            _ => {}
        }
        Ok(())
    }
}

/// Leaving: `leaveChannel` for channels and supergroups, `deleteChatUser` for small groups.
async fn leave(client: &Client, r: PeerRef) -> Result<(), String> {
    let err = |e| lf!("Не вдалося вийти: {e}", "Could not leave: {e}");
    match r.id.kind() {
        PeerKind::Channel => client.invoke(&tl::functions::channels::LeaveChannel { channel: r.into() }).await.map(drop).map_err(err),
        PeerKind::Chat => {
            let req = tl::functions::messages::DeleteChatUser { revoke_history: false, chat_id: r.into(), user_id: tl::enums::InputUser::UserSelf };
            client.invoke(&req).await.map(drop).map_err(err)
        }
        PeerKind::User => Ok(()),
    }
}

/// `deleteHistory` works in chunks: repeat until the server reports nothing left.
async fn delete_history(client: &Client, r: PeerRef, just_clear: bool, revoke: bool) -> Result<(), String> {
    loop {
        let req = tl::functions::messages::DeleteHistory { just_clear, revoke, peer: r.into(), max_id: 0, min_date: None, max_date: None };
        let tl::enums::messages::AffectedHistory::History(res) =
            client.invoke(&req).await.map_err(|e| lf!("Історію не видалено: {e}", "History not deleted: {e}"))?;
        if res.offset <= 0 {
            return Ok(());
        }
    }
}

/// User profile or full group/channel info, and a user's personal channel.
/// The video of a profile photo, as a file to download.
struct AvatarVideo {
    photo: tl::types::Photo,
    kind: String,
}

impl Downloadable for AvatarVideo {
    fn to_raw_input_location(&self) -> Option<tl::enums::InputFileLocation> {
        let p = &self.photo;
        Some(tl::types::InputPhotoFileLocation { id: p.id, access_hash: p.access_hash, file_reference: p.file_reference.clone(), thumb_size: self.kind.clone() }.into())
    }

    fn dc_id(&self) -> Option<i32> {
        Some(self.photo.dc_id)
    }
}

/// The badge a bot gave and its words.
fn verification_of(v: &tl::enums::BotVerification) -> (i64, String) {
    let tl::enums::BotVerification::Verification(v) = v;
    let tl::enums::TextWithEntities::Entities(t) = &v.description;
    (v.icon, t.text.clone())
}

/// A profile photo that is a video: the main video size ("u"), or any.
fn avatar_video(photo: Option<&tl::enums::Photo>) -> Option<AvatarVideo> {
    let Some(tl::enums::Photo::Photo(p)) = photo else { return None };
    let sizes = p.video_sizes.as_ref()?;
    let kinds: Vec<&str> = sizes.iter().filter_map(|v| match v {
        tl::enums::VideoSize::Size(s) => Some(s.r#type.as_str()),
        _ => None,
    }).collect();
    let kind = kinds.iter().find(|k| **k == "u").or(kinds.first())?.to_string();
    Some(AvatarVideo { photo: p.clone(), kind })
}

/// Downloads a profile video into the media cache (once per photo).
async fn fetch_avatar_video(client: &Client, peer: PeerId, v: AvatarVideo) -> Result<PathBuf, String> {
    let dir = data_dir().join("media");
    let _ = tokio::fs::create_dir_all(&dir).await;
    let path = dir.join(format!("av{}_{}.mp4", peer.bot_api_dialog_id_unchecked(), v.photo.id));
    if tokio::fs::metadata(&path).await.is_err() {
        let part = path.with_extension("part");
        client.download_media(&v, &part).await.map_err(|e| e.to_string())?;
        tokio::fs::rename(&part, &path).await.map_err(|e| e.to_string())?;
    }
    Ok(path)
}

async fn details(client: &Client, r: PeerRef, loader: Option<&super::Loader>) -> Result<(ChatDetails, Option<Peer>, Option<AvatarVideo>), String> {
    let mut d = ChatDetails::default();
    let mut channel = None;
    let mut video = None;
    match r.id.kind() {
        PeerKind::User => {
            let tl::enums::users::UserFull::Full(f) = client.invoke(&tl::functions::users::GetFullUser { id: r.into() }).await.map_err(|e| e.to_string())?;
            let tl::enums::UserFull::Full(u) = f.full_user;
            d.business = super::business::info_of(client, loader, &u).await;
            d.about = u.about.unwrap_or_default();
            d.common = u.common_chats_count;
            d.blocked = u.blocked;
            d.birthday = u.birthday.as_ref().map(Birthday::from_raw);
            d.gifts = u.stargifts_count.unwrap_or(0);
            d.verification = u.bot_verification.as_ref().map(verification_of);
            d.referral = u.starref_program.as_ref().map(|tl::enums::StarRefProgram::Program(p)| (p.commission_permille, p.duration_months));
            d.notify = NotifyState::from_raw(&u.notify_settings);
            d.ttl = u.ttl_period.unwrap_or(0);
            video = avatar_video(u.profile_photo.as_ref());
            if let Some(id) = u.personal_channel_id {
                channel = f.chats.iter().find(|c| c.id() == id).cloned().map(|c| Peer::from_raw(client, c));
            }
            if let Some(tl::enums::User::User(x)) = f.users.into_iter().find(|x| x.id() == u.id) {
                d.cover = super::namecolor::cover_of(x.profile_color.as_ref());
                d.status_cover = x.emoji_status.as_ref().and_then(|s| super::namecolor::status_look(s).cover);
                d.usernames = other_usernames(x.username.as_deref(), x.usernames.as_deref());
                d.username = first_username(x.username, x.usernames);
                d.phone = x.phone.map(|p| format!("+{p}")).unwrap_or_default();
                d.can_ttl = !x.bot && !x.is_self;
            }
        }
        PeerKind::Chat => {
            let tl::enums::messages::ChatFull::Full(f) =
                client.invoke(&tl::functions::messages::GetFullChat { chat_id: r.into() }).await.map_err(|e| e.to_string())?;
            if let tl::enums::ChatFull::Full(c) = f.full_chat {
                video = avatar_video(c.chat_photo.as_ref());
                d.about = c.about;
                d.notify = NotifyState::from_raw(&c.notify_settings);
                d.invite = invite_link(c.exported_invite);
                d.ttl = c.ttl_period.unwrap_or(0);
                d.requests = c.requests_pending.unwrap_or(0);
                d.has_welcome_messages = c.has_welcome_messages;
                d.reactions = Some(ReactionMode::from_raw(c.available_reactions.as_ref()));
                if let tl::enums::ChatParticipants::Participants(p) = &c.participants {
                    d.members = Some(p.participants.len() as i32);
                    d.admins = Some(p.participants.iter().filter(|x| !matches!(x, tl::enums::ChatParticipant::Participant(_))).count() as i32);
                }
            }
            if let Some(tl::enums::Chat::Chat(c)) = f.chats.into_iter().find(|c| c.id() == r.id.bare_id_unchecked()) {
                d.creator = c.creator;
                d.admin = c.creator || matches!(&c.admin_rights, Some(tl::enums::ChatAdminRights::Rights(a)) if a.invite_users);
                d.can_edit = c.creator || matches!(&c.admin_rights, Some(tl::enums::ChatAdminRights::Rights(a)) if a.change_info);
                d.can_ttl = c.creator || matches!(&c.admin_rights, Some(tl::enums::ChatAdminRights::Rights(a)) if a.delete_messages);
                d.rights = Some(ChatRights::from_banned(c.default_banned_rights.as_ref()));
                d.my_rights = AdminRights::of_chat(c.creator, c.admin_rights.as_ref());
                d.tag_self = super::member_tags::may_tag_self(c.default_banned_rights.as_ref());
            }
            d.basic_group = true;
            if !d.can_edit {
                d.reactions = None;
            }
            d.can_view_members = true;
        }
        PeerKind::Channel => {
            let tl::enums::messages::ChatFull::Full(f) =
                client.invoke(&tl::functions::channels::GetFullChannel { channel: r.into() }).await.map_err(|e| e.to_string())?;
            let full = f.full_chat;
            if let tl::enums::ChatFull::ChannelFull(c) = &full {
                let c = c.clone();
                video = avatar_video(Some(&c.chat_photo));
                d.about = c.about;
                d.notify = NotifyState::from_raw(&c.notify_settings);
                d.invite = invite_link(c.exported_invite);
                d.members = c.participants_count;
                d.online = c.online_count;
                d.admins = c.admins_count;
                d.can_view_members = c.can_view_participants;
                d.slowmode = Some(c.slowmode_seconds.unwrap_or(0));
                d.ttl = c.ttl_period.unwrap_or(0);
                d.requests = c.requests_pending.unwrap_or(0);
                d.has_welcome_messages = c.has_welcome_messages;
                d.reactions = Some(ReactionMode::from_raw(c.available_reactions.as_ref()));
                // The server refuses to hide members of small groups (PARTICIPANTS_TOO_FEW).
                d.members_hidden = (c.participants_hidden || c.participants_count.unwrap_or(0) >= HIDDEN_MEMBERS_MIN).then_some(c.participants_hidden);
                d.antispam = Some(c.antispam);
                d.stats = c.can_view_stats.then_some(c.stats_dc);
                d.linked = c.linked_chat_id.and_then(|id| f.chats.iter().find(|x| x.id() == id)).and_then(|x| match x {
                    tl::enums::Chat::Channel(l) => Some((PeerId::channel_unchecked(l.id), l.title.clone())),
                    _ => None,
                });
            }
            if let Some(tl::enums::Chat::Channel(c)) = f.chats.iter().find(|c| c.id() == r.id.bare_id_unchecked()).cloned() {
                let mut restricted_sponsored = false;
                if let tl::enums::ChatFull::ChannelFull(full) = &full {
                    d.verification = full.bot_verification.as_ref().map(verification_of);
                    d.paid_price = super::paid::price_of(full, &c, &f.chats);
                    restricted_sponsored = full.restricted_sponsored;
                }
                d.cover = super::namecolor::cover_of(c.profile_color.as_ref());
                d.status_cover = c.emoji_status.as_ref().and_then(|s| super::namecolor::status_look(s).cover);
                d.creator = c.creator;
                d.admin = c.creator || matches!(&c.admin_rights, Some(tl::enums::ChatAdminRights::Rights(a)) if a.invite_users);
                d.username = first_username(c.username, c.usernames);
                d.admin_log = c.creator || c.admin_rights.is_some();
                d.my_rights = AdminRights::of_chat(c.creator, c.admin_rights.as_ref());
                d.tag_self = super::member_tags::may_tag_self(c.default_banned_rights.as_ref());
                d.can_edit = c.creator || matches!(&c.admin_rights, Some(tl::enums::ChatAdminRights::Rights(a)) if a.change_info);
                d.can_ttl = c.creator || matches!(&c.admin_rights, Some(tl::enums::ChatAdminRights::Rights(a)) if a.delete_messages);
                if c.megagroup {
                    d.rights = Some(ChatRights::from_banned(c.default_banned_rights.as_ref()));
                } else {
                    d.slowmode = None;
                    d.members_hidden = None;
                    d.antispam = None;
                    d.signatures = Some(c.signatures);
                    d.autotranslation = Some(c.autotranslation);
                    d.restricted_sponsored = Some(restricted_sponsored);
                    d.can_link = d.can_edit;
                }
            }
            if !d.can_edit {
                (d.reactions, d.members_hidden, d.antispam, d.signatures, d.autotranslation, d.restricted_sponsored) = (None, None, None, None, None, None);
            }
        }
    }
    let filters = SharedKind::ALL.map(SharedKind::filter).to_vec();
    let req = tl::functions::messages::GetSearchCounters { peer: r.into(), saved_peer_id: None, top_msg_id: None, filters };
    if let Ok(counters) = client.invoke(&req).await {
        d.counts = SharedKind::ALL.into_iter().zip(counters).map(|(k, tl::enums::messages::SearchCounter::Counter(c))| (k, c.count)).collect();
    }
    Ok((d, channel, video))
}

/// Main username, or else the first active collectible one.
/// Active usernames besides the main one (collectible and extra ones), as listed in the profile.
fn other_usernames(main: Option<&str>, all: Option<&[tl::enums::Username]>) -> Vec<String> {
    let mut list: Vec<String> = all.unwrap_or_default().iter().filter_map(|tl::enums::Username::Username(u)| u.active.then(|| u.username.clone())).collect();
    // Without a main username the first active one takes its place.
    let first = main.map(str::to_owned).or_else(|| list.first().cloned());
    list.retain(|u| Some(u) != first.as_ref());
    list
}

fn first_username(main: Option<String>, all: Option<Vec<tl::enums::Username>>) -> String {
    main.or_else(|| {
        all?.into_iter().find_map(|tl::enums::Username::Username(u)| u.active.then_some(u.username))
    })
    .unwrap_or_default()
}

fn invite_link(raw: Option<tl::enums::ExportedChatInvite>) -> String {
    match raw {
        Some(tl::enums::ExportedChatInvite::ChatInviteExported(x)) if !x.revoked => x.link,
        _ => String::new(),
    }
}
