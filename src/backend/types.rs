//! Data the backend hands to the UI: chats, messages, media, folders, privacy, presence.

use super::*;

/// Own profile (the "My account" section).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Profile {
    /// For the avatar (`ImgKey::Avatar`); `None` — not loaded yet.
    pub id: Option<PeerId>,
    pub first: String,
    pub last: String,
    pub bio: String,
    pub username: String,
    pub phone: String,
    pub birthday: Option<Birthday>,
    /// Usernames besides the editable one (collectible ones from Fragment), in profile order,
    /// and whether each is shown in the profile.
    pub usernames: Vec<(String, bool)>,
    pub premium: bool,
    /// Premium turned ads off (`sponsored_enabled` unset).
    pub ads_off: bool,
    /// (colour index, background emoji) of the name; no index: the default one.
    pub color: (Option<i32>, Option<i64>),
    /// The same for the profile cover.
    pub profile_color: (Option<i32>, Option<i64>),
    /// Custom emoji after the name.
    pub emoji_status: Option<i64>,
    /// When that status runs out.
    pub emoji_until: Option<i32>,
    /// It's a collectible: only the server's own id can set it again, so its term stays.
    pub status_gift: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsernameState {
    Free,
    Taken,
    Invalid,
}

/// The part of a message a reply quotes: plain text and where it starts in the message (UTF-16 units).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Quote {
    pub text: String,
    pub offset: i32,
    /// Formatting of `text`, cut out of the message's own.
    #[serde(default)]
    pub spans: Vec<format::Span>,
    /// Quotes a rich message: sent as `quote_rich`.
    #[serde(default)]
    pub rich: bool,
}

/// What a new message replies to: a message in this chat or in another one, maybe quoting a part of it.
#[derive(Debug, Clone, PartialEq)]
pub struct ReplyTo {
    pub id: i32,
    /// The chat of the replied message when it is not the chat we send to.
    pub peer: Option<PeerId>,
    pub quote: Option<Quote>,
    /// Replies to an ephemeral message (`inputReplyToEphemeralMessage`).
    pub ephemeral: bool,
}

impl ReplyTo {
    pub fn to(id: i32) -> Self {
        Self { id, peer: None, quote: None, ephemeral: false }
    }

    pub fn ephemeral(id: i32) -> Self {
        Self { id, peer: None, quote: None, ephemeral: true }
    }

    /// grammers can only reply to a message id in the same chat; the rest needs our own request.
    pub fn extended(&self) -> bool {
        self.peer.is_some() || self.quote.is_some() || self.ephemeral
    }

    /// The replied message id when it is in the same chat (bubbles look it up there).
    pub fn local(reply: &Option<ReplyTo>) -> Option<i32> {
        reply.as_ref().filter(|r| r.peer.is_none()).map(|r| r.id)
    }
}

/// Files of a queued message, copied into the outbox folder (`outbox_dir`) until they are sent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum QueuedMedia {
    /// Photos (compressed, in albums of up to 10) and documents; `as_file` sends photos as files too.
    /// `spoiler` hides photos and videos under a spoiler; `above` puts the caption above them.
    Files {
        paths: Vec<PathBuf>,
        as_file: bool,
        #[serde(default)]
        spoiler: bool,
        #[serde(default)]
        above: bool,
        /// A single photo or video goes "view once" (`ttl_seconds` = `VIEW_ONCE`).
        #[serde(default)]
        once: bool,
    },
    Voice { path: PathBuf, duration: f64, waveform: Vec<u8> },
    Round { path: PathBuf, duration: f64 },
}

impl QueuedMedia {
    pub fn paths(&self) -> Vec<&std::path::Path> {
        match self {
            QueuedMedia::Files { paths, .. } => paths.iter().map(|p| p.as_path()).collect(),
            QueuedMedia::Voice { path, .. } | QueuedMedia::Round { path, .. } => vec![path.as_path()],
        }
    }
}

/// Where a queued message keeps its files: one folder per queue key next to the account's
/// session (and its queue in `chats.sqlite`), removed once sent.
pub fn outbox_dir(session: &std::path::Path, key: i64) -> PathBuf {
    session.with_file_name("outbox").join(key.to_string())
}

/// A message in the send queue. `key` is the queue's own key: there is no server id yet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Queued {
    pub key: i64,
    #[serde(with = "crate::cache::peer_id")]
    pub peer: PeerId,
    /// Text with markup, as typed in the composer.
    pub text: String,
    pub reply_to: Option<i32>,
    pub silent: bool,
    /// When it was queued (Unix time) — for the bubble timestamp.
    pub ts: i64,
    /// Final failure: after a restart we don't retry on our own, we wait for "Retry".
    pub failed: bool,
    /// Link preview turned off with ✕ in the composer.
    #[serde(default)]
    pub no_webpage: bool,
    /// The quoted part of the message replied to.
    #[serde(default)]
    pub quote: Option<Quote>,
    /// The chat of the replied message, when it is another one.
    #[serde(default, with = "crate::cache::peer_id_opt")]
    pub reply_peer: Option<PeerId>,
    /// Files, a voice or a round video message; `text` is then the caption.
    #[serde(default)]
    pub media: Option<QueuedMedia>,
    /// The message effect chosen in the send menu (`availableEffect.id`).
    #[serde(default)]
    pub effect: Option<i64>,
    /// Posted as this channel or account (`send_as`), as chosen when it was queued.
    #[serde(default, with = "crate::cache::peer_id_opt")]
    pub send_as: Option<PeerId>,
    /// Replies to an ephemeral message (`inputReplyToEphemeralMessage`).
    #[serde(default)]
    pub reply_ephemeral: bool,
}

impl Queued {
    pub fn reply(&self) -> Option<ReplyTo> {
        self.reply_to.map(|id| ReplyTo { id, peer: self.reply_peer, quote: self.quote.clone(), ephemeral: self.reply_ephemeral })
    }

    /// Bubble for a message the server doesn't have yet (`id` is local and negative).
    pub fn to_msg(&self, id: i32) -> Msg {
        let (text, ents) = format::parse(&self.text);
        let at = jiff::Timestamp::from_second(self.ts).unwrap_or_else(|_| jiff::Timestamp::now());
        Msg {
            id,
            out: true,
            spans: format::from_entities(&text, &ents, 0),
            text,
            time: clock(at),
            ts: self.ts,
            day: day(at),
            reply_to: self.reply_to,
            reply_quote: self.quote.as_ref().map(|q| q.text.clone()),
            reply_quote_spans: self.quote.as_ref().map(|q| q.spans.clone()).unwrap_or_default(),
            reply_elsewhere: self.reply_peer.map(|_| String::new()),
            reply_ephemeral: self.reply_ephemeral,
            effect: self.effect,
            // Until it is sent the bubble names what is on its way.
            file: self.media.as_ref().map(|m| {
                let names: Vec<String> = m.paths().iter().filter_map(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).collect();
                let label = match m {
                    QueuedMedia::Voice { .. } => l!("🎤 Голосове повідомлення", "🎤 Voice message").to_owned(),
                    QueuedMedia::Round { .. } => l!("📹 Відеоповідомлення", "📹 Video message").to_owned(),
                    QueuedMedia::Files { .. } if names.len() == 1 => names[0].clone(),
                    QueuedMedia::Files { .. } => lf!("Файлів: {}", "Files: {}", names.len()),
                };
                let size: u64 = m.paths().iter().filter_map(|p| std::fs::metadata(p).ok()).map(|x| x.len()).sum();
                (label, human_size(size as usize))
            }),
            ..Msg::placeholder(self.peer)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChatKind {
    User,
    Bot,
    Group,
    Channel,
    Saved,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatInfo {
    #[serde(with = "crate::cache::peer_id")]
    pub id: PeerId,
    pub title: String,
    pub kind: ChatKind,
    pub last_text: String,
    /// Custom emoji in `last_text`; older caches have none.
    #[serde(default)]
    pub last_spans: Vec<crate::format::Span>,
    pub last_time: String,
    pub last_ts: i64,
    pub unread: i32,
    pub pinned: bool,
    pub contact: bool,
    pub muted: bool,
    pub archived: bool,
    /// Manually marked as unread.
    pub unread_mark: bool,
    /// Draft in the input field markup.
    pub draft: String,
    pub presence: Presence,
    /// Forum group: messages are split into topics.
    pub forum: bool,
    /// We are a member (not for found public chats until we join).
    pub joined: bool,
    /// Can write: in a channel, only the owner or an admin allowed to post.
    pub can_post: bool,
    /// The peer has read our messages up to this id (✓✓).
    #[serde(default)]
    pub read_out: i32,
    /// We have read incoming messages up to this id: a chat with unread ones opens after it.
    #[serde(default)]
    pub read_in: i32,
    /// Unread mentions and reactions to our messages — the "@" and "❤" buttons above the composer.
    #[serde(default)]
    pub unread_mentions: i32,
    #[serde(default)]
    pub unread_reactions: i32,
    /// Protected content: no forwarding, copying or saving.
    #[serde(default)]
    pub noforwards: bool,
    /// We may pin messages here.
    #[serde(default)]
    pub can_pin: bool,
    /// Telegram hides the whole chat here (copyright, local law…): why, instead of its messages.
    #[serde(default)]
    pub restricted: Option<String>,
    /// Custom emoji after the name (document id).
    #[serde(default)]
    pub emoji_status: Option<i64>,
    /// When that status runs out (unix time).
    #[serde(default)]
    pub emoji_until: Option<i32>,
    /// Each message here costs this many Stars (`send_paid_messages_stars`).
    #[serde(default)]
    pub paid_stars: Option<i64>,
    /// Custom emoji id of a bot verification badge (`bot_verification_icon`) in chat list & header.
    #[serde(default)]
    pub bot_verification_icon: Option<i64>,
}

/// Forum topic. The General topic has id 1.
#[derive(Debug, Clone)]
pub struct Topic {
    pub id: i32,
    pub title: String,
    /// Icon color (RGB from Telegram).
    pub color: u32,
    pub unread: i32,
    pub pinned: bool,
    pub closed: bool,
    pub last_text: String,
    pub last_time: String,
    pub last_ts: i64,
}

/// An active account session (a device that is logged in).
#[derive(Debug, Clone)]
pub struct Session {
    pub hash: i64,
    /// «Glassgram 0.1 · Linux», «Telegram Android 11.2 · Pixel 7».
    pub app: String,
    pub device: String,
    /// Country and IP.
    pub place: String,
    pub active: String,
    pub current: bool,
}

/// Privacy settings we show (as in the Privacy section of Telegram Desktop).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PrivacyKey {
    LastSeen,
    Phone,
    Photo,
    Forwards,
    Calls,
    Invites,
    Voice,
    Birthday,
    /// Who sees the music in our profile.
    SavedMusic,
}

impl PrivacyKey {
    pub const ALL: [PrivacyKey; 9] = [Self::Phone, Self::LastSeen, Self::Photo, Self::Birthday, Self::SavedMusic, Self::Forwards, Self::Calls, Self::Voice, Self::Invites];

    pub fn title(self) -> &'static str {
        match self {
            Self::Phone => l!("Номер телефону", "Phone number"),
            Self::LastSeen => l!("Час останнього входу", "Last seen"),
            Self::Photo => l!("Фото профілю", "Profile photo"),
            Self::Forwards => l!("Посилання на акаунт у пересланих", "Account link in forwarded messages"),
            Self::Calls => l!("Дзвінки", "Calls"),
            Self::Voice => l!("Голосові повідомлення", "Voice messages"),
            Self::Invites => l!("Запрошення в групи", "Group invites"),
            Self::Birthday => l!("День народження", "Date of birth"),
            Self::SavedMusic => l!("Музика в профілі", "Music in profile"),
        }
    }

    pub(super) fn input(self) -> tl::enums::InputPrivacyKey {
        use tl::enums::InputPrivacyKey as K;
        match self {
            Self::LastSeen => K::StatusTimestamp,
            Self::Phone => K::PhoneNumber,
            Self::Photo => K::ProfilePhoto,
            Self::Forwards => K::Forwards,
            Self::Calls => K::PhoneCall,
            Self::Invites => K::ChatInvite,
            Self::Voice => K::VoiceMessages,
            Self::Birthday => K::Birthday,
            Self::SavedMusic => K::SavedMusic,
        }
    }
}

/// Who can see: the base rule without exceptions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Audience {
    Everybody,
    Contacts,
    Nobody,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrivacyState {
    pub audience: Audience,
    /// There are exceptions for specific people or groups (changing the preset drops them).
    pub exceptions: bool,
}

impl PrivacyState {
    pub(super) fn from_rules(rules: &[tl::enums::PrivacyRule]) -> Self {
        use tl::enums::PrivacyRule as R;
        let has = |f: fn(&R) -> bool| rules.iter().any(f);
        let audience = if has(|r| matches!(r, R::PrivacyValueAllowAll)) {
            Audience::Everybody
        } else if has(|r| matches!(r, R::PrivacyValueAllowContacts)) {
            Audience::Contacts
        } else {
            Audience::Nobody
        };
        let exceptions = has(|r| {
            matches!(
                r,
                R::PrivacyValueAllowUsers(_) | R::PrivacyValueDisallowUsers(_) | R::PrivacyValueAllowChatParticipants(_) | R::PrivacyValueDisallowChatParticipants(_)
            )
        });
        Self { audience, exceptions }
    }
}

/// The schedule date Telegram reads as "send when the user comes online".
pub const WHEN_ONLINE: i64 = 0x7FFF_FFFE;

/// Send options: silent and/or scheduled (Unix time, or `WHEN_ONLINE`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SendOpts {
    pub silent: bool,
    pub schedule: Option<i64>,
    /// No link preview (turned off with ✕ above the composer).
    pub no_webpage: bool,
    /// The caption goes above the media (`invert_media`).
    pub invert: bool,
    /// A message effect (`availableEffect.id`); only our own requests carry it.
    pub effect: Option<i64>,
}

impl SendOpts {
    pub(super) fn apply(self, m: InputMessage) -> InputMessage {
        let at = self.schedule.map(|ts| std::time::UNIX_EPOCH + Duration::from_secs(ts.max(0) as u64));
        m.silent(self.silent).schedule_date(at).link_preview(!self.no_webpage)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MediaKind {
    /// Silent animation (a GIF in Telegram is an MP4).
    Gif,
    Video,
    /// Round video message.
    Round,
    Audio,
    Voice,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MediaInfo {
    pub kind: MediaKind,
    /// Duration in seconds.
    pub duration: f64,
    pub size: (i32, i32),
    /// Track title or file name.
    pub title: String,
    pub performer: String,
    /// Voice message waveform (values 0..31).
    pub waveform: Vec<u8>,
    /// File size; 0 when unknown (older cache).
    #[serde(default)]
    pub bytes: u64,
    /// The document's id, to tell which tracks are in our profile music; 0 when unknown.
    #[serde(default)]
    pub doc: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reaction {
    /// The emoji itself, or `custom:<document id>` for a custom emoji (see `custom_key`).
    pub emoji: String,
    pub count: i32,
    pub mine: bool,
}

impl Reaction {
    /// One string for both kinds, so toggling, tags and filters don't need to tell them apart.
    pub fn custom_key(id: i64) -> String {
        format!("custom:{id}")
    }

    /// The document id when `key` names a custom emoji.
    pub fn custom_id(key: &str) -> Option<i64> {
        key.strip_prefix("custom:")?.parse().ok()
    }
}

/// A picture or location on a poll or on one of its answers; `id` is the key of `ImgKey::Page` when `geo` is `None`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PollPic {
    pub id: i64,
    /// A clip's cover: drawn with a play mark.
    pub video: bool,
    /// Coordinates when the attachment is a location instead of a picture.
    #[serde(default)]
    pub geo: Option<(f64, f64)>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PollOption {
    pub text: String,
    /// The picture of the answer.
    #[serde(default)]
    pub media: Option<PollPic>,
    pub option: Vec<u8>,
    pub voters: i32,
    pub chosen: bool,
    pub correct: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PollInfo {
    pub question: String,
    pub answers: Vec<PollOption>,
    pub total: i32,
    pub closed: bool,
    pub quiz: bool,
    pub multiple: bool,
    /// Voters are visible: "View results" lists them.
    #[serde(default)]
    pub public: bool,
    /// Voters may add their own answers.
    #[serde(default)]
    pub open_answers: bool,
    /// A vote can't be taken back.
    #[serde(default)]
    pub final_vote: bool,
    /// Results stay hidden until the poll closes.
    #[serde(default)]
    pub hide_results: bool,
    /// When it closes by itself (unix time).
    #[serde(default)]
    pub close_date: Option<i64>,
    /// Quiz explanation, shown once answered.
    #[serde(default)]
    pub solution: Option<String>,
    /// The picture above the question.
    #[serde(default)]
    pub media: Option<PollPic>,
    /// Only users from these countries (ISO 3166-1 alpha-2) may vote.
    #[serde(default)]
    pub countries: Vec<String>,
}

/// A finished transcription as the cache keeps it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedTranscript {
    pub text: String,
    /// The server's id of the transcription, for rating it.
    pub id: i64,
    /// Our thumb: `Some(true)` up, `Some(false)` down.
    pub rated: Option<bool>,
}

/// A checklist (`messageMediaToDo`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TodoInfo {
    pub title: String,
    pub items: Vec<TodoTask>,
    pub others_can_append: bool,
    pub others_can_complete: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TodoTask {
    pub id: i32,
    pub title: String,
    /// Who ticked it and when (unix time); `None` while open.
    pub done: Option<(String, i64)>,
}

impl PollInfo {
    pub fn voted(&self) -> bool {
        self.answers.iter().any(|a| a.chosen)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeoInfo {
    pub lat: f64,
    pub lon: f64,
    /// Place name and address (for a venue) or empty.
    pub title: String,
    pub address: String,
    pub live: bool,
}

/// Result of an inline query to a bot.
#[derive(Debug, Clone)]
pub struct InlineResult {
    pub id: String,
    pub title: String,
    pub description: String,
    pub kind: String,
}

/// A button under a bot message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ButtonAction {
    Callback(Vec<u8>),
    Url(String),
    /// A regular keyboard button: sends its own text.
    Text,
    Copy(String),
    /// Mini app button: inline (`simple: false`) or on the reply keyboard;
    /// `bot` is the bare id of the bot that owns it (sender or "via" bot).
    WebApp { url: String, simple: bool, bot: i64 },
    /// "Log in" button (`keyboardButtonUrlAuth`): asks the server before opening `url`.
    UrlAuth { url: String, button_id: i32 },
    /// "Play" on a game message: the bot gives the game's address.
    Game,
    /// A type that is not supported yet (payment…).
    Other,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Button {
    pub text: String,
    pub action: ButtonAction,
    /// The colour the bot gave it (`keyboardButtonStyle`).
    #[serde(default)]
    pub style: ButtonStyle,
    /// Optional custom emoji icon from `keyboardButtonStyle.icon`.
    #[serde(default)]
    pub icon: Option<i64>,
}

/// A bot button's colour: the bot marks the main, the dangerous or the confirming choice.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ButtonStyle {
    #[default]
    Plain,
    Primary,
    Danger,
    Success,
}

/// A user's online status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Presence {
    /// Not a user, or the status is hidden.
    #[default]
    None,
    /// Online until this timestamp.
    Online(i64),
    Offline(i64),
    Recently,
    LastWeek,
    LastMonth,
}

impl Presence {
    pub(super) fn from_status(s: &tl::enums::UserStatus) -> Self {
        use tl::enums::UserStatus as S;
        match s {
            S::Online(o) => Self::Online(o.expires as i64),
            S::Offline(o) => Self::Offline(o.was_online as i64),
            S::Recently(_) => Self::Recently,
            S::LastWeek(_) => Self::LastWeek,
            S::LastMonth(_) => Self::LastMonth,
            S::Empty => Self::None,
        }
    }

    pub fn online(&self) -> bool {
        matches!(self, Self::Online(t) if *t > jiff::Timestamp::now().as_second())
    }

    /// Subtitle in the chat header, as in Telegram Desktop.
    pub fn text(&self) -> Option<String> {
        Some(match *self {
            Self::None => return None,
            _ if self.online() => l!("в мережі", "online").to_owned(),
            Self::Online(ts) | Self::Offline(ts) => {
                let Ok(t) = jiff::Timestamp::from_second(ts) else { return None };
                let (z, now) = (local(t), jiff::Zoned::now());
                if z.date() == now.date() {
                    lf!("був(ла) о {}", "last seen at {}", clock(t))
                } else if now.date().yesterday().is_ok_and(|y| y == z.date()) {
                    lf!("був(ла) вчора о {}", "last seen yesterday at {}", clock(t))
                } else {
                    lf!("був(ла) {}", "last seen {}", z.strftime("%d.%m.%y"))
                }
            }
            Self::Recently => l!("був(ла) нещодавно", "last seen recently").to_owned(),
            Self::LastWeek => l!("був(ла) цього тижня", "last seen this week").to_owned(),
            Self::LastMonth => l!("був(ла) цього місяця", "last seen this month").to_owned(),
        })
    }
}

/// Search result: a message together with the name of the chat it was found in.
#[derive(Debug, Clone)]
pub struct SearchHit {
    pub chat: String,
    pub kind: ChatKind,
    pub msg: Msg,
}

impl ChatInfo {
    pub fn is_unread(&self) -> bool {
        self.unread > 0 || self.unread_mark
    }
}

/// A folder (dialog filter) from Telegram.
#[derive(Debug, Clone, Default)]
pub struct Folder {
    pub id: i32,
    pub title: String,
    pub emoticon: String,
    pub include: Vec<PeerId>,
    pub exclude: Vec<PeerId>,
    pub contacts: bool,
    pub non_contacts: bool,
    pub groups: bool,
    pub broadcasts: bool,
    pub bots: bool,
    pub exclude_muted: bool,
    pub exclude_read: bool,
    pub exclude_archived: bool,
    /// Pinned in the folder (a subset of `include`).
    pub pinned: Vec<PeerId>,
    /// Shared folder (chatlist): its rules are not edited here.
    pub shared: bool,
    /// Tag colour in the chat list (0–6: red, orange, violet, green, cyan, blue, pink); `None` — no tag.
    pub color: Option<i32>,
}

impl Folder {
    /// The same rules as in Telegram Desktop (Data::ChatFilter::contains).
    pub fn contains(&self, c: &ChatInfo) -> bool {
        if self.exclude.contains(&c.id) {
            return false;
        }
        if self.include.contains(&c.id) {
            return true;
        }
        if (self.exclude_muted && c.muted) || (self.exclude_read && !c.is_unread()) || (self.exclude_archived && c.archived) {
            return false;
        }
        match c.kind {
            ChatKind::User | ChatKind::Saved => if c.contact { self.contacts } else { self.non_contacts },
            ChatKind::Bot => self.bots,
            ChatKind::Group => self.groups,
            ChatKind::Channel => self.broadcasts,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Msg {
    pub id: i32,
    #[serde(with = "crate::cache::peer_id")]
    pub peer: PeerId,
    pub out: bool,
    pub sender: String,
    /// The sender's name colour index (`None`: unknown, e.g. cached before it was kept).
    #[serde(default)]
    pub sender_color: Option<i32>,
    /// The emoji repeated in quotes of this sender.
    #[serde(default)]
    pub sender_pattern: Option<i64>,
    pub text: String,
    pub time: String,
    pub ts: i64,
    pub day: String,
    pub edited: bool,
    pub reply_to: Option<i32>,
    /// The part of the replied message this reply quotes.
    #[serde(default)]
    pub reply_quote: Option<String>,
    /// Formatting spans of `reply_quote` (from `quote_rich` or `quote_entities`).
    #[serde(default)]
    pub reply_quote_spans: Vec<Span>,
    /// The replied message is in another chat (its title): `reply_to` is an id there.
    #[serde(default)]
    pub reply_elsewhere: Option<String>,
    /// The replied message is an ephemeral message (`messageReplyHeader.reply_to_ephemeral`).
    #[serde(default)]
    pub reply_ephemeral: bool,
    /// Guest AI bot that generated this message (`message.guestchat_via_from`), empty if unknown.
    #[serde(default)]
    pub guest_via: Option<String>,
    pub photo: bool,
    /// The photo or video is hidden under a spoiler until clicked.
    #[serde(default)]
    pub spoiler: bool,
    /// The caption is shown above the media.
    #[serde(default)]
    pub invert_media: bool,
    /// (file name, size)
    pub file: Option<(String, String)>,
    /// (document id, emoji)
    pub sticker: Option<(i64, String)>,
    /// An emoji game: (emoji, value; 0 until rolled).
    #[serde(default)]
    pub dice: Option<(String, i32)>,
    /// Formatting of `text`.
    pub spans: Vec<Span>,
    /// Who it was forwarded from.
    pub forwarded: Option<String>,
    /// Rows of buttons under the message.
    pub buttons: Vec<Vec<Button>>,
    /// The album this message belongs to.
    pub group: Option<i64>,
    pub reactions: Vec<Reaction>,
    pub poll: Option<PollInfo>,
    #[serde(default)]
    pub todo: Option<TodoInfo>,
    pub geo: Option<GeoInfo>,
    /// (name, phone)
    pub contact: Option<(String, String)>,
    pub media: Option<MediaInfo>,
    /// Video sticker (webm) that can be animated.
    pub video_sticker: bool,
    /// Animated sticker (`.tgs`, Lottie) that can be animated.
    #[serde(default)]
    pub lottie: bool,
    /// Voice or round video message not listened to yet.
    pub media_unread: bool,
    /// Mentions us and is not read yet: counts for the "@" button.
    #[serde(default)]
    pub mentioned: bool,
    /// Someone reacted to it and we haven't seen that yet: counts for the "❤" button.
    #[serde(default)]
    pub reaction_unread: bool,
    /// Forum topic (`None`: not a forum, or the General topic).
    pub topic: Option<i32>,
    /// Number of comments on a channel post (`None`: comments are disabled).
    pub comments: Option<i32>,
    #[serde(default)]
    pub pinned: bool,
    /// Views of a channel post.
    #[serde(default)]
    pub views: Option<i32>,
    /// Protected message: no forwarding, copying or saving.
    #[serde(default)]
    pub noforwards: bool,
    /// Link preview under the text.
    #[serde(default)]
    pub webpage: Option<WebPageInfo>,
    /// In Saved Messages: the chat it was saved from. Not cached: source tabs load their own pages.
    #[serde(skip)]
    pub saved_from: Option<PeerId>,
    /// Content we can't draw yet (games, invoices, giveaways…): the bubble offers an update.
    #[serde(default)]
    pub unsupported: bool,
    /// The message effect it was sent with (`availableEffect.id`).
    #[serde(default)]
    pub effect: Option<i64>,
    /// Self-destructing photo or video: seconds, or `VIEW_ONCE`.
    #[serde(default)]
    pub ttl: Option<i32>,
    /// Our own message posted as a channel (`send_as`): the bubble names it like someone else's.
    #[serde(default)]
    pub as_channel: bool,
    /// A long post the server can summarize: the language it is written in.
    #[serde(default)]
    pub summary_lang: Option<String>,
    /// A finished transcription of a voice or round video message, kept across restarts.
    #[serde(default)]
    pub transcript: Option<SavedTranscript>,
    /// A call's service message: drawn as a call card.
    #[serde(default)]
    pub call: Option<CallInfo>,
    /// A clarification by fact checkers, shown under the text.
    #[serde(default)]
    pub factcheck: Option<FactCheck>,
    /// The author's member tag in this group, shown by the name.
    #[serde(default)]
    pub rank: Option<String>,
    /// A 2026 rich message: its full layout opens in the reader (`messages.getRichMessage`).
    #[serde(default)]
    pub rich: bool,
    /// An HTML widget from a bot: a card that opens it in its own window.
    #[serde(default)]
    pub widget: Option<super::WidgetInfo>,
    /// The rich message's layout as it came with the message, drawn in the bubble.
    #[serde(default)]
    pub rich_page: Option<Box<IvPage>>,
}

impl Msg {
    /// Empty message, for list rows that only need the chat.
    pub fn placeholder(peer: PeerId) -> Self {
        Self {
            id: 0,
            peer,
            out: false,
            sender: String::new(),
            sender_color: None,
            sender_pattern: None,
            text: String::new(),
            time: String::new(),
            ts: 0,
            day: String::new(),
            edited: false,
            reply_to: None,
            reply_quote: None,
            reply_quote_spans: Vec::new(),
            reply_elsewhere: None,
            reply_ephemeral: false,
            guest_via: None,
            mentioned: false,
            reaction_unread: false,
            photo: false,
            spoiler: false,
            invert_media: false,
            file: None,
            sticker: None,
            dice: None,
            spans: Vec::new(),
            forwarded: None,
            buttons: Vec::new(),
            group: None,
            reactions: Vec::new(),
            poll: None,
            todo: None,
            geo: None,
            contact: None,
            media: None,
            video_sticker: false,
            lottie: false,
            media_unread: false,
            topic: None,
            comments: None,
            pinned: false,
            views: None,
            noforwards: false,
            webpage: None,
            saved_from: None,
            unsupported: false,
            effect: None,
            ttl: None,
            as_channel: false,
            summary_lang: None,
            transcript: None,
            call: None,
            factcheck: None,
            rank: None,
            rich: false,
            widget: None,
            rich_page: None,
        }
    }

    /// The topic the message belongs to: no topic header means General.
    pub fn topic_id(&self) -> i32 {
        self.topic.unwrap_or(GENERAL_TOPIC)
    }
}
