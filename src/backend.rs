//! Telegram backend: a separate thread with a tokio runtime, talks to the UI through channels.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use base64::Engine as _;
use eframe::egui::ColorImage;
use grammers_client::client::PasswordToken;
use grammers_client::media::{Downloadable, Media, Photo, Uploaded};
use grammers_client::message::InputReactions;
use grammers_client::message::{InputMessage, Message};
use grammers_client::peer::{Peer, User};
use grammers_client::sender::UpdatesConfiguration;
use grammers_client::session::Session as _;
use grammers_client::session::storages::SqliteSession;
use grammers_client::session::types::{PeerId, PeerInfo, PeerRef, UpdateState, UpdatesState};
use grammers_client::session::updates::UpdatesLike;
use grammers_client::update::Update;
use grammers_client::{Client, SenderPool, SignInError, tl};
use tokio::sync::{Notify, Semaphore, mpsc as tmpsc};
use serde::{Deserialize, Serialize};
use tokio::task::JoinHandle;

use crate::cache::{self, Cache};

mod types;
pub use types::*;
mod loader;
use loader::*;
mod convert;
use convert::*;
mod updates;
use updates::*;
mod upload;
use upload::*;
pub use upload::is_image;
mod account;
mod topics;
mod comments;
mod inline;
mod folders;
mod sessions;
mod login;
pub use login::CodeVia;
mod sending;
mod scheduled;
mod dialogs;
mod history;
mod media;
mod search;
mod outbox;
mod reply;
mod editmedia;
mod newchat;
use crate::format::{self, Span};
use crate::i18n::{l, lf};

mod chatview;
mod suggest;
mod instant_view;
pub use instant_view::{IvAlign, IvArticle, IvBlock, IvButton, IvPage, IvTableCell, IvText};
mod rich_message;
pub use rich_message::plain_text as rich_plain_text;
pub use suggest::{BotCmd, CardKind, Mentionable, WebPageInfo};
mod giveaways;
mod giftcodes;
pub use giftcodes::{premium_for, GiftCodeInfo};
mod games;
pub use games::GameScore;
mod invoices;
mod ephemeral;
mod communities;
pub use communities::{Community, CommunityDialog, CommunityDialogs, CommunityLinkRequest, CommunityLinkedChat, PinnedSlot};
pub use ephemeral::{EphemeralMsg, photo_key as ephemeral_photo_key};
mod info;
mod member_tags;
pub use member_tags::TAG_MAX;
pub use info::{ChatDetails, MUTE_FOREVER, Member, MemberRole, NotifyState, SHARED_PAGE, SharedKind};
mod sponsored;
pub use sponsored::{Sponsored, SponsoredReport};
mod notify;
mod sounds;
mod stream;
pub mod proxy;
pub use proxy::PromoChat;
pub use sounds::{RINGTONE_EXTS, ReactFrom, ReactionNotify, Ringtone, Sound};
mod translate;
pub use translate::{TRANSLATE_BATCH, TRANSLATE_CHARS};
mod contacts;
mod webapp;
mod polls;
mod todo;
mod privacy;
mod websites;
mod calls;
pub use calls::{CallDir, CallEnd, CallInfo};
pub mod langpack;
pub use langpack::{LangInfo, LangPack};
mod adminlog;
mod stats;
pub use stats::{ChannelStats, Chart, ChartKind, GraphState, MessageStats, PostStat, PublicForward, StatTile, StatsGraph, TopMember, parse_chart};
mod chatlists;
mod storage;
mod dice;
mod share;
mod selfdestruct;
mod account_actions;
pub use account_actions::{CountryCode, country_of, phone_digits};
pub use storage::CacheKind;
mod autodelete;
mod wallpapers;
pub use wallpapers::{ChatTheme, ThemeKey, WallPaper, white_mask};
pub use websites::WebSession;
pub use adminlog::AdminLogEntry;
pub use chatlists::{Chatlist, ChatlistAction};
mod password;
mod login_security;
pub use login_security::Passkey;
pub use password::{PasswordChange, PasswordState};
mod boosts;
pub use boosts::{BoostSlot, BoostStatus, Booster};
mod transfer;
pub use transfer::TransferStep;
mod chatedit;
mod birthdays;
mod takeout;
pub use takeout::{TakeoutEv, TakeoutOptions, TakeoutProgress, TakeoutState, load_state as load_takeout_state, remove_state as remove_takeout_state, save_state as save_takeout_state, scan_unfinished as scan_unfinished_takeout};
pub mod history_import;
pub use history_import::ImportParsed;
mod botstart;
mod similar;
mod bot_previews;
pub use bot_previews::BotPreview;
mod sendas;
pub use sendas::SendAsPeer;
mod searchtabs;
pub use searchtabs::PostsFlood;
mod saved;
pub use saved::SavedTag;
mod stories;
mod gifts;
mod stars;
pub use stars::{ConnectedAffiliate, StarsDir, StarsTx};
mod paid;
pub use paid::{BusinessBotBar, ExportedLink, FreeLink, FreeTarget, PaidCmd, PaidEv, PaidPrice, free_link};
mod business;
pub use business::{Away, AwaySchedule, BotRecipients, BotRights, BusinessCmd, BusinessEv, BusinessInfo, ChatLink, ConnectedBot, Greeting, Intro, IntroSticker, MyBusiness, QuickMsg, QuickReply, Recipients, Timezone, WEEK, WorkHours, tme_business_link};
mod stickers;
pub use stickers::{DocRef, FAVED_SET, RECENT_SET, StickerSetInfo, StickerSetRef, addstickers_name};
mod own_stickers;
pub use own_stickers::{NewSticker, OWN_EMOJI_MAX, OWN_STICKERS_MAX, OwnEv, OwnOp, OwnSet, STICKER_FILE_EXTS, short_name_ok};
mod emojikw;
mod custom_emoji;
pub use custom_emoji::norm_reaction;
mod effects;
pub use effects::Effect;
mod viewonce;
pub use viewonce::VIEW_ONCE;
mod namecolor;
mod aitext;
mod dictation;
pub use aitext::Transcript;
mod aicompose;
pub use aicompose::{AiComposeOut, AiDiffKind, AiDiffPart, AiMode, AiTone, AiToneKey};
mod factcheck;
pub use factcheck::{FACT_CHECK_BATCH, FactCheck};
mod widgets;
pub use widgets::{DEFAULT_PERIOD as WIDGET_PERIOD, WidgetInfo};
pub use namecolor::{ColorOption, ProfileCover, StatusLook, default_color};
mod report;
pub use report::ReportStep;
pub use gifts::Gift;
pub use stories::{Story, StoryPeer};
mod story_post;
pub use story_post::{StoryAudience, StoryDraft, is_story_video, probe_video};
mod profile_stories;
pub use profile_stories::{STORY_PAGE, StoryAlbum, StoryList, StoryViewer};
pub use birthdays::Birthday;
pub use chatedit::{ChatRights, ReactionMode};
mod music;
mod manage;
pub use manage::{AdminRights, PartList, Participant};
mod invites;
pub use invites::{InviteDraft, InviteLink, JoinRequest};
pub use privacy::{GlobalPrivacy, PrivacyExceptions};
pub use polls::{NewPoll, PollMedia, PollVoter};
pub use todo::NewTodo;
pub use webapp::{WebAppKind, WebAppOpened};
mod attachbots;
pub use attachbots::{AttachBot, AttachPeer, svg_icon_image};
mod urlauth;
pub use urlauth::{UrlAuthAsk, UrlAuthFrom};
pub use notify::{NotifyException, NotifyScope};

const DIALOG_LIMIT: usize = 300;
pub const PAGE: usize = 50;
/// Maximum display sizes in points; converted to pixels with the screen density in mind,
/// so the GPU never downscales the texture (egui-wgpu has no mipmaps, otherwise you get jaggies).
const AVATAR_PT: f32 = 48.0;
const PHOTO_PT: f32 = 420.0;
const STICKER_PT: f32 = 160.0;
/// Custom emoji in text and reactions.
const EMOJI_PT: f32 = 36.0;
const FULL_PT: f32 = 1600.0;
/// Photos larger than this (px on the long side) are compressed before sending, like Telegram Desktop.
const SEND_PHOTO_PX: u32 = 2560;
const SEARCH_LIMIT: usize = 60;
/// Maximum number of messages to load while reaching the found one.
const JUMP_LIMIT: usize = 1000;

#[derive(Debug)]
pub enum Cmd {
    Connect { api_id: i32, api_hash: String },
    /// Stop the backend thread (account switch, logout).
    Shutdown,
    /// Snapshot of the chat list from the UI (with new previews and counters) for the local cache.
    CacheDialogs(Vec<ChatInfo>),
    RequestCode(String),
    /// The sign-in code; an email code goes as `email_verification`, a new login email's code confirms it.
    SubmitCode(String),
    /// The login email an account without one has to bind (`account.sendVerifyEmailCode`, LoginSetup).
    SetUpLoginEmail(String),
    /// The login email is out of reach: ask to reset it (`auth.resetLoginEmail`).
    ResetLoginEmail,
    SubmitPassword(String),
    QrLogin,
    CancelQr,
    ReloadDialogs,
    OpenChat(PeerId),
    LoadOlder { peer: PeerId, before: i32 },
    /// `send_as` (in every send command): the channel or account to post as, where the chat offers a choice.
    Send { peer: PeerId, text: String, reply_to: Option<ReplyTo>, opts: SendOpts, send_as: Option<PeerId> },
    Edit { peer: PeerId, id: i32, text: String },
    /// Replace a sent message's photo or file with `path` (`as_file`: an image as a document),
    /// keeping its spoiler and caption position; answered with `Ev::MediaReplaced`.
    /// `temp`: the file is the photo editor's, deleted once the upload is over.
    EditMedia { peer: PeerId, id: i32, text: String, path: PathBuf, as_file: bool, spoiler: bool, above: bool, temp: bool },
    /// The sent photo as a file, for the photo editor; answered with `Ev::PhotoForEdit`.
    PhotoForEdit { peer: PeerId, id: i32 },
    Delete { peer: PeerId, ids: Vec<i32> },
    LoadFullPhoto { peer: PeerId, id: i32 },
    /// Set a reaction (`None` removes ours).
    React { peer: PeerId, id: i32, emoji: Option<String> },
    Vote { peer: PeerId, id: i32, options: Vec<Vec<u8>> },
    LoadScheduled(PeerId),
    SendScheduledNow { peer: PeerId, ids: Vec<i32> },
    DeleteScheduled { peer: PeerId, ids: Vec<i32> },
    Reschedule { peer: PeerId, id: i32, at: i64 },
    InlineQuery { peer: PeerId, bot: String, query: String },
    /// Download a media file (video, GIF, audio) into the cache for playback.
    LoadMedia { peer: PeerId, id: i32 },
    /// A video for the player: streamed while it downloads when large (`Ev::MediaStream`), else `Ev::MediaReady`.
    StreamMedia { peer: PeerId, id: i32 },
    /// A message's contents were seen (`readMessageContents`): a voice or round video message
    /// listened to, or a mention looked at.
    MarkListened { peer: PeerId, id: i32 },
    SendInline { peer: PeerId, query_id: i64, result: String, reply_to: Option<ReplyTo>, send_as: Option<PeerId> },
    /// Create or edit a folder (a new one gets a free id, starting from 2).
    SaveFolder(Folder),
    DeleteFolder(i32),
    /// Folder tags on chat rows (`messages.toggleDialogFilterTags`, Premium).
    SetFolderTags(bool),
    /// Folders Telegram recommends (`messages.getSuggestedDialogFilters`).
    LoadSuggestedFolders,
    /// Forum topics (a group with topics enabled).
    LoadTopics(PeerId),
    /// Topic history: the first page (`before: None`) or older messages.
    OpenTopic { peer: PeerId, topic: i32, before: Option<i32> },
    CreateTopic { peer: PeerId, title: String, color: u32 },
    /// Rename (`title`) and/or close or reopen (`closed`) a topic.
    EditTopic { peer: PeerId, id: i32, title: Option<String>, closed: Option<bool> },
    /// Mark a topic as read up to `max_id`.
    ReadTopic { peer: PeerId, topic: i32, max_id: i32 },
    /// Comments on a channel post (from the linked discussion group).
    /// `before`: older comments (id of the oldest loaded one).
    OpenComments { peer: PeerId, id: i32, before: Option<i32> },
    /// Export the whole chat history to Downloads (HTML + JSON, optionally with media).
    ExportChat { peer: PeerId, title: String, media: bool },
    /// Full account export (`account.initTakeoutSession`, requests in `invokeWithTakeout`).
    StartTakeout(TakeoutOptions),
    /// Stop the running account export; the takeout session is closed as failed.
    CancelTakeout,
    /// Inspect the first 16 KB of a `.txt` chat export (`messages.checkHistoryImport`).
    CheckHistoryImport(PathBuf),
    /// Check whether a target chat accepts imported history (`messages.checkHistoryImportPeer`).
    CheckHistoryImportPeer(PeerId),
    /// Upload a `.txt` export and start importing its messages into `peer`.
    StartHistoryImport { peer: PeerId, file: PathBuf },
    /// Find a public chat by @username and open it without joining.
    ResolveUsername(String),
    /// Search public groups, channels and bots by name.
    SearchPublic(String),
    /// Channels search tab: public broadcast channels by name (`contacts.search`).
    SearchChannels(String),
    /// Apps search tab: popular mini app bots (`bots.getPopularAppBots`) matching the query,
    /// plus bots found by name.
    SearchApps(String),
    /// Posts search tab: the free daily quota for this query (`channels.checkSearchPostsFlood`).
    CheckPostsFlood(String),
    /// Posts search tab: public channel posts (`channels.searchPosts`); never paid with Stars.
    SearchPosts(String),
    /// Join a public group or channel.
    Join(PeerId),
    LoadSessions,
    /// Terminate the session on another device (`hash` from `Session`).
    TerminateSession(i64),
    TerminateOtherSessions,
    LoadPrivacy,
    /// A privacy rule: the base audience plus "always" / "never" exceptions.
    SetPrivacy { key: PrivacyKey, audience: Audience, allow: Vec<PeerId>, deny: Vec<PeerId> },
    /// Archive / read time / who can message me (`account.getGlobalPrivacySettings`).
    LoadGlobalPrivacy,
    SetGlobalPrivacy(GlobalPrivacy),
    /// Whether sensitive media is shown unfiltered (`account.getContentSettings`).
    LoadContentSettings,
    /// Websites logged in with Telegram; each answer is `Ev::Websites`.
    /// The auto-delete timer for new chats, in seconds (0 — off); answered with `Ev::DefaultTtl`.
    LoadDefaultTtl,
    SetDefaultTtl(i32),
    /// A chat's auto-delete timer; answered with `Ev::HistoryTtl`.
    SetHistoryTtl { peer: PeerId, period: i32 },
    /// The background gallery (`account.getWallPapers`); answered with `Ev::WallPapers`.
    LoadWallPapers,
    /// Emoji and owned gift chat themes; answered with `Ev::ChatThemes`.
    LoadChatThemes,
    /// A chat's own wallpaper and theme from its full info; `Ev::ChatWallPaper` and `Ev::ChatTheme`.
    LoadChatWallPaper(PeerId),
    /// A wallpaper's picture or pattern into `wallpapers/`; answered with `Ev::WallPaperFile`.
    DownloadWallPaper(WallPaper),
    /// A chat's own wallpaper (`messages.setChatWallPaper`); `None` removes it. `for_both` sets it
    /// for the other side of a private chat too (Premium).
    SetChatWallPaper { peer: PeerId, wall: Option<WallPaper>, for_both: bool },
    /// A picture from disk as a chat's own wallpaper: `account.uploadWallPaper`, then
    /// `messages.setChatWallPaper`; answered with `Ev::ChatWallPaper`.
    UploadChatWallPaper { peer: PeerId, path: PathBuf, for_both: bool },
    /// A private chat's theme (`messages.setChatTheme`); `None` removes it.
    SetChatTheme { peer: PeerId, theme: Option<ThemeKey> },
    /// What the local cache takes by type; answered with `Ev::CacheUsage`.
    /// Days away before the account deletes itself; answered with `Ev::AccountTtl`.
    LoadAccountTtl,
    SetAccountTtl(i32),
    /// Countries and their calling codes in this language (`help.getCountriesList`); `Ev::Countries`.
    LoadCountries(String),
    /// A code to move the account to this number (`account.sendChangePhoneCode`); `Ev::ChangePhoneCode`.
    SendChangePhoneCode(String),
    /// Moves the account to the new number (`account.changePhone`); `Ev::PhoneChanged`.
    ChangePhone { phone: String, hash: String, code: String },
    /// Deletes the account for good (`account.deleteAccount`); `password` — the 2FA one, if set.
    /// Answered with `Ev::AccountDeleted` and `Ev::LoggedOut`. Only ever sent from the confirmed box.
    DeleteAccount { reason: String, password: String },
    LoadCacheUsage,
    /// An emoji game (🎲 🎯 🏀 ⚽ 🎰 🎳); the server rolls the value.
    SendDice { peer: PeerId, emoji: String, reply_to: Option<ReplyTo>, send_as: Option<PeerId> },
    ClearCache(Vec<CacheKind>),
    /// Remove the oldest cached files over this many bytes.
    TrimCache(u64),
    LoadWebsites,
    /// The login email pattern and the passkeys; answered with `Ev::LoginEmail` and `Ev::Passkeys`.
    LoadLoginSecurity,
    /// Send a code to a new login email (`account.sendVerifyEmailCode`, LoginChange): `Ev::LoginEmailCode`.
    ChangeLoginEmail(String),
    /// Confirm the new login email with the code sent to it (`account.verifyEmail`).
    VerifyLoginEmail(String),
    /// Delete a passkey by its id (`account.deletePasskey`).
    DeletePasskey(String),
    /// The interface languages Telegram Desktop offers; answered with `Ev::Languages`.
    LoadLanguages,
    /// A language's strings, from the cache brought up to date or downloaded; answered with `Ev::LangPack`.
    /// `name` is its native name for the list (empty — keep the cached one).
    LoadLangPack { code: String, name: String },
    LogoutWebsite(i64),
    LogoutAllWebsites,
    /// A page of the call log, older than `offset_id` (0 — the newest); answered with `Ev::CallLog`.
    LoadCalls { offset_id: i32, missed: bool },
    /// Delete call log entries (`messages.deleteMessages`); `revoke` — for the other side too.
    DeleteCalls { ids: Vec<(PeerId, i32)>, revoke: bool },
    /// A page of the own Stars history (`offset` empty — the first, which also refreshes the balance);
    /// answered with `Ev::StarsBalance` and `Ev::StarsHistory`. Read only: nothing here spends Stars.
    LoadStars { dir: StarsDir, offset: String },
    /// Connected affiliate programs (`payments.getConnectedStarRefBots`).
    LoadConnectedAffiliates,
    /// Disconnect a connected affiliate program (`payments.editConnectedStarRefBot(revoked: true)`).
    RevokeAffiliate { url: String },
    /// Telegram Business settings, quick replies, chat links and connected bots; answered with `Ev::Business`.
    Business(BusinessCmd),
    /// Paid messages: who writes to us for free, the free-message link, a group's price; answered with `Ev::Paid`.
    Paid(PaidCmd),
    SetSensitive(bool),
    /// Two-step verification state (`account.getPassword`); answered with `Ev::Password`.
    LoadPassword,
    /// Checks the current cloud password before the page offers to change it.
    CheckPassword(String),
    UpdatePassword { current: String, change: PasswordChange },
    ConfirmPasswordEmail(String),
    ResendPasswordEmail,
    CancelPasswordEmail,
    Forward { from: PeerId, ids: Vec<i32>, to: PeerId, send_as: Option<PeerId> },
    /// A location from typed coordinates.
    SendLocation { peer: PeerId, lat: f64, lon: f64, reply_to: Option<ReplyTo>, send_as: Option<PeerId> },
    /// One of our contacts as a contact card.
    SendContact { peer: PeerId, user: PeerId, reply_to: Option<ReplyTo>, send_as: Option<PeerId> },
    /// An inline button with callback data was pressed.
    PressButton { peer: PeerId, id: i32, data: Vec<u8> },
    /// "Play" on a game message: its address opens in the browser.
    PlayGame { peer: PeerId, id: i32 },
    /// The communities we are in; answered with `Ev::Communities`.
    LoadCommunities,
    /// A community's description, linked chats and pending request count; answered with `Ev::CommunityChats`.
    LoadCommunityChats { id: i64, access_hash: i64 },
    /// Pending link requests for a community; answered with `Ev::CommunityRequests`.
    LoadCommunityRequests { id: i64, access_hash: i64 },
    /// Approves or rejects one pending community link request; answered with `Ev::CommunityEdited`.
    HandleCommunityRequest { id: i64, access_hash: i64, peer: PeerId, approve: bool },
    /// Approves or rejects all pending community link requests; answered with `Ev::CommunityEdited`.
    HandleAllCommunityRequests { id: i64, access_hash: i64, approve: bool },
    /// Bans or unbans a participant in a community; answered with `Ev::CommunityEdited`.
    SetCommunityBan { id: i64, access_hash: i64, participant: PeerId, unban: bool },
    /// Chats of a community that `participant` has joined; answered with `Ev::CommunityJoinedChats`.
    LoadCommunityJoinedChats { id: i64, access_hash: i64, participant: PeerId },
    /// Folds or unfolds a community's chats in the list; only a failure is answered.
    ToggleCommunityCollapsed { id: i64, access_hash: i64, collapsed: bool },
    /// Pins or unpins a community row in the main chat list; answered with `Ev::CommunityPinned`.
    SetCommunityPinned { id: i64, access_hash: i64, pinned: bool },
    /// Mutes or unmutes a community row; answered with `Ev::CommunityMuted`.
    SetCommunityMuted { id: i64, access_hash: i64, muted: bool },
    /// Chats and bots that may join a community; answered with `Ev::CommunityCandidates`.
    LoadCommunityCandidates,
    /// Looks up a bot, chat or user by `@username` for community dialogs; answered with `Ev::CommunityCandidateFound`.
    FindCommunityCandidate(String),
    /// Creates a community around a chat; answered with `Ev::CommunityEdited`.
    CreateCommunity { title: String, about: String, peer: PeerId, hidden: bool },
    /// Links, updates visibility of, or unlinks a chat in a community; answered with `Ev::CommunityEdited`.
    SetCommunityLink { id: i64, access_hash: i64, peer: PeerId, linked: bool, hidden: bool },
    /// A callback button on an ephemeral message.
    PressEphemeral { peer: PeerId, id: i32, data: Vec<u8> },
    /// Loads group welcome messages (`ephemeral.getWelcomeMessages`); answered with `Ev::WelcomeMessages`.
    LoadWelcomeMessages(PeerId),
    /// Dismisses a single group welcome message (`ephemeral.deleteWelcomeMessage`).
    DismissWelcomeMessage { peer: PeerId, id: i32 },
    /// Dismisses a group's welcome messages (`ephemeral.deleteAllWelcomeMessages`).
    DismissWelcomeMessages(PeerId),
    /// Forwards an ephemeral message to another chat (`messages.forwardMessages` with `from_ephemeral`).
    ForwardEphemeral { from: PeerId, id: i32, to: PeerId },
    /// Loads frequent guest AI bots (`contacts.getTopPeers(bots_guestchat)`).
    LoadGuestBots,
    /// Searches guest AI bots via `contacts.search`, filtered to `bot_guestchat`.
    SearchGuestBots(String),
    /// Where a giveaway stands for us (`payments.getGiveawayInfo`); answered with `Ev::GiveawayInfo`.
    GiveawayInfo { peer: PeerId, id: i32 },
    /// Who gave a Premium gift code and whether it is used (`payments.checkGiftCode`); answered with `Ev::GiftCode`.
    GiftCodeCheck(String),
    /// Activates a gift code for us (`payments.applyGiftCode`); only from the box's button. Answered with `Ev::GiftCodeApplied`.
    GiftCodeApply(String),
    /// The scoreboard of a game message (`messages.getGameHighScores`); answered with `Ev::GameScores`.
    GameScores { peer: PeerId, id: i32 },
    /// A listed sticker or saved GIF.
    SendSticker { peer: PeerId, doc: i64, reply_to: Option<ReplyTo>, send_as: Option<PeerId> },
    /// Favourite and recent stickers and the installed sets, for the panel.
    LoadStickers,
    /// A set with all its stickers, for the box.
    OpenStickerSet(StickerSetRef),
    /// Add a listed set to the installed ones or remove it.
    InstallStickerSet { id: i64, install: bool },
    /// Sets by name; an empty query gives the trending ones.
    SearchStickerSets(String),
    /// The new order of the installed sets.
    ReorderStickerSets(Vec<i64>),
    FaveSticker { doc: DocRef, unfave: bool },
    LoadSavedGifs,
    SaveGif { doc: DocRef, unsave: bool },
    LoadStickerThumbs(Vec<i64>),
    /// Our own sticker and emoji sets: creating, adding and editing stickers, renaming, deleting.
    OwnStickers(OwnOp),
    Download { peer: PeerId, id: i32 },
    /// What downloads without a click; photos are held back here, the rest in the UI.
    SetAutoDownload(crate::settings::AutoDownload),
    /// A message photo held back by the auto-download settings, now asked for.
    LoadPhoto { peer: PeerId, id: i32 },
    /// Open a chat and load history up to and including message `id`.
    OpenAt { peer: PeerId, id: i32 },
    SetPinned { peer: PeerId, pinned: bool },
    SetMuted { peer: PeerId, muted: bool },
    SetArchived { peer: PeerId, archived: bool },
    MarkRead(PeerId),
    MarkUnread(PeerId),
    SaveDraft { peer: PeerId, text: String },
    Typing(PeerId),
    /// `peer: None` means a global search across all chats.
    Search { peer: Option<PeerId>, query: String, kind: Option<SharedKind>, from: Option<PeerId> },
    Logout,
    // Internal: results of the QR task.
    QrPassword(PasswordToken),
    QrSuccess(Box<tl::types::auth::Authorization>),
    /// Pinned messages of a chat (`messages.search` with the pinned filter).
    LoadPinned(PeerId),
    /// Pin or unpin a message. `one_side` — only for me (private chats).
    PinMessage { peer: PeerId, id: i32, unpin: bool, silent: bool, one_side: bool },
    /// Unpin all messages of a chat.
    UnpinAll(PeerId),
    /// Unread mentions (`reactions: false`) or reactions to our messages.
    LoadUnreadMarks { peer: PeerId, reactions: bool },
    /// Mark all mentions or reactions as read.
    ReadMarks { peer: PeerId, reactions: bool },
    /// Which group members have read our message.
    LoadReadBy { peer: PeerId, id: i32 },
    /// Save a contact: an existing user (`user`), or import by `phone`.
    AddContact { user: Option<PeerId>, phone: String, first: String, last: String },
    DeleteContact(PeerId),
    /// Block or unblock a user (for bots: stop / restart).
    Block { peer: PeerId, blocked: bool },
    LoadBlocked,
    /// Ask the server for a mini app URL; `theme` is the `theme_params` JSON.
    OpenWebApp { peer: PeerId, bot: PeerId, kind: WebAppKind, theme: String },
    /// `t.me/<bot>/<app>?startapp=…` (`app: Some`) or `t.me/<bot>?startapp=…`.
    OpenWebAppLink { username: String, app: Option<String>, start_param: String, theme: String },
    /// Keep an inline-button mini app session alive (every minute while open).
    ProlongWebApp { peer: PeerId, bot: PeerId, query_id: i64 },
    /// `Telegram.WebApp.sendData` from a keyboard-button mini app.
    WebAppData { bot: PeerId, button_text: String, data: String },
    /// `invokeCustomMethod` (cloud storage and the like), answered by `req_id`.
    WebAppMethod { bot: PeerId, req_id: String, method: String, params: String },
    /// A mini app asks whether its bot may message us: `allow` grants it (`bots.allowSendMessage`),
    /// otherwise only check (`bots.canSendMessage`). Answered with `Ev::BotWriteAccess`.
    BotWriteAccess { bot: PeerId, allow: bool },
    /// Share our phone number with a bot as a contact, after the user agreed (`requestPhone`).
    SharePhone { bot: PeerId },
    /// Attachment menu bots, unless the list with `hash` is still current (`Ev::AttachBots`).
    LoadAttachBots { hash: i64 },
    /// `t.me/<bot>?startattach[=…][&choose=…]` clicked in `peer`: the bot's attachment menu entry.
    OpenAttachLink { peer: PeerId, username: String, start_param: String, choose: Vec<AttachPeer> },
    /// Add a bot to the attachment menu or remove it, after the user agreed.
    ToggleAttachBot { bot: PeerId, enabled: bool, write_allowed: bool },
    /// The `url_auth_domains` list from the app config.
    LoadUrlAuthDomains,
    /// A login button or link: does the site offer logging in with Telegram?
    RequestUrlAuth { from: UrlAuthFrom, url: String },
    /// The user agreed to log in; the answer is the signed URL to open.
    AcceptUrlAuth { from: UrlAuthFrom, url: String, write_allowed: bool, share_phone: bool, match_code: Option<String> },
    /// The user chose "Don't log in" for a link; the server is told, as Telegram Desktop does.
    DeclineUrlAuth { url: String },
    /// New title and / or description of a group or channel (`None` — unchanged).
    EditChat { peer: PeerId, title: Option<String>, about: Option<String> },
    SetChatPhoto { peer: PeerId, path: PathBuf },
    /// Default permissions of group members.
    SetChatRights { peer: PeerId, rights: ChatRights },
    /// Which reactions members may leave (`messages.setChatAvailableReactions`).
    SetChatReactions { peer: PeerId, mode: ReactionMode },
    /// Hide a supergroup's member list from members (`channels.toggleParticipantsHidden`).
    SetMembersHidden { peer: PeerId, hidden: bool },
    /// Telegram's aggressive anti-spam in a supergroup (`channels.toggleAntiSpam`).
    SetAntiSpam { peer: PeerId, on: bool },
    /// Slow mode of a supergroup, in seconds (0 — off).
    SetSlowMode { peer: PeerId, seconds: i32 },
    /// Decode again pictures the UI dropped to save memory.
    ReloadImages(Vec<ImgKey>),
    /// People and channels with active stories, for the strip above the chat list.
    LoadStories,
    /// One peer's stories for the viewer.
    LoadPeerStories(PeerId),
    /// Mark a peer's stories seen up to `max_id` (the owner sees us among the viewers).
    ReadStories { peer: PeerId, max_id: i32 },
    /// Download a video story to play it.
    LoadStoryVideo { peer: PeerId, id: i32 },
    /// Our reaction to a story (`None` takes it back).
    ReactStory { peer: PeerId, id: i32, emoji: Option<String> },
    /// A private reply to a story: a message to its owner quoting it.
    ReplyStory { peer: PeerId, id: i32, text: String },
    /// Stealth mode (Premium): hide our views of the last minutes and the next ones.
    StoryStealth,
    /// A page of a profile's stories; `offset` is 0 for the first page, then `next` of the last answer.
    LoadProfileStories { peer: PeerId, list: StoryList, offset: i32 },
    /// The story albums of a profile.
    LoadStoryAlbums(PeerId),
    /// Who saw our story (`offset` empty for the first page). Read only.
    LoadStoryViewers { peer: PeerId, id: i32, offset: String },
    /// Channels and groups we may post stories as (`stories.getChatsToSend`).
    LoadStoryTargets,
    /// Whether a story can go out now (`stories.canSendStory`); `None` is ourselves.
    CanPostStory(Option<PeerId>),
    /// Upload a photo or video and post it as a story (`stories.sendStory`).
    PostStory(StoryDraft),
    /// Change the caption of a story of ours (`stories.editStory`).
    EditStory { peer: PeerId, id: i32, caption: String },
    /// Delete a story of ours (`stories.deleteStories`).
    DeleteStory { peer: PeerId, id: i32 },
    /// Stop uploading the story with this progress id.
    CancelStoryUpload(u64),
    /// Where the messages in Saved Messages came from.
    LoadSavedDialogs,
    /// Saved Messages from one source; `saved` is the Saved Messages chat itself.
    LoadSavedHistory { saved: PeerId, source: PeerId, before: Option<i32> },
    /// Reaction tags of Saved Messages (`messages.getSavedReactionTags`).
    LoadSavedTags,
    /// Messages of Saved Messages tagged with this emoji.
    LoadSavedTagged { saved: PeerId, emoji: String },
    /// Name a tag (Premium); an empty title removes the name.
    RenameSavedTag { emoji: String, title: String },
    /// Gifts shown in a profile.
    LoadGifts(PeerId),
    /// Report messages; start with an empty `option` and pass the chosen one in the next step.
    Report { peer: PeerId, ids: Vec<i32>, option: Vec<u8>, message: String },
    /// Emoji keywords of a language (`en`, `uk`…) for `:word` suggestions.
    LoadEmojiKeywords(String),
    /// Pictures of custom emoji by document id; they come as `ImgKey::Emoji`.
    LoadCustomEmoji(Vec<i64>),
    /// Available standard reactions and their `.tgs` animations (`messages.getAvailableReactions`).
    LoadAvailableReactions,
    /// Download the `.tgs` animation for one standard reaction emoji.
    LoadReactionAnim(String),
    /// The user's custom emoji sets without their emoji (`messages.getEmojiStickers`).
    LoadEmojiSets,
    /// One custom emoji set with its emoji (`messages.getStickerSet`), for the panel and reaction picker.
    LoadEmojiSet(i64),
    /// Trending custom emoji sets without their emoji (`messages.getFeaturedEmojiStickers`), for the panel.
    LoadFeaturedEmoji,
    /// Message effects for the send menu and received messages (`messages.getAvailableEffects`),
    /// then each one's animation file.
    LoadEffects,
    /// The server's name and profile colours beyond the built-in ones.
    LoadPeerColors,
    /// Our recent and the default emoji statuses, for the picker.
    LoadEmojiStatuses,
    /// Emoji offered as a background pattern (`account.getDefaultBackgroundEmojis`).
    LoadBackgroundEmojis,
    /// Our name colour (`profile`: the profile one); `None` goes back to the default. `emoji` is
    /// the background pattern.
    SetNameColor { profile: bool, color: Option<i32>, emoji: Option<i64> },
    /// Our emoji status; `None` removes it, `until` (unix time) makes it temporary.
    SetEmojiStatus { id: Option<i64>, until: Option<i32> },
    /// Channels similar to this one, for its profile.
    LoadSimilarChannels(PeerId),
    /// A bot's preview screenshots and clips in a language (empty: the default), for its profile.
    LoadBotPreviews { peer: PeerId, lang: String },
    /// A preview clip to play: downloaded, then `Ev::BotPreviewVideo`.
    BotPreviewVideo { peer: PeerId, lang: String, id: i64 },
    /// Our bot: adds a picture or clip to its previews.
    BotPreviewAdd { peer: PeerId, lang: String, path: PathBuf },
    /// Our bot: removes a preview.
    BotPreviewDelete { peer: PeerId, lang: String, id: i64 },
    /// Our bot: moves a preview to position `to`.
    BotPreviewMove { peer: PeerId, lang: String, id: i64, to: usize },
    /// The chat's music files for the player queue (`messages.search` with the music filter).
    LoadMusic(PeerId),
    /// The music a user saved to their profile.
    LoadSavedMusic(PeerId),
    /// Downloads track `index` of a user's profile music; answered with `Ev::MediaReady` for id `-1 - index`.
    LoadSavedTrack { peer: PeerId, index: i32 },
    /// Which documents are in our own profile music; answered with `Ev::SavedMusicIds`.
    LoadSavedMusicIds,
    /// Adds a track to our profile music, or removes it (`account.saveMusic`); `id` is a message
    /// of the chat, or `-1 - index` in the user's profile music, or `rich: Some((msg_id, doc_id))`
    /// for a track inside a rich message. Answered with `Ev::SavedMusicIds`.
    SaveMusic { peer: PeerId, id: i32, unsave: bool, rich: Option<(i32, i64)> },
    /// A track was listened to for `secs` seconds (`messages.reportMusicListen`); no answer.
    ReportMusicListen { peer: PeerId, id: i32, secs: i32, rich: Option<(i32, i64)> },
    /// Who we can post as in a supergroup or channel; answered with `Ev::SendAs` (nothing for other chats).
    LoadSendAs(PeerId),
    /// Post as `send_as` in this chat from now on (`messages.saveDefaultSendAs`).
    SaveSendAs { peer: PeerId, send_as: PeerId },
    /// `t.me/<bot>?start=<param>`: open the bot chat ready to start with the parameter.
    OpenBotStart { username: String, param: String },
    /// Start a bot with a deep-link parameter (`messages.startBot`).
    StartBot { peer: PeerId, param: String },
    /// Our birthday (`None` removes it).
    SetBirthday(Option<Birthday>),
    /// Contacts' birthdays today, for the reminder above the chat list.
    LoadBirthdays,
    /// Send a new poll or quiz.
    SendPoll { peer: PeerId, poll: NewPoll, reply_to: Option<ReplyTo>, send_as: Option<PeerId> },
    /// Who voted for what in a public poll, a page after `offset`; answered with `Ev::PollVotes`.
    PollVotes { peer: PeerId, id: i32, offset: Option<String> },
    /// Add our own answer to a poll open for them.
    AddPollAnswer { peer: PeerId, id: i32, text: String },
    /// Close our own poll for good (`messages.editMessage` with the poll marked closed).
    StopPoll { peer: PeerId, id: i32 },
    /// Send a new checklist (Premium on the server side).
    SendTodo { peer: PeerId, todo: NewTodo, reply_to: Option<ReplyTo>, send_as: Option<PeerId> },
    /// Tick and untick checklist items by id.
    ToggleTodo { peer: PeerId, id: i32, completed: Vec<i32>, incompleted: Vec<i32> },
    /// Add items to a checklist: (new item id, title).
    AppendTodo { peer: PeerId, id: i32, items: Vec<(i32, String)> },
    /// Translate a message's text into `to` (a language code).
    Translate { peer: PeerId, id: i32, to: String },
    /// Speech to text of a voice or round video message (Premium, or a few free tries).
    Transcribe { peer: PeerId, id: i32 },
    /// Turn a recording into text for the message field; the file is deleted once uploaded.
    Dictate(PathBuf),
    /// The languages speech is recognised in, for this chat or in general.
    LoadDictationLangs(Option<PeerId>),
    /// A thumb under a finished transcription (`transcription` is the server's id of it).
    RateTranscript { peer: PeerId, id: i32, transcription: i64, good: bool },
    /// The AI summary of a long post, optionally in another language (code) or a built-in tone.
    Summarize { peer: PeerId, id: i32, to_lang: Option<String>, tone: Option<String> },
    /// Rewrite a draft (markup) with AI; answered with `Ev::AiComposed`.
    AiCompose { draft: String, mode: AiMode, rich: bool },
    /// The tones the AI editor offers; answered with `Ev::AiTones`.
    LoadAiTones,
    /// Create a custom AI tone (`aicompose.createTone`).
    AiCreateTone { title: String, prompt: String, emoji_id: i64 },
    /// Edit one of our custom AI tones (`aicompose.updateTone`).
    AiUpdateTone { key: AiToneKey, title: String, prompt: String },
    /// Delete one of our custom AI tones (`aicompose.deleteTone`).
    AiDeleteTone(AiToneKey),
    /// Save or unsave someone else's AI tone (`aicompose.saveTone`).
    AiSaveTone { key: AiToneKey, unsave: bool },
    /// Fresh fact checks of shown messages marked `need_check`, at most `FACT_CHECK_BATCH` ids.
    LoadFactChecks { peer: PeerId, ids: Vec<i32> },
    /// Set (or, empty, remove) a member's tag in a group; `Ev::MemberTag` follows.
    SetMemberTag { peer: PeerId, user: PeerId, tag: String },
    /// Whether we are a fact checker (`can_edit_factcheck` in the app config); `Ev::FactCheckRights`.
    LoadFactCheckRights,
    /// Add or change a message's fact check (markup); an empty text removes it.
    EditFactCheck { peer: PeerId, id: i32, text: String },
    /// A widget asks its bot (`messages.getBotWidgetQueryAnswer`); `req` pairs it with `Ev::WidgetAnswer`.
    WidgetQuery { peer: PeerId, id: i32, req: u32, data: String },
    /// Poll a shared widget's shared state; `hash` of the one we have (0 at first). `Ev::WidgetPublicData`.
    WidgetPublicData { peer: PeerId, id: i32, hash: i64 },
    /// Whether the chat's full info lets us offer whole-chat translation; answered with `Ev::TranslationOffer`.
    LoadTranslationOffer(PeerId),
    /// Translate several messages at once (whole-chat translation), at most `TRANSLATE_BATCH` ids.
    TranslateMany { peer: PeerId, ids: Vec<i32>, to: String },
    /// Translate rich messages (`messages.translateRichMessage`), answered with `Ev::TranslatedRich`.
    TranslateRich { peer: PeerId, ids: Vec<i32>, to: String },
    /// Turn the translation bar off (`disabled`) or back on for a chat, for all our devices.
    TogglePeerTranslations { peer: PeerId, disabled: bool },
    /// Find the first message sent at or after `date` (unix time), for the calendar.
    JumpToDate { peer: PeerId, date: i32 },
    /// Days with photos or videos before `before` (unix time), for the calendar.
    LoadMediaDays { peer: PeerId, before: i32 },
    /// Sponsored messages of a channel (`messages.getSponsoredMessages`).
    LoadSponsored(PeerId),
    /// The ad was shown on screen; the server counts views.
    ViewSponsored(Vec<u8>),
    /// The ad's button or card was clicked.
    ClickSponsored(Vec<u8>),
    /// Report an ad; an empty `option` asks the server for the list of reasons.
    ReportSponsored { peer: PeerId, random_id: Vec<u8>, option: Vec<u8> },
    /// Show or hide ads everywhere — Premium only (`account.toggleSponsoredMessages`).
    SetAdsEnabled(bool),
    /// Turn notifications for a whole category on or off.
    SetNotifyDefault { scope: NotifyScope, muted: bool },
    /// Chats of a category with settings of their own.
    LoadNotifyExceptions(NotifyScope),
    /// Drop a chat's own notification settings: it follows its category again.
    ResetNotify(PeerId),
    /// Send connections through this proxy link from now on (empty: straight to Telegram).
    SetProxy(String),
    /// Whether a proxy reaches Telegram, and its ping.
    CheckProxy(String),
    /// Fetches the proxy-sponsored channel (`help.getPromoData`).
    LoadPromo,
    /// The account's saved ringtones, then their files into the cache.
    LoadRingtones,
    /// Upload an audio file as a new ringtone (`account.uploadRingtone`).
    UploadRingtone(PathBuf),
    /// Remove a saved ringtone by document id.
    DeleteRingtone(i64),
    /// Whose reactions notify (`account.getReactionsNotifySettings`).
    LoadReactionNotify,
    SetReactionNotify(ReactionNotify),
    /// Preview for the link being typed (`messages.getWebPagePreview`).
    WebPreview(String),
    /// The Instant View of a page by its URL (`messages.getWebPage`); answered with `Ev::InstantView`.
    InstantView { url: String },
    /// A rich message's full layout (`messages.getRichMessage`); answered with `Ev::InstantView`
    /// under `key`, since the reader draws the same blocks.
    RichMessage { peer: PeerId, id: i32, key: String },
    /// File `doc` of rich message `id`: saved to Downloads (`Ev::Downloaded`), or with `track`
    /// into the media cache as that playlist id (`Ev::MediaReady`).
    RichFile { peer: PeerId, id: i32, doc: i64, track: Option<i32> },
    /// Chat members for the @mention popup.
    LoadMentions { peer: PeerId, query: String },
    /// Chat bot commands for the `/` menu.
    LoadBotCommands(PeerId),
    /// Info panel: description, links, members, notifications (`getFullUser` / `getFullChat` / `getFullChannel`).
    LoadChatInfo(PeerId),
    /// Group or channel members; empty `query` means everyone, `admins` means admins only.
    LoadMembers { peer: PeerId, query: String, admins: bool },
    /// Create an invite link (for admins that have none yet).
    ExportInvite(PeerId),
    /// One tab of a chat's shared media; `before` loads older items.
    LoadShared { peer: PeerId, kind: SharedKind, before: Option<i32> },
    /// Chat notifications: `mute_until` is unix time (0 = on, `i32::MAX` = forever);
    /// `sound: None` keeps the category's sound.
    SetNotify { peer: PeerId, mute_until: i32, silent: bool, sound: Option<Sound> },
    /// Leave a group or channel.
    LeaveChat(PeerId),
    /// Clear history; `revoke` also clears it for the other side (private chats only).
    ClearHistory { peer: PeerId, revoke: bool },
    /// Delete the chat from the list (groups and channels are left as well).
    DeleteChat { peer: PeerId, revoke: bool },
    /// Own profile for "My account": name, bio, username, phone, avatar.
    LoadProfile,
    /// First name, last name and bio (`account.updateProfile`).
    SaveProfile { first: String, last: String, bio: String },
    /// Whether a username is free (`account.checkUsername`); answered with `Ev::UsernameCheck`.
    CheckUsername(String),
    /// New username (`account.updateUsername`); empty removes it.
    SetUsername(String),
    /// Show or hide one of our extra usernames in the profile (`account.toggleUsername`).
    ToggleUsername { name: String, active: bool },
    /// The order of our usernames in the profile (`account.reorderUsernames`).
    ReorderUsernames(Vec<String>),
    /// New profile photo from a file (`photos.uploadProfilePhoto`).
    SetProfilePhoto(PathBuf),
    /// Send a queued message; until it succeeds it stays in the cache and survives a restart.
    SendQueued(Queued),
    /// Only store the state of a queued message (e.g. "failed") without sending.
    StoreQueued(Queued),
    /// Remove a message from the queue (deleted by the user).
    DropQueued(i64),
    /// New order of pinned chats in the main list or the archive (`messages.reorderPinnedDialogs`).
    ReorderPinned { archived: bool, order: Vec<PeerId> },
    /// New folder order (`messages.updateDialogFiltersOrder`).
    ReorderFolders(Vec<i32>),
    /// Contact list for "New chat".
    LoadContacts,
    /// People search by name or @username: own and global results.
    SearchContacts(String),
    /// New group with the chosen members (`messages.createChat`).
    CreateGroup { title: String, users: Vec<PeerId> },
    /// New channel (`channels.createChannel`).
    CreateChannel { title: String, about: String },
    /// Whether `name` is free for a channel's public link (`channels.checkUsername`).
    CheckChannelUsername { peer: PeerId, name: String },
    /// A channel's public link `t.me/<name>`; empty makes it private (`channels.updateUsername`).
    SetChannelUsername { peer: PeerId, name: String },
    /// Add people to a channel (`channels.inviteToChannel`).
    InviteToChannel { peer: PeerId, users: Vec<PeerId> },
    /// Statistics of a channel or supergroup (`stats.getBroadcastStats` / `getMegagroupStats`), asked in
    /// `dc` (`full.stats_dc`) when known; `dark` asks for chart colours for the dark theme.
    LoadStats { peer: PeerId, megagroup: bool, dc: Option<i32>, dark: bool },
    /// A statistics graph sent as a token (`stats.loadAsyncGraph`); `index` is its place in the list
    /// of the overview, or of post `msg`'s page.
    LoadStatsGraph { peer: PeerId, dc: Option<i32>, msg: Option<i32>, index: usize, token: String },
    /// Zoom into one day on a statistics graph (`stats.loadAsyncGraph` with `x`).
    LoadStatsZoom { peer: PeerId, dc: Option<i32>, msg: Option<i32>, index: usize, token: String, x: i64 },
    /// Statistics of one channel post or story (`stats.getMessageStats` / `getStoryStats`) and who shared it publicly.
    LoadMessageStats { peer: PeerId, msg: i32, story: bool, dc: Option<i32>, dark: bool },
    /// Next page of public shares for a post or story.
    LoadMoreForwards { peer: PeerId, msg: i32, story: bool, dc: Option<i32>, offset: String },
    /// Toggle automatic translation on a broadcast channel (`channels.toggleAutotranslation`).
    SetAutotranslation { peer: PeerId, enabled: bool },
    /// Turn sponsored messages on or off in a broadcast channel (`channels.restrictSponsoredMessages`).
    SetRestrictSponsored { peer: PeerId, restricted: bool },
    /// "Recent actions" of a channel or supergroup, older than event `before`.
    LoadAdminLog { peer: PeerId, before: Option<i64> },
    /// Author signatures under channel posts (`channels.toggleSignatures`).
    SetSignatures { peer: PeerId, on: bool },
    /// Groups that may become this channel's discussion group.
    LoadDiscussionGroups(PeerId),
    /// Link a discussion group to a channel; `None` unlinks it.
    SetDiscussionGroup { peer: PeerId, group: Option<PeerId> },
    /// Admins, restricted or removed members, or a member search (`channels.getParticipants`).
    LoadParticipants { peer: PeerId, list: PartList },
    /// Promote or change an admin; `None` dismisses (`channels.editAdmin`, `messages.editChatAdmin`).
    EditAdmin { peer: PeerId, user: PeerId, rights: Option<AdminRights>, rank: String },
    /// Personal restrictions of a member until `until` (0 — forever) (`channels.editBanned`).
    RestrictMember { peer: PeerId, user: PeerId, rights: ChatRights, until: i32 },
    /// Remove and ban a member (`channels.editBanned`; basic groups: `messages.deleteChatUser`).
    BanMember { peer: PeerId, user: PeerId },
    /// Lift a member's restrictions or ban.
    UnbanMember { peer: PeerId, user: PeerId },
    /// Our invite links, active and revoked (`messages.getExportedChatInvites`).
    LoadInviteLinks(PeerId),
    /// Create a link (`link: None`) or edit one (`exportChatInvite`, `editExportedChatInvite`).
    SaveInviteLink { peer: PeerId, link: Option<String>, draft: InviteDraft },
    RevokeInviteLink { peer: PeerId, link: String },
    /// Delete a revoked link (`deleteExportedChatInvite`).
    DeleteInviteLink { peer: PeerId, link: String },
    /// Delete all our revoked links (`deleteRevokedExportedChatInvites`).
    DeleteRevokedInvites(PeerId),
    /// People asking to join (`getChatInviteImporters` with `requested`).
    LoadJoinRequests(PeerId),
    /// Approve or dismiss one request, or all of them with `user: None`.
    AnswerJoinRequest { peer: PeerId, user: Option<PeerId>, approve: bool },
    /// What a `t.me/addlist/<slug>` link offers (`chatlists.checkChatlistInvite`).
    CheckChatlist(String),
    /// Chats added to a shared folder since we joined it.
    CheckChatlistUpdates(i32),
    /// Which chats leaving a shared folder would leave too.
    AskLeaveChatlist(i32),
    /// Join, update or leave a shared folder with the ticked chats.
    ApplyChatlist { action: ChatlistAction, peers: Vec<PeerId> },
    /// Export one of our folders as a `t.me/addlist/…` link (`chatlists.exportChatlistInvite`).
    ShareFolder(i32),
    /// A chat's boost level (`premium.getBoostsStatus`) and our slots (`premium.getMyBoosts`).
    LoadBoosts(PeerId),
    /// Boost `peer` with these slots, moving them from other chats (`premium.applyBoost`).
    ApplyBoost { peer: PeerId, slots: Vec<i32> },
    /// A page of the chat's boosters, for admins (`premium.getBoostsList`); `offset` empty — the first.
    LoadBoosters { peer: PeerId, offset: String },
    /// A `t.me/boost/<name>` or `t.me/<name>?boost` link: resolve the chat, answer `Ev::BoostLink`.
    OpenBoostLink(String),
    /// Make `user` the owner (`messages.editChatCreator`); `password: None` only checks whether we may.
    TransferOwnership { peer: PeerId, user: PeerId, password: Option<String> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImgKey {
    Avatar(PeerId),
    Photo(PeerId, i32),
    /// Full-size photo for the viewer.
    Full(PeerId, i32),
    Sticker(i64),
    /// Link preview picture above the composer (by page id).
    WebPage(i64),
    /// Sponsored message picture (by photo id).
    Sponsored(i64),
    /// A story picture or a video story's cover.
    Story(PeerId, i32),
    /// A custom emoji (by document id) drawn inside text.
    Emoji(i64),
    /// A wallpaper's gallery thumbnail (by document id).
    Wall(i64),
    /// An Instant View or bot preview picture, or a video cover (by photo or document id).
    Page(i64),
    /// An attachment menu bot's rasterized SVG icon mask (white RGBA, tinted by the UI).
    AttachIcon(PeerId),
}

pub enum Ev {
    NeedPhone,
    NeedCode(CodeVia),
    NeedPassword(Option<String>),
    Qr(String),
    LoggedIn(String),
    Dialogs(Vec<ChatInfo>),
    History { peer: PeerId, msgs: Vec<Msg>, older: bool },
    NewMsg(Msg),
    Edited(Msg),
    /// A page of poll voters; `more`: it continues the list already shown.
    PollVotes { peer: PeerId, id: i32, more: bool, voters: Vec<PollVoter>, next: Option<String> },
    /// A message whose media was replaced: its old pictures and files are stale.
    MediaReplaced(Msg),
    /// A sent photo on disk (from the media cache), to open in the editor.
    PhotoForEdit { peer: PeerId, id: i32, path: Result<PathBuf, String> },
    /// `peer: None`: deletion not tied to a channel (private chats and small groups).
    Deleted { ids: Vec<i32>, peer: Option<PeerId> },
    Image { key: ImgKey, image: ColorImage },
    /// The `.tgs` or `.webm` file of an animated custom emoji, played in text once its still picture is shown.
    CustomEmojiFile { id: i64, path: std::path::PathBuf },
    /// The `.tgs` animation of a standard reaction emoji, played once when reacted with.
    ReactionAnim { emoji: String, path: std::path::PathBuf },
    /// The installed custom emoji sets, their emoji still empty.
    EmojiSets(Vec<StickerSetInfo>),
    /// One custom emoji set in full.
    EmojiSet(StickerSetInfo),
    /// Trending custom emoji sets, their emoji still empty.
    FeaturedEmoji(Vec<StickerSetInfo>),
    /// Message effects that can be sent and shown.
    Effects(Vec<Effect>),
    /// The `.tgs` animation of a message effect, played over its message.
    EffectFile { id: i64, path: std::path::PathBuf },
    /// Colours from `help.getPeerColors` / `help.getPeerProfileColors`.
    PeerColors { names: Vec<ColorOption>, profiles: Vec<ColorOption> },
    /// Emoji statuses to pick from (document ids), recent first.
    EmojiStatuses(Vec<i64>),
    /// Emoji to pick a background pattern from.
    BackgroundEmojis(Vec<i64>),
    /// Someone's emoji status changed (`updateUserEmojiStatus`).
    UserEmojiStatus { peer: PeerId, look: StatusLook },
    Folders(Vec<Folder>),
    /// Whether chat rows show folder tags.
    FolderTags(bool),
    /// Recommended folders with their descriptions.
    SuggestedFolders(Vec<(Folder, String)>),
    Stickers(Vec<StickerSetInfo>),
    /// A set opened in the box.
    StickerSet(StickerSetInfo),
    /// A set was installed (with its stickers) or removed (`installed: false`).
    StickerSetChanged(StickerSetInfo),
    /// Answers about our own sticker sets.
    OwnStickers(OwnEv),
    /// Found sets, or trending ones for an empty query.
    FoundStickerSets { query: String, sets: Vec<StickerSetInfo> },
    FavedStickers(Vec<(i64, String)>),
    /// Saved GIFs, newest first; previews come by `ImgKey::Sticker`.
    SavedGifs(Vec<i64>),
    UploadProgress { id: u64, done: u64, total: u64 },
    UploadDone(u64),
    /// `unread`: someone else's reaction to our message we haven't seen yet.
    Reactions { peer: PeerId, id: i32, reactions: Vec<Reaction>, unread: bool },
    MediaReady { peer: PeerId, id: i32, path: PathBuf },
    /// A large video plays from this local URL while it downloads (`backend/stream.rs`).
    MediaStream { peer: PeerId, id: i32, url: String },
    /// Voice or round video messages were listened to (`peer: None`: private chats and small groups).
    Listened { peer: Option<PeerId>, ids: Vec<i32> },
    Scheduled { peer: PeerId, msgs: Vec<Msg> },
    InlineResults { peer: PeerId, bot: String, query: String, query_id: i64, results: Vec<InlineResult> },
    /// Bot's answer to a button press: the text and whether to show it as an alert.
    BotAnswer { text: String, alert: bool },
    /// Someone is typing (`active: false` means they stopped).
    Typing { peer: PeerId, who: String, active: bool },
    Presence { peer: PeerId, presence: Presence },
    Draft { peer: PeerId, text: String },
    /// Read on another device: how many unread remain.
    ReadInbox { peer: PeerId, unread: i32 },
    /// The peer read our messages up to `max_id`.
    ReadOutbox { peer: PeerId, max_id: i32 },
    /// Search answer; `kind` and `from` limit in-chat search to one type of message and one member.
    SearchResults { peer: Option<PeerId>, query: String, kind: Option<SharedKind>, from: Option<PeerId>, hits: Vec<SearchHit> },
    Topics { peer: PeerId, topics: Vec<Topic> },
    /// A topic renamed, closed or hidden elsewhere (`updateEditForumTopic`); `None` fields stay as they are.
    TopicEdited { peer: PeerId, id: i32, title: Option<String>, closed: Option<bool>, hidden: Option<bool> },
    /// A page of topic history: merged into the chat history (`older` means earlier messages).
    TopicHistory { peer: PeerId, topic: i32, msgs: Vec<Msg>, older: bool },
    /// Comments on post `post`: the discussion group, its root message and the comments themselves.
    Comments { peer: PeerId, post: i32, discussion: PeerId, root: i32, msgs: Vec<Msg>, older: bool },
    /// Export: how many messages have been exported so far.
    ExportProgress { peer: PeerId, done: usize },
    Exported { peer: PeerId, dir: PathBuf, count: usize },
    /// Full account export: progress, the 24-hour wait, the result.
    Takeout(TakeoutEv),
    /// Result of `messages.checkHistoryImport` on the selected `.txt` file.
    HistoryImportChecked(Result<ImportParsed, String>),
    /// Server confirmation prompt (or error) from `messages.checkHistoryImportPeer`.
    HistoryImportPeerChecked { peer: PeerId, result: Result<String, String> },
    /// Result of `messages.initHistoryImport` + `messages.startHistoryImport`.
    HistoryImportDone(Result<(), String>),
    /// A public chat found by username (may not be in the dialog list).
    ChatFound(ChatInfo),
    PublicResults { query: String, chats: Vec<ChatInfo> },
    /// Channels search tab results.
    ChannelResults { query: String, chats: Vec<ChatInfo> },
    /// Apps search tab results: bots with mini apps.
    AppResults { query: String, bots: Vec<ChatInfo> },
    /// Free public post searches left for `query`.
    PostsFlood { query: String, flood: PostsFlood },
    /// Public posts; `error` is the server's refusal (limits, Premium), shown in the tab.
    PostResults { query: String, hits: Vec<SearchHit>, flood: Option<PostsFlood>, error: Option<String> },
    Joined(PeerId),
    Sessions(Vec<Session>),
    Privacy(PrivacyKey, PrivacyState),
    PrivacyExceptions(PrivacyKey, PrivacyExceptions),
    GlobalPrivacy(GlobalPrivacy),
    /// Sensitive content: shown unfiltered, and whether the account may change that.
    ContentSettings { enabled: bool, can_change: bool },
    Websites(Vec<WebSession>),
    /// The masked login email (`None` — none is set).
    LoginEmail(Option<String>),
    /// A code went to the new login email.
    LoginEmailCode { pattern: String },
    Passkeys(Vec<Passkey>),
    /// A login email or passkey request was refused.
    LoginSecurityFailed(String),
    /// Calls, newest first, each as its service message; `append` continues the list, `more` — older ones exist.
    CallLog { calls: Vec<SearchHit>, append: bool, more: bool },
    /// Call log entries that were deleted.
    CallsDeleted(Vec<(PeerId, i32)>),
    Languages(Vec<LangInfo>),
    /// A language pack, already saved to the cache, or why it couldn't be loaded.
    LangPack { code: String, pack: Result<LangPack, String> },
    /// The own Stars balance in whole Stars plus the fraction.
    StarsBalance { stars: i64, nanos: i32 },
    /// A page of Stars transactions; `next` is the offset of the next page (empty — no more).
    StarsHistory { dir: StarsDir, list: Vec<StarsTx>, next: String, append: bool },
    ConnectedAffiliates(Vec<ConnectedAffiliate>),
    /// Answers to `Cmd::Business`.
    Business(BusinessEv),
    /// Answers to `Cmd::Paid`.
    Paid(PaidEv),
    /// (type, bytes, files) of the local cache.
    CacheUsage(Vec<(CacheKind, u64, usize)>),
    DefaultTtl(i32),
    AccountTtl(i32),
    /// Calling codes for the change-number form.
    Countries(Vec<CountryCode>),
    /// The code to the new number is on its way: `length` digits, in Telegram (`via_app`) or by SMS.
    ChangePhoneCode { phone: String, hash: String, length: i32, via_app: bool },
    /// The account now has this number.
    PhoneChanged(String),
    /// The account was deleted on the server; `LoggedOut` follows.
    AccountDeleted,
    /// Changing the number or deleting the account was refused.
    AccountActionFailed(String),
    HistoryTtl { peer: PeerId, period: i32 },
    WallPapers(Vec<WallPaper>),
    ChatThemes(Vec<ChatTheme>),
    /// A wallpaper document is on disk.
    WallPaperFile { doc: i64, path: PathBuf },
    /// A chat's own wallpaper (`None` — it has none).
    ChatWallPaper { peer: PeerId, wall: Option<WallPaper> },
    /// A chat's theme; one known only by its key is looked up in `Ev::ChatThemes`.
    ChatTheme { peer: PeerId, theme: Option<ChatTheme> },
    /// `updatePeerWallpaper`: the chat's wallpaper changed and is asked again.
    ChatWallPaperChanged(PeerId),
    /// A channel we may restyle: its boost level and the levels a gallery and a custom wallpaper need.
    WallPaperAccess { peer: PeerId, level: i32, need: i32, need_custom: i32 },
    Password(PasswordState),
    /// The current password was right; the recovery email it is bound to.
    PasswordChecked { email: String },
    /// A two-step verification request was refused (wrong password, bad email or code).
    PasswordFailed(String),
    Notice(String),
    Error(String),
    LoggedOut,
    /// All pinned messages of a chat, oldest first.
    Pinned { peer: PeerId, msgs: Vec<Msg> },
    /// Messages were pinned or unpinned (our action or a server update).
    PinnedChanged { peer: PeerId, ids: Vec<i32>, pinned: bool },
    /// Ids of unread mentions or reactions, oldest first.
    UnreadMarks { peer: PeerId, reactions: bool, ids: Vec<i32> },
    /// Who has read the message: (name, when).
    ReadBy { peer: PeerId, id: i32, readers: Vec<(String, String)> },
    /// New view count of a channel post.
    Views { peer: PeerId, id: i32, views: i32 },
    WebAppOpened(WebAppOpened),
    /// The bot's menu button opens a mini app: its text and URL.
    BotMenuApp { peer: PeerId, text: String, url: String },
    /// Answer to `WebAppMethod`: the result JSON or an error.
    WebAppMethodResult { bot: PeerId, req_id: String, result: Result<String, String> },
    /// Whether the bot may message us now; `asked`: the answer to an `allow`.
    BotWriteAccess { bot: PeerId, allowed: bool, asked: bool },
    /// Our contact reached the bot (`false`: it failed).
    PhoneShared { bot: PeerId, sent: bool },
    /// The attachment menu bots and the hash of this list.
    AttachBots { hash: i64, bots: Vec<AttachBot> },
    /// The bot of a `startattach` link clicked in `peer`.
    AttachBotFound { peer: PeerId, bot: AttachBot, start_param: String, choose: Vec<AttachPeer> },
    /// A bot was added to the attachment menu or removed.
    AttachBotToggled { bot: PeerId, enabled: bool },
    /// `updateAttachMenuBots`: the menu changed (e.g. on another device), so it is loaded again.
    AttachBotsChanged,
    /// Domains whose links go through `requestUrlAuth`.
    UrlAuthDomains(Vec<String>),
    /// A site offers logging in: ask the user.
    UrlAuthAsk(UrlAuthAsk),
    /// The address to open now (signed after a login, or the plain one).
    UrlAuthOpen(String),
    /// A file was saved to Downloads; the UI opens it (asking first for programs).
    Downloaded(PathBuf),
    /// Contacts whose birthday is today.
    Birthdays(Vec<(ChatInfo, Birthday)>),
    /// The story strip, in the server's order (unseen first).
    Stories(Vec<StoryPeer>),
    /// Stealth mode: active until, and can be turned on again after (unix time, 0 — not set).
    StoryStealth { active_until: i64, cooldown_until: i64 },
    /// A peer's stories in posting order and the last one we saw.
    PeerStories { peer: PeerId, stories: Vec<Story>, max_read: i32 },
    /// A video story is on disk.
    StoryVideo { peer: PeerId, id: i32, path: PathBuf },
    /// A page of a profile's stories, `total` in all; `next` asks for the following page.
    ProfileStories { peer: PeerId, list: StoryList, stories: Vec<Story>, total: i32, next: i32, done: bool, append: bool },
    StoryAlbums { peer: PeerId, albums: Vec<StoryAlbum> },
    /// A page of the viewers of our story and its counters.
    StoryViewers { peer: PeerId, id: i32, viewers: Vec<StoryViewer>, views: i32, reactions: i32, next: String, append: bool },
    /// Channels and groups we may post stories as.
    StoryTargets(Vec<ChatInfo>),
    /// Stories left to post today, or why none can go out (limit, Premium).
    StoryCanPost { target: Option<PeerId>, result: Result<i32, String> },
    /// Our story went out: its owner and the server's copy, when the answer carried them.
    StoryPosted { peer: Option<PeerId>, story: Option<Story> },
    StoryPostFailed(String),
    StoryDeleted { peer: PeerId, id: i32 },
    StoryEdited { peer: PeerId, id: i32, caption: String },
    /// Someone's stories changed (`updateStory`): the strip is stale.
    StoryChanged(PeerId),
    /// Sources of Saved Messages, newest first.
    SavedDialogs(Vec<ChatInfo>),
    /// A page of Saved Messages from one source.
    SavedHistory { source: PeerId, msgs: Vec<Msg>, older: bool },
    SavedTags(Vec<SavedTag>),
    /// The tags changed on another device or by a reaction here.
    SavedTagsChanged,
    SavedTagged(Vec<Msg>),
    /// The next step of a report.
    ReportStep { peer: PeerId, ids: Vec<i32>, step: ReportStep },
    /// Keywords of one language, each with its emoji.
    EmojiKeywords { words: Vec<(String, Vec<String>)> },
    /// A profile's gifts and how many there are in all.
    Gifts { peer: PeerId, gifts: Vec<Gift>, total: i32 },
    /// Recommended channels for a channel's profile; `total` counts those shown only with Premium.
    SimilarChannels { peer: PeerId, chats: Vec<ChatInfo>, total: i32 },
    /// A bot's preview media in `lang`; empty when it has none. `langs` (the owner's view) are the
    /// languages with a set of their own; `own`: the bot is ours to edit.
    BotPreviews { peer: PeerId, previews: Vec<BotPreview>, langs: Vec<String>, lang: String, own: bool },
    /// A preview clip downloaded for playing.
    BotPreviewVideo { id: i64, path: PathBuf },
    /// A chat's music files, oldest first.
    Music { peer: PeerId, msgs: Vec<Msg> },
    /// A user's profile music in their order, and how many tracks there are in all.
    SavedMusic { peer: PeerId, tracks: Vec<MediaInfo>, total: i32 },
    /// Document ids of our own profile music.
    SavedMusicIds(Vec<i64>),
    /// Who we can post as in a chat, and the chat's current choice.
    SendAs { peer: PeerId, peers: Vec<SendAsPeer>, current: Option<PeerId> },
    /// The bot chat was opened from a start link: the Start bar carries `param`.
    BotStart { peer: PeerId, param: String },
    /// A group or channel got a new title.
    ChatTitle { peer: PeerId, title: String },
    /// A contact was added or renamed.
    ContactSaved(ChatInfo),
    ContactRemoved(PeerId),
    Blocked { peer: PeerId, blocked: bool },
    /// Blocked users and chats, newest first.
    BlockedList(Vec<ChatInfo>),
    /// Translated text (formatting as spans), or the server's error.
    Translated { peer: PeerId, id: i32, to: String, result: Result<(String, Vec<Span>), String> },
    /// A transcription (maybe still pending) or why there is none.
    Transcribed { peer: PeerId, id: i32, result: Result<Transcript, String> },
    /// A dictation's text by its transcription id; `pending` ones grow through updates.
    Dictated(Result<(i64, Transcript), String>),
    /// Language codes dictation understands (`messages.getTranscriptionLangs`).
    DictationLangs { peer: Option<PeerId>, langs: Result<Vec<String>, String> },
    /// A post's AI summary (formatting as spans), or the server's error.
    Summarized { peer: PeerId, id: i32, result: Result<(String, Vec<Span>), String> },
    /// The AI editor's answer for `draft` (markup + optional diff), or the server's error.
    AiComposed { draft: String, mode: AiMode, rich: bool, result: Result<AiComposeOut, String> },
    AiTones(Vec<AiTone>),
    AiToneSaved(AiTone),
    AiToneRemoved(AiToneKey),
    Communities(Vec<Community>),
    CommunityChats { id: i64, about: String, chats: Vec<CommunityLinkedChat>, pending_requests: i32 },
    CommunityRequests { id: i64, requests: Vec<CommunityLinkRequest> },
    CommunityJoinedChats { id: i64, participant: PeerId, chats: Vec<ChatInfo> },
    /// Community rows of the chat list, which chats they link and their pinned order.
    CommunityDialogs(CommunityDialogs),
    /// The server refused to fold it: the row's real state.
    CommunityCollapsed { id: i64, collapsed: bool },
    CommunityPinned { id: i64, pinned: bool },
    CommunityMuted { id: i64, muted: bool },
    /// Live signal that a community or dialog folders may have changed (`None` = folders).
    CommunityChanged(Option<i64>),
    CommunityCandidates(Vec<ChatInfo>),
    CommunityCandidateFound(Result<ChatInfo, String>),
    /// A community was created, a link/request/ban changed, or why not.
    CommunityEdited(Result<(), String>),
    /// A new or edited message only we see.
    Ephemeral(EphemeralMsg),
    EphemeralGone { peer: PeerId, ids: Vec<i32> },
    /// Group welcome messages from `ephemeral.getWelcomeMessages`.
    WelcomeMessages { peer: PeerId, msgs: Vec<EphemeralMsg> },
    /// A giveaway's state for us in words, or the server's error.
    GiveawayInfo { peer: PeerId, id: i32, result: Result<String, String> },
    /// What a gift code is, or the server's error in words.
    GiftCode { slug: String, result: Result<GiftCodeInfo, String> },
    /// The code was applied (Premium is on), or why not.
    GiftCodeApplied { slug: String, result: Result<(), String> },
    /// A game's high scores, best first.
    GameScores { peer: PeerId, id: i32, result: Result<Vec<GameScore>, String> },
    /// Fact checks by message id, from `messages.getFactCheck`.
    FactChecks { peer: PeerId, checks: Vec<(i32, FactCheck)> },
    /// The bot changed a widget's state (`updateMessageWidgetData`): `None` keeps a field, `""` clears it.
    WidgetData { peer: PeerId, id: i32, public: Option<String>, public_hash: Option<i64>, chat: Option<String> },
    /// The bot's answer to a widget's request, or the server's error name.
    WidgetAnswer { peer: PeerId, id: i32, req: u32, result: Result<Option<String>, String> },
    /// A polled shared state: `data` is (hash, text) when it changed; `period` is when to ask again (s).
    WidgetPublicData { peer: PeerId, id: i32, data: Option<(i64, String)>, period: i32 },
    /// Someone's tag in a group changed, ours or live; `name` finds their messages (they carry no sender id).
    MemberTag { chat: PeerId, user: PeerId, name: String, tag: String },
    /// We may add fact checks to channel posts, up to `limit` characters.
    FactCheckRights { can_edit: bool, limit: usize },
    /// `translations_disabled` from the chat's full info, inverted.
    TranslationOffer { peer: PeerId, offered: bool },
    /// Translations of `ids` in order (id, text, spans), or the server's error for the whole batch.
    TranslatedMany { peer: PeerId, ids: Vec<i32>, to: String, result: Result<Vec<(i32, String, Vec<Span>)>, String> },
    /// Translations of rich messages (`messages.translateRichMessage`).
    TranslatedRich { peer: PeerId, ids: Vec<i32>, to: String, result: Result<Vec<(i32, IvPage)>, String> },
    /// The message to jump to for a calendar date (`None`: the chat is empty).
    DateFound { peer: PeerId, id: Option<i32> },
    /// Calendar periods with photos and videos: (start of the day, how many).
    MediaDays { peer: PeerId, days: Vec<(i32, i32)> },
    /// Ads for the end of a channel's history (empty: none).
    /// `between`: posts between two ads, when the channel shows more than one.
    Sponsored { peer: PeerId, ads: Vec<Sponsored>, between: Option<i32> },
    SponsoredReport { peer: PeerId, random_id: Vec<u8>, result: SponsoredReport },
    /// Default notification settings of a category (at start and when changed anywhere).
    NotifyDefault { scope: NotifyScope, state: NotifyState },
    NotifyExceptions { scope: NotifyScope, list: Vec<NotifyException> },
    /// Chats with a sound of their own or silent notifications, from a dialog load.
    ChatSounds(Vec<(PeerId, NotifyState)>),
    Ringtones(Vec<Ringtone>),
    /// A proxy's check: its ping in milliseconds, or why it doesn't work.
    ProxyChecked { link: String, result: Result<u32, String> },
    /// Proxy-sponsored channel from `help.getPromoData`.
    PromoChat(Option<PromoChat>),
    /// A ringtone's file is in the cache.
    RingtoneFile { id: i64, path: PathBuf },
    RingtoneUploadFailed,
    /// The saved ringtones changed on another device.
    RingtonesChanged,
    ReactionNotify(ReactionNotify),
    /// `page: None`: the text has no link with a preview.
    WebPreview { text: String, page: Option<WebPageInfo> },
    /// A page for Instant View, or why there is none.
    InstantView { url: String, result: Result<IvPage, String> },
    Mentions { peer: PeerId, query: String, members: Vec<Mentionable> },
    /// Frequent guest AI bots from `contacts.getTopPeers(bots_guestchat)`.
    GuestBots(Vec<Mentionable>),
    /// Guest AI bots matching `query` from `contacts.search`.
    GuestBotsFound { query: String, bots: Vec<Mentionable> },
    BotCommands { peer: PeerId, commands: Vec<BotCmd> },
    ChatDetails { peer: PeerId, details: ChatDetails },
    /// The profile photo of `peer` is a video, now on disk.
    AvatarVideo { peer: PeerId, path: PathBuf },
    Members { peer: PeerId, query: String, admins: bool, list: Vec<Member> },
    Invite { peer: PeerId, link: String },
    Shared { peer: PeerId, kind: SharedKind, msgs: Vec<Msg>, older: bool },
    Notify { peer: PeerId, state: NotifyState },
    /// The chat is gone from the list: we left or deleted it.
    ChatRemoved(PeerId),
    HistoryCleared(PeerId),
    Profile(Profile),
    /// Answer to `Cmd::CheckChannelUsername`.
    ChannelUsernameCheck { peer: PeerId, name: String, state: UsernameState },
    /// Answer to `Cmd::CheckUsername` for `name`.
    UsernameCheck { name: String, state: UsernameState },
    /// Queue from the previous run (from the cache).
    Outbox(Vec<Queued>),
    /// Queued message sent: the real one has already arrived as `NewMsg`.
    QueueSent { key: i64, peer: PeerId },
    /// Not sent; `retry` means a network error worth another attempt.
    QueueFailed { key: i64, error: String, retry: bool },
    Contacts(Vec<ChatInfo>),
    ContactResults { query: String, chats: Vec<ChatInfo> },
    /// A freshly created group or channel: add it to the list and open it.
    ChatCreated(ChatInfo),
    AdminLog { peer: PeerId, entries: Vec<AdminLogEntry>, older: bool },
    Stats { peer: PeerId, stats: Result<Box<ChannelStats>, String> },
    StatsGraph { peer: PeerId, msg: Option<i32>, index: usize, graph: GraphState },
    StatsZoom { peer: PeerId, msg: Option<i32>, index: usize, graph: GraphState },
    MessageStats { peer: PeerId, msg: i32, story: bool, stats: Result<Box<MessageStats>, String> },
    MoreForwards { peer: PeerId, msg: i32, story: bool, forwards: Vec<PublicForward>, next: String },
    DiscussionGroups { peer: PeerId, groups: Vec<ChatInfo> },
    Participants { peer: PeerId, list: PartList, items: Vec<Participant> },
    /// An admin, restriction or ban changed: lists showing members should reload.
    ParticipantsChanged(PeerId),
    InviteLinks { peer: PeerId, links: Vec<InviteLink> },
    JoinRequests { peer: PeerId, list: Vec<JoinRequest> },
    /// A shared folder box to show.
    Chatlist(Chatlist),
    /// A folder's freshly exported share link (`t.me/addlist/…`).
    FolderInvite(String),
    BoostStatus { peer: PeerId, status: BoostStatus },
    /// Our boost slots; empty without Premium.
    MyBoosts(Vec<BoostSlot>),
    /// Our boost went to `peer`.
    Boosted(PeerId),
    BoostFailed { peer: PeerId, error: String },
    Boosters { peer: PeerId, count: i32, list: Vec<Booster>, next: String, append: bool },
    /// The chat of a boost link: open its boost box.
    BoostLink(ChatInfo),
    /// Where an ownership transfer of `peer` to `user` stands.
    Transfer { peer: PeerId, user: PeerId, step: TransferStep },
}

/// The General forum topic.
pub const GENERAL_TOPIC: i32 = 1;

/// Topic icon colors that Telegram accepts.
pub const TOPIC_COLORS: [u32; 6] = [0x6FB9F0, 0xFFD67E, 0xCB86DB, 0x8EEE98, 0xFF93B2, 0xFB6F5F];

pub struct Handle {
    pub tx: tmpsc::UnboundedSender<Cmd>,
    pub rx: mpsc::Receiver<Ev>,
    /// Closed when the backend thread has finished (cache written).
    pub done: mpsc::Receiver<()>,
}

pub use crate::platform::data_dir;

/// Returns (api_id, api_hash): environment variables, then the user's own saved keys,
/// then the keys built into a release (see `build.rs`).
pub fn saved_credentials() -> Option<(i32, String)> {
    if let (Ok(id), Ok(hash)) = (std::env::var("TG_API_ID"), std::env::var("TG_API_HASH")) {
        return Some((id.trim().parse().ok()?, hash.trim().to_owned()));
    }
    let saved = || {
        let text = std::fs::read_to_string(data_dir().join("credentials")).ok()?;
        let mut lines = text.lines();
        let id = lines.next()?.trim().parse().ok()?;
        let hash = lines.next()?.trim().to_owned();
        Some((id, hash))
    };
    saved().or_else(builtin_credentials)
}

mod builtin {
    include!(concat!(env!("OUT_DIR"), "/api_keys.rs"));
}

/// Keys from the release build, unmasked only here and only in memory.
fn builtin_credentials() -> Option<(i32, String)> {
    let (id, hash, mask) = builtin::API?;
    let m = u32::from_le_bytes(mask.get(..4)?.try_into().ok()?);
    let hash: String = hash.iter().zip(&mask[4..]).map(|(b, k)| char::from(b ^ k)).collect();
    Some(((id ^ m) as i32, hash))
}

/// The keys are the ones built into the release: never shown in the form or written to disk.
pub fn is_builtin(api_id: i32, api_hash: &str) -> bool {
    builtin_credentials().is_some_and(|(id, hash)| id == api_id && hash == api_hash)
}

fn save_credentials(api_id: i32, api_hash: &str) {
    let dir = data_dir();
    if is_builtin(api_id, api_hash) {
        // Older versions saved them in plain text.
        let _ = std::fs::remove_file(dir.join("credentials"));
        return;
    }
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("credentials");
    let _ = std::fs::write(&path, format!("{api_id}\n{api_hash}\n"));
    make_private(&dir);
    make_private(&path);
}

/// Owner only: the session key gives full access to the account.
/// On Unix, mode 0600 (directory 0700); on Windows the user profile is already private.
pub fn make_private(path: &std::path::Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if path.is_dir() { 0o700 } else { 0o600 };
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode));
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// Starts the backend for the session in file `session`.
pub fn spawn(ctx: eframe::egui::Context, session: PathBuf) -> Handle {
    let (cmd_tx, cmd_rx) = tmpsc::unbounded_channel();
    let (ev_tx, ev_rx) = mpsc::channel();
    let back = cmd_tx.clone();
    let (done_tx, done) = mpsc::channel::<()>();
    std::thread::Builder::new()
        .name("telegram".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .expect("tokio runtime");
            rt.block_on(Worker::new(ctx, ev_tx, back, session).run(cmd_rx));
            // Background tasks (updates, downloads) stop together with the runtime.
            rt.shutdown_background();
            drop(done_tx);
        })
        .expect("spawn backend thread");
    Handle { tx: cmd_tx, rx: ev_rx, done }
}

#[derive(Clone)]
struct Emitter {
    ctx: eframe::egui::Context,
    tx: mpsc::Sender<Ev>,
    /// Everything sent from the network to the UI also goes into the local cache.
    cache: Option<Cache>,
}

impl Emitter {
    fn send(&self, ev: Ev) {
        if let Some(c) = &self.cache {
            c.observe(&ev);
        }
        self.replay(ev);
    }

    /// An event from the cache itself: we don't write it back to the cache.
    fn replay(&self, ev: Ev) {
        let _ = self.tx.send(ev);
        self.ctx.request_repaint();
    }
}

type Refs = Arc<Mutex<HashMap<PeerId, PeerRef>>>;
/// Chat and user names: for "… is typing" and "Forwarded from …".
type Names = Arc<Mutex<HashMap<PeerId, String>>>;

struct Worker {
    /// Session file of the current account.
    session_path: PathBuf,
    out: Emitter,
    back: tmpsc::UnboundedSender<Cmd>,
    client: Option<Client>,
    session: Option<Arc<SqliteSession>>,
    loader: Option<Loader>,
    api_id: i32,
    api_hash: String,
    login_token: Option<login::CodeToken>,
    password_token: Option<PasswordToken>,
    authorized: Arc<Notify>,
    login_update: Arc<Notify>,
    qr_task: Option<JoinHandle<()>>,
    refs: Refs,
    names: Names,
    docs: HashMap<i64, tl::types::Document>,
    /// Access hashes of the sticker sets we have listed.
    set_hashes: HashMap<i64, i64>,
    /// Bots for inline mode, by username.
    bots: HashMap<String, PeerRef>,
    /// Standard reaction `.tgs` documents keyed by VS16-stripped emoji.
    reaction_docs: HashMap<String, tl::types::Document>,
    /// Category notification defaults, to tell which chats are muted.
    notifs: notify::Notifs,
    autodl: crate::settings::AutoDownload,
    /// Cancel flag of the running account export.
    takeout: Option<Arc<std::sync::atomic::AtomicBool>>,
}

impl Worker {
    fn new(ctx: eframe::egui::Context, tx: mpsc::Sender<Ev>, back: tmpsc::UnboundedSender<Cmd>, session_path: PathBuf) -> Self {
        Self {
            session_path,
            out: Emitter { ctx, tx, cache: None },
            back,
            client: None,
            session: None,
            loader: None,
            api_id: 0,
            api_hash: String::new(),
            login_token: None,
            password_token: None,
            authorized: Arc::new(Notify::new()),
            login_update: Arc::new(Notify::new()),
            qr_task: None,
            refs: Arc::default(),
            names: Arc::default(),
            docs: HashMap::new(),
            set_hashes: HashMap::new(),
            bots: HashMap::new(),
            reaction_docs: HashMap::new(),
            notifs: Arc::default(),
            autodl: Default::default(),
            takeout: None,
        }
    }

    async fn run(mut self, mut rx: tmpsc::UnboundedReceiver<Cmd>) {
        // The cache starts here, not in `new`: it needs the tokio runtime.
        self.out.cache = Some(Cache::spawn(cache::path(&self.session_path)));
        let mut queue = VecDeque::new();
        loop {
            let cmd = match queue.pop_front() {
                Some(c) => c,
                None => match rx.recv().await {
                    Some(c) => c,
                    None => break,
                },
            };
            if matches!(cmd, Cmd::Shutdown) {
                break;
            }
            let result = if matches!(cmd, Cmd::Connect { .. }) {
                // Without network, connecting can take a long time: meanwhile chats open from the cache,
                // and the remaining commands wait their turn.
                let out = self.out.clone();
                let connect = self.handle(cmd);
                tokio::pin!(connect);
                loop {
                    tokio::select! {
                        r = &mut connect => break r,
                        Some(c) = rx.recv() => {
                            // Logout does not wait for the network: the connection is simply cancelled.
                            if matches!(c, Cmd::Shutdown) {
                                queue.push_front(c);
                                break Ok(());
                            }
                            if let (Cmd::OpenChat(peer), Some(cache)) = (&c, &out.cache) {
                                let msgs = cache.history(*peer, None, PAGE).await;
                                if !msgs.is_empty() {
                                    out.replay(Ev::History { peer: *peer, msgs, older: false });
                                }
                            }
                            queue.push_back(c);
                        }
                    }
                }
            } else {
                self.handle(cmd).await
            };
            if let Err(e) = result {
                self.out.send(Ev::Error(e));
            }
        }
        self.stop_qr();
        // Otherwise the runtime would stop in the middle of a write.
        if let Some(c) = &self.out.cache {
            c.flush().await;
        }
    }

    fn client(&self) -> Result<Client, String> {
        self.client.clone().ok_or_else(|| l!("Немає з'єднання", "No connection").to_owned())
    }

    /// A public chat or user by username, remembered for later requests.
    async fn resolve_peer(&self, name: &str) -> Result<Peer, String> {
        let client = self.client()?;
        let name = name.trim_start_matches('@');
        let peer = client
            .resolve_username(name)
            .await
            .map_err(|e| lf!("@{name}: {e}", "@{name}: {e}"))?
            .ok_or_else(|| lf!("@{name} не знайдено", "@{name} not found"))?;
        let r = peer.to_ref().await.ok().flatten().ok_or_else(|| lf!("@{name}: немає доступу", "@{name}: no access"))?;
        self.refs.lock().unwrap().insert(peer.id(), r);
        self.names.lock().unwrap().insert(peer.id(), peer_title(&peer));
        if let Some(loader) = &self.loader {
            loader.avatar(&peer);
        }
        Ok(peer)
    }

    async fn resolve(&self, name: &str) -> Result<PeerId, String> {
        Ok(self.resolve_peer(name).await?.id())
    }

    fn peer_ref(&self, peer: PeerId) -> Result<PeerRef, String> {
        self.refs
            .lock()
            .unwrap()
            .get(&peer)
            .copied()
            .ok_or_else(|| l!("Невідомий чат", "Unknown chat").to_owned())
    }

    fn stop_qr(&mut self) {
        if let Some(t) = self.qr_task.take() {
            t.abort();
        }
    }

    async fn handle(&mut self, cmd: Cmd) -> Result<(), String> {
        match cmd {
            cmd @ Cmd::ExportChat { .. } => self.export_cmd(cmd).await,
            cmd @ (Cmd::StartTakeout(_) | Cmd::CancelTakeout) => self.takeout_cmd(cmd).await,
            cmd @ (Cmd::CheckHistoryImport(_) | Cmd::CheckHistoryImportPeer(_) | Cmd::StartHistoryImport { .. }) => self.history_import_cmd(cmd).await,
            cmd @ (Cmd::StoreQueued(..) | Cmd::DropQueued(..)) => self.queue_cmd(cmd).await,
            cmd @ (Cmd::LoadPrivacy | Cmd::SetPrivacy { .. }) => self.privacy_rules_cmd(cmd).await,
            cmd @ (Cmd::SearchPublic(..) | Cmd::ResolveUsername(..)) => self.search_cmd(cmd).await,
            cmd @ (Cmd::SearchChannels(..) | Cmd::SearchApps(..) | Cmd::CheckPostsFlood(..) | Cmd::SearchPosts(..)) => self.search_tabs_cmd(cmd).await,
            cmd @ Cmd::StreamMedia { .. } => self.stream_cmd(cmd).await,
            cmd @ (Cmd::LoadFullPhoto { .. } | Cmd::LoadPhoto { .. } | Cmd::SetAutoDownload(_) | Cmd::Download { .. } | Cmd::LoadMedia { .. } | Cmd::MarkListened { .. } | Cmd::LoadStickerThumbs(..)) => self.media_cmd(cmd).await,
            cmd @ (Cmd::OpenChat(..) | Cmd::OpenAt { .. } | Cmd::LoadOlder { .. } | Cmd::Typing(..)) => self.history_cmd(cmd).await,
            cmd @ (Cmd::SetMuted { .. } | Cmd::SetArchived { .. } | Cmd::SetPinned { .. } | Cmd::ReorderPinned { .. } | Cmd::MarkRead(..) | Cmd::MarkUnread(..) | Cmd::SaveDraft { .. } | Cmd::Join(..)) => self.dialogs_cmd(cmd).await,
            cmd @ (Cmd::Reschedule { .. } | Cmd::SendScheduledNow { .. } | Cmd::DeleteScheduled { .. }) => self.scheduled_cmd(cmd).await,
            cmd @ (Cmd::LoadDefaultTtl | Cmd::SetDefaultTtl(_) | Cmd::SetHistoryTtl { .. }) => self.autodelete_cmd(cmd).await,
            cmd @ (Cmd::LoadWallPapers | Cmd::LoadChatThemes | Cmd::LoadChatWallPaper(_) | Cmd::DownloadWallPaper(_) | Cmd::SetChatWallPaper { .. } | Cmd::UploadChatWallPaper { .. } | Cmd::SetChatTheme { .. }) => self.wallpapers_cmd(cmd).await,
            cmd @ (Cmd::LoadAccountTtl | Cmd::SetAccountTtl(_)) => self.self_destruct_cmd(cmd).await,
            cmd @ (Cmd::LoadCountries(_) | Cmd::SendChangePhoneCode(_) | Cmd::ChangePhone { .. } | Cmd::DeleteAccount { .. }) => self.account_actions_cmd(cmd).await,
            cmd @ Cmd::SendDice { .. } => self.dice_cmd(cmd).await,
            cmd @ (Cmd::SendLocation { .. } | Cmd::SendContact { .. }) => self.share_cmd(cmd).await,
            cmd @ (Cmd::LoadCacheUsage | Cmd::ClearCache(_) | Cmd::TrimCache(_)) => self.storage_cmd(cmd).await,
            cmd @ (Cmd::LoadStars { .. } | Cmd::LoadConnectedAffiliates | Cmd::RevokeAffiliate { .. }) => self.stars_cmd(cmd).await,
            Cmd::Business(cmd) => self.business_cmd(cmd).await,
            Cmd::Paid(cmd) => self.paid_cmd(cmd).await,
            cmd @ (Cmd::LoadWebsites | Cmd::LogoutWebsite(_) | Cmd::LogoutAllWebsites) => self.websites_cmd(cmd).await,
            cmd @ (Cmd::LoadLoginSecurity | Cmd::ChangeLoginEmail(_) | Cmd::VerifyLoginEmail(_) | Cmd::DeletePasskey(_)) => self.login_security_cmd(cmd).await,
            cmd @ (Cmd::LoadCalls { .. } | Cmd::DeleteCalls { .. }) => self.calls_cmd(cmd).await,
            cmd @ (Cmd::LoadBoosts(_) | Cmd::ApplyBoost { .. } | Cmd::LoadBoosters { .. } | Cmd::OpenBoostLink(_)) => self.boosts_cmd(cmd).await,
            cmd @ Cmd::TransferOwnership { .. } => self.transfer_cmd(cmd).await,
            cmd @ (Cmd::LoadLanguages | Cmd::LoadLangPack { .. }) => self.langpack_cmd(cmd).await,
            cmd @ (Cmd::LoadStats { .. } | Cmd::LoadStatsGraph { .. } | Cmd::LoadStatsZoom { .. } | Cmd::LoadMessageStats { .. } | Cmd::LoadMoreForwards { .. }) => self.stats_cmd(cmd).await,
            cmd @ (Cmd::LoadAdminLog { .. } | Cmd::SetSignatures { .. } | Cmd::LoadDiscussionGroups(_) | Cmd::SetDiscussionGroup { .. }) => self.admin_cmd(cmd).await,
            cmd @ (Cmd::LoadParticipants { .. } | Cmd::EditAdmin { .. } | Cmd::RestrictMember { .. } | Cmd::BanMember { .. } | Cmd::UnbanMember { .. }) => self.manage_cmd(cmd).await,
            cmd @ (Cmd::LoadInviteLinks(_) | Cmd::SaveInviteLink { .. } | Cmd::RevokeInviteLink { .. } | Cmd::DeleteInviteLink { .. } | Cmd::DeleteRevokedInvites(_) | Cmd::LoadJoinRequests(_) | Cmd::AnswerJoinRequest { .. }) => self.invites_cmd(cmd).await,
            cmd @ (Cmd::CheckChatlist(_) | Cmd::CheckChatlistUpdates(_) | Cmd::AskLeaveChatlist(_) | Cmd::ApplyChatlist { .. } | Cmd::ShareFolder(_)) => self.chatlists_cmd(cmd).await,
            cmd @ (Cmd::EditMedia { .. } | Cmd::PhotoForEdit { .. }) => self.edit_media_cmd(cmd).await,
            cmd @ (Cmd::Send { .. } | Cmd::SendSticker { .. } | Cmd::Forward { .. } | Cmd::Edit { .. } | Cmd::Delete { .. } | Cmd::React { .. } | Cmd::Vote { .. }) => self.send_cmd(cmd).await,
            cmd @ (Cmd::RequestCode(..) | Cmd::SubmitCode(..) | Cmd::SetUpLoginEmail(..) | Cmd::ResetLoginEmail | Cmd::SubmitPassword(..) | Cmd::QrLogin | Cmd::QrPassword(..) | Cmd::QrSuccess(..) | Cmd::Logout) => self.login_cmd(cmd).await,
            cmd @ (Cmd::LoadSessions | Cmd::TerminateSession(..) | Cmd::TerminateOtherSessions) => self.sessions_cmd(cmd).await,
            cmd @ (Cmd::SaveFolder(..) | Cmd::DeleteFolder(..) | Cmd::ReorderFolders(..) | Cmd::SetFolderTags(_) | Cmd::LoadSuggestedFolders) => self.folders_cmd(cmd).await,
            cmd @ (Cmd::InlineQuery { .. } | Cmd::SendInline { .. } | Cmd::PressButton { .. } | Cmd::PlayGame { .. }) => self.inline_cmd(cmd).await,
            cmd @ Cmd::OpenComments { .. } => self.comments_cmd(cmd).await,
            cmd @ (Cmd::LoadTopics(..) | Cmd::OpenTopic { .. } | Cmd::CreateTopic { .. } | Cmd::EditTopic { .. } | Cmd::ReadTopic { .. }) => self.topics_cmd(cmd).await,
            Cmd::Connect { api_id, api_hash } => self.connect(api_id, api_hash).await,
            // Handled in `run` before reaching this point.
            Cmd::Shutdown => Ok(()),
            Cmd::CancelQr => {
                self.stop_qr();
                Ok(())
            }
            Cmd::ReloadDialogs => self.load_dialogs().await,
            Cmd::CacheDialogs(chats) => {
                self.cache_dialogs(chats);
                Ok(())
            }
            cmd @ (Cmd::LoadStickers | Cmd::OpenStickerSet(_) | Cmd::InstallStickerSet { .. } | Cmd::SearchStickerSets(_) | Cmd::ReorderStickerSets(_) | Cmd::FaveSticker { .. } | Cmd::LoadSavedGifs | Cmd::SaveGif { .. }) => {
                self.stickers_cmd(cmd).await
            }
            cmd @ Cmd::OwnStickers(_) => self.own_stickers_cmd(cmd).await,
            Cmd::LoadScheduled(peer) => self.load_scheduled(peer).await,
            Cmd::Search { peer, query, kind, from } => self.search(peer, query, kind, from).await,
            cmd @ (Cmd::LoadPinned(_) | Cmd::PinMessage { .. } | Cmd::UnpinAll(_) | Cmd::LoadUnreadMarks { .. } | Cmd::ReadMarks { .. } | Cmd::LoadReadBy { .. } | Cmd::JumpToDate { .. } | Cmd::LoadMediaDays { .. }) => {
                self.chat_view_cmd(cmd).await
            }
            Cmd::Translate { peer, id, to } => self.translate(peer, id, to),
            cmd @ (Cmd::Transcribe { .. } | Cmd::RateTranscript { .. } | Cmd::Summarize { .. }) => self.aitext_cmd(cmd).await,
            cmd @ (Cmd::Dictate(_) | Cmd::LoadDictationLangs(_)) => self.dictation_cmd(cmd).await,
            cmd @ (Cmd::AiCompose { .. } | Cmd::LoadAiTones | Cmd::AiCreateTone { .. } | Cmd::AiUpdateTone { .. } | Cmd::AiDeleteTone(_) | Cmd::AiSaveTone { .. }) => self.aicompose_cmd(cmd).await,
            cmd @ Cmd::GiveawayInfo { .. } => self.giveaways_cmd(cmd).await,
            cmd @ (Cmd::GiftCodeCheck(_) | Cmd::GiftCodeApply(_)) => self.giftcodes_cmd(cmd).await,
            cmd @ Cmd::GameScores { .. } => self.games_cmd(cmd).await,
            cmd @ (Cmd::PressEphemeral { .. } | Cmd::LoadWelcomeMessages(_) | Cmd::DismissWelcomeMessage { .. } | Cmd::DismissWelcomeMessages(_) | Cmd::ForwardEphemeral { .. }) => self.ephemeral_cmd(cmd).await,
            cmd @ (Cmd::LoadCommunities
            | Cmd::LoadCommunityChats { .. }
            | Cmd::LoadCommunityRequests { .. }
            | Cmd::HandleCommunityRequest { .. }
            | Cmd::HandleAllCommunityRequests { .. }
            | Cmd::SetCommunityBan { .. }
            | Cmd::LoadCommunityJoinedChats { .. }
            | Cmd::ToggleCommunityCollapsed { .. }
            | Cmd::SetCommunityPinned { .. }
            | Cmd::SetCommunityMuted { .. }
            | Cmd::LoadCommunityCandidates
            | Cmd::FindCommunityCandidate(_)
            | Cmd::CreateCommunity { .. }
            | Cmd::SetCommunityLink { .. }) => self.communities_cmd(cmd).await,
            cmd @ Cmd::SetMemberTag { .. } => self.member_tags_cmd(cmd).await,
            cmd @ (Cmd::LoadFactChecks { .. } | Cmd::LoadFactCheckRights | Cmd::EditFactCheck { .. }) => self.factcheck_cmd(cmd).await,
            cmd @ (Cmd::WidgetQuery { .. } | Cmd::WidgetPublicData { .. }) => self.widgets_cmd(cmd).await,
            cmd @ (Cmd::LoadTranslationOffer(_) | Cmd::TranslateMany { .. } | Cmd::TranslateRich { .. } | Cmd::TogglePeerTranslations { .. }) => self.translate_cmd(cmd).await,
            cmd @ (Cmd::SendPoll { .. } | Cmd::PollVotes { .. } | Cmd::AddPollAnswer { .. } | Cmd::StopPoll { .. }) => self.polls_cmd(cmd).await,
            cmd @ (Cmd::SendTodo { .. } | Cmd::ToggleTodo { .. } | Cmd::AppendTodo { .. }) => self.todo_cmd(cmd).await,
            Cmd::ReloadImages(keys) => {
                if let Some(l) = &self.loader {
                    l.reload(keys);
                }
                Ok(())
            }
            cmd @ (Cmd::LoadStories | Cmd::LoadPeerStories(_) | Cmd::ReadStories { .. } | Cmd::LoadStoryVideo { .. } | Cmd::ReactStory { .. } | Cmd::ReplyStory { .. } | Cmd::StoryStealth) => self.stories_cmd(cmd).await,
            cmd @ (Cmd::LoadProfileStories { .. } | Cmd::LoadStoryAlbums(_) | Cmd::LoadStoryViewers { .. }) => self.profile_stories_cmd(cmd).await,
            cmd @ (Cmd::LoadStoryTargets | Cmd::CanPostStory(_) | Cmd::PostStory(_) | Cmd::EditStory { .. } | Cmd::DeleteStory { .. } | Cmd::CancelStoryUpload(_)) => self.story_post_cmd(cmd).await,
            cmd @ (Cmd::LoadSavedDialogs | Cmd::LoadSavedHistory { .. } | Cmd::LoadSavedTags | Cmd::LoadSavedTagged { .. } | Cmd::RenameSavedTag { .. }) => self.saved_cmd(cmd).await,
            cmd @ Cmd::LoadGifts(_) => self.gifts_cmd(cmd).await,
            cmd @ Cmd::Report { .. } => self.report_cmd(cmd).await,
            cmd @ Cmd::LoadEmojiKeywords(_) => self.emoji_keywords_cmd(cmd).await,
            cmd @ (Cmd::LoadCustomEmoji(_) | Cmd::LoadAvailableReactions | Cmd::LoadReactionAnim(_) | Cmd::LoadEmojiSets | Cmd::LoadEmojiSet(_) | Cmd::LoadFeaturedEmoji) => self.custom_emoji_cmd(cmd).await,
            Cmd::LoadEffects => self.effects_cmd().await,
            cmd @ (Cmd::LoadPeerColors | Cmd::LoadEmojiStatuses | Cmd::LoadBackgroundEmojis | Cmd::SetNameColor { .. } | Cmd::SetEmojiStatus { .. }) => self.namecolor_cmd(cmd).await,
            Cmd::LoadSimilarChannels(peer) => self.load_similar(peer).await,
            cmd @ (Cmd::LoadBotPreviews { .. } | Cmd::BotPreviewVideo { .. } | Cmd::BotPreviewAdd { .. } | Cmd::BotPreviewDelete { .. } | Cmd::BotPreviewMove { .. }) => self.bot_previews_cmd(cmd).await,
            cmd @ (Cmd::LoadMusic(_) | Cmd::LoadSavedMusic(_) | Cmd::LoadSavedTrack { .. } | Cmd::LoadSavedMusicIds | Cmd::SaveMusic { .. } | Cmd::ReportMusicListen { .. }) => self.music_cmd(cmd).await,
            cmd @ (Cmd::LoadSendAs(_) | Cmd::SaveSendAs { .. }) => self.send_as_cmd(cmd).await,
            cmd @ (Cmd::OpenBotStart { .. } | Cmd::StartBot { .. }) => self.bot_start_cmd(cmd).await,
            cmd @ (Cmd::SetBirthday(_) | Cmd::LoadBirthdays) => self.birthdays_cmd(cmd).await,
            cmd @ (Cmd::EditChat { .. } | Cmd::SetChatPhoto { .. } | Cmd::SetChatRights { .. } | Cmd::SetSlowMode { .. } | Cmd::SetChatReactions { .. } | Cmd::SetMembersHidden { .. } | Cmd::SetAntiSpam { .. } | Cmd::SetAutotranslation { .. } | Cmd::SetRestrictSponsored { .. }) => self.chat_edit_cmd(cmd).await,
            cmd @ (Cmd::LoadGlobalPrivacy | Cmd::SetGlobalPrivacy(_) | Cmd::LoadContentSettings | Cmd::SetSensitive(_)) => self.global_privacy_cmd(cmd).await,
            cmd @ (Cmd::LoadPassword | Cmd::CheckPassword(_) | Cmd::UpdatePassword { .. } | Cmd::ConfirmPasswordEmail(_) | Cmd::ResendPasswordEmail | Cmd::CancelPasswordEmail) => self.password_cmd(cmd).await,
            cmd @ (Cmd::OpenWebApp { .. } | Cmd::OpenWebAppLink { .. } | Cmd::ProlongWebApp { .. } | Cmd::WebAppData { .. } | Cmd::WebAppMethod { .. } | Cmd::BotWriteAccess { .. } | Cmd::SharePhone { .. }) => self.webapp_cmd(cmd).await,
            cmd @ (Cmd::LoadAttachBots { .. } | Cmd::OpenAttachLink { .. } | Cmd::ToggleAttachBot { .. }) => self.attach_bots_cmd(cmd).await,
            cmd @ (Cmd::LoadUrlAuthDomains | Cmd::RequestUrlAuth { .. } | Cmd::AcceptUrlAuth { .. } | Cmd::DeclineUrlAuth { .. }) => self.url_auth_cmd(cmd).await,
            cmd @ (Cmd::AddContact { .. } | Cmd::DeleteContact(_) | Cmd::Block { .. } | Cmd::LoadBlocked) => self.contacts_cmd(cmd).await,
            cmd @ (Cmd::SetNotifyDefault { .. } | Cmd::LoadNotifyExceptions(_) | Cmd::ResetNotify(_)) => self.notify_cmd(cmd).await,
            cmd @ (Cmd::SetProxy(_) | Cmd::CheckProxy(_) | Cmd::LoadPromo) => self.proxy_cmd(cmd).await,
            cmd @ (Cmd::LoadRingtones | Cmd::UploadRingtone(_) | Cmd::DeleteRingtone(_) | Cmd::LoadReactionNotify | Cmd::SetReactionNotify(_)) => self.sounds_cmd(cmd).await,
            cmd @ (Cmd::LoadSponsored(_) | Cmd::ViewSponsored(_) | Cmd::ClickSponsored(_) | Cmd::ReportSponsored { .. } | Cmd::SetAdsEnabled(_)) => self.sponsored_cmd(cmd).await,
            Cmd::WebPreview(text) => self.web_preview(text),
            cmd @ (Cmd::InstantView { .. } | Cmd::RichMessage { .. }) => self.instant_view_cmd(cmd).await,
            cmd @ Cmd::RichFile { .. } => self.rich_message_cmd(cmd).await,
            Cmd::LoadMentions { peer, query } => self.load_members(peer, query),
            Cmd::LoadGuestBots => self.load_guest_bots(),
            Cmd::SearchGuestBots(query) => self.search_guest_bots(query),
            Cmd::LoadBotCommands(peer) => self.load_bot_commands(peer),
            Cmd::LoadChatInfo(_)
            | Cmd::LoadMembers { .. }
            | Cmd::ExportInvite(_)
            | Cmd::LoadShared { .. }
            | Cmd::SetNotify { .. }
            | Cmd::LeaveChat(_)
            | Cmd::ClearHistory { .. }
            | Cmd::DeleteChat { .. } => self.chat_info_cmd(cmd).await,
            Cmd::LoadProfile => self.load_profile().await,
            Cmd::SaveProfile { first, last, bio } => self.save_profile(first, last, bio).await,
            Cmd::CheckUsername(name) => self.check_username(name),
            Cmd::SetUsername(name) => self.set_username(name).await,
            Cmd::ToggleUsername { name, active } => self.toggle_username(name, active).await,
            Cmd::ReorderUsernames(order) => self.reorder_usernames(order).await,
            Cmd::SetProfilePhoto(path) => self.set_profile_photo(path),
            Cmd::SendQueued(q) => self.send_queued(q).await,
            Cmd::LoadContacts => self.load_contacts().await,
            Cmd::SearchContacts(query) => self.search_contacts(query).await,
            cmd @ (Cmd::CreateGroup { .. } | Cmd::CreateChannel { .. } | Cmd::CheckChannelUsername { .. } | Cmd::SetChannelUsername { .. } | Cmd::InviteToChannel { .. }) => self.new_chat_cmd(cmd).await,
        }
    }

    async fn connect(&mut self, api_id: i32, api_hash: String) -> Result<(), String> {
        if let Some(dir) = self.session_path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let session = Arc::new(
            SqliteSession::open(&self.session_path)
                .await
                .map_err(|e| lf!("Сесія: {e}", "Session: {e}"))?,
        );
        make_private(&self.session_path);
        if let Some(dir) = self.session_path.parent() {
            make_private(dir);
        }
        // Chats from the previous run, right away, while connecting (or with no connection at all).
        if let Some(c) = &self.out.cache {
            let start = c.start().await;
            if !start.chats.is_empty() {
                self.refs.lock().unwrap().extend(start.refs.iter().map(|r| (r.id, *r)));
                self.out.replay(Ev::LoggedIn(start.me));
                self.out.replay(Ev::Dialogs(start.chats));
            }
            let queued = c.outbox().await;
            prune_outbox(&self.session_path, &queued);
            if !queued.is_empty() {
                self.out.replay(Ev::Outbox(queued));
            }
        }
        let params = grammers_client::sender::ConnectionParams {
            proxy_url: proxy::connection_url(&session).await,
            // Otherwise Active Sessions shows the grammers version as ours.
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
            ..Default::default()
        };
        let SenderPool { runner, updates, handle } = SenderPool::with_configuration(Arc::clone(&session), api_id, params);
        let client = Client::new(handle);
        tokio::spawn(runner.run());

        self.authorized = Arc::new(Notify::new());
        self.login_update = Arc::new(Notify::new());
        let loader = Loader {
            client: client.clone(),
            out: self.out.clone(),
            limit: Arc::new(Semaphore::new(6)),
            requested: Arc::default(),
            files: Arc::default(),
        };
        // Defaults are per account: fetch them again for this connection.
        self.notifs = Arc::default();
        tokio::spawn(update_loop(
            client.clone(),
            updates,
            self.authorized.clone(),
            self.login_update.clone(),
            self.out.clone(),
            self.refs.clone(),
            self.names.clone(),
            self.notifs.clone(),
            loader.clone(),
        ));

        let authorized = client
            .is_authorized()
            .await
            .map_err(|e| lf!("Не вдалося підключитися: {e}", "Could not connect: {e}"))?;
        save_credentials(api_id, &api_hash);
        self.api_id = api_id;
        self.api_hash = api_hash;
        self.client = Some(client);
        self.session = Some(session);
        self.loader = Some(loader);
        // The cache limit from the settings, once per connection, off the async threads.
        let limit = crate::settings::Settings::load().cache_limit_gb;
        if limit > 0 {
            tokio::task::spawn_blocking(move || storage::trim(u64::from(limit) << 30));
        }
        if authorized {
            self.after_login().await
        } else {
            // The session was revoked: the cache belonged to it.
            if let Some(c) = &self.out.cache {
                c.clear();
            }
            self.out.send(Ev::NeedPhone);
            Ok(())
        }
    }

    /// The same thing grammers does after a regular login: caches itself and the update state.
    async fn complete_login(&self, auth: tl::types::auth::Authorization) -> Result<(), String> {
        let client = self.client()?;
        let session = self.session.clone().ok_or(l!("Немає сесії", "No session"))?;
        let state = client.invoke(&tl::functions::updates::GetState {}).await.ok();
        let user = User::from_raw(&client, auth.user);
        if let Ok(Some(r)) = user.to_ref().await {
            session
                .cache_peer(PeerInfo::User {
                    id: user.id().bare_id_unchecked(),
                    auth: Some(r.auth),
                    bot: Some(user.is_bot()),
                    is_self: Some(true),
                })
                .await
                .map_err(|e| e.to_string())?;
        }
        if let Some(tl::enums::updates::State::State(s)) = state {
            session
                .set_update_state(UpdateState::All(UpdatesState {
                    pts: s.pts,
                    qts: s.qts,
                    date: s.date,
                    seq: s.seq,
                    channels: Vec::new(),
                }))
                .await
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    async fn after_login(&mut self) -> Result<(), String> {
        self.stop_qr();
        let client = self.client()?;
        self.authorized.notify_one();
        let name = client.get_me().await.map(|u| u.full_name()).unwrap_or_default();
        if let Some(c) = &self.out.cache {
            c.me(name.clone());
        }
        self.out.send(Ev::LoggedIn(name));
        self.load_dialogs().await
    }

    /// Messages sent by a request whose response does not go into the update stream.
    async fn emit_latest(&self, peer: PeerId, n: usize) {
        let (Ok(client), Ok(r)) = (self.client(), self.peer_ref(peer)) else { return };
        let mut iter = client.iter_messages(r).limit(n.max(1));
        let mut msgs = Vec::new();
        while let Ok(Some(m)) = iter.next().await {
            msgs.push(self.convert_loaded(peer, &m));
        }
        for m in msgs.into_iter().rev() {
            self.out.send(Ev::NewMsg(m));
        }
    }

    async fn load_scheduled(&self, peer: PeerId) -> Result<(), String> {
        let client = self.client()?;
        let r = self.peer_ref(peer)?;
        use tl::enums::messages::Messages as M;
        let res = client
            .invoke(&tl::functions::messages::GetScheduledHistory { peer: r.into(), hash: 0 })
            .await
            .map_err(|e| lf!("Заплановані: {e}", "Scheduled: {e}"))?;
        let raw = match res {
            M::Messages(m) => m.messages,
            M::Slice(m) => m.messages,
            M::ChannelMessages(m) => m.messages,
            M::NotModified(_) => Vec::new(),
        };
        let mut msgs: Vec<Msg> = raw
            .iter()
            .filter_map(|m| match m {
                tl::enums::Message::Message(m) => Some(convert_raw(peer, m)),
                _ => None,
            })
            .collect();
        msgs.sort_by_key(|m| m.ts);
        self.out.send(Ev::Scheduled { peer, msgs });
        Ok(())
    }

    async fn resolve_bot(&mut self, client: &Client, name: &str) -> Result<PeerRef, String> {
        let key = name.to_lowercase();
        if let Some(r) = self.bots.get(&key) {
            return Ok(*r);
        }
        let peer = client
            .resolve_username(name)
            .await
            .map_err(|e| format!("@{name}: {e}"))?
            .ok_or_else(|| lf!("@{name} не знайдено", "@{name} not found"))?;
        let r = peer.to_ref().await.ok().flatten().ok_or_else(|| lf!("@{name}: немає доступу", "@{name}: no access"))?;
        self.bots.insert(key, r);
        Ok(r)
    }

    fn sent(&self) -> Sent {
        Sent { out: self.out.clone(), loader: self.loader.clone(), names: self.names.clone() }
    }

    async fn load_folders(&self) -> Result<(), String> {
        let client = self.client()?;
        let tl::enums::messages::DialogFilters::Filters(res) = client
            .invoke(&tl::functions::messages::GetDialogFilters {})
            .await
            .map_err(|e| lf!("Папки: {e}", "Folders: {e}"))?;
        self.out.send(Ev::FolderTags(res.tags_enabled));
        let folders = res.filters.iter().filter_map(folders::folder_from).collect();
        self.out.send(Ev::Folders(folders));
        Ok(())
    }

    async fn load_dialogs(&mut self) -> Result<(), String> {
        let client = self.client()?;
        self.load_notify_defaults().await;
        let mut iter = client.iter_dialogs();
        let mut chats = Vec::new();
        let mut peers = Vec::new();
        let mut sounds = Vec::new();
        let mut communities = CommunityDialogs::default();
        while chats.len() < DIALOG_LIMIT {
            let Some(d) = iter.next().await.map_err(|e| lf!("Чати: {e}", "Chats: {e}"))? else {
                break;
            };
            let peer = d.peer();
            self.refs.lock().unwrap().insert(peer.id(), d.peer_ref());
            if communities.add(&d) {
                peers.push(peer.clone());
                continue;
            }
            let (unread, pinned, muted, archived, unread_mark, draft, (read_out, read_in)) = match &d.raw {
                tl::enums::Dialog::Dialog(x) => {
                    let mut notifs = self.notifs.lock().unwrap();
                    notifs.remember(peer);
                    let state = notifs.resolve(peer.id(), NotifyState::from_raw(&x.notify_settings));
                    drop(notifs);
                    if state.silent || state.sound.is_some() {
                        sounds.push((peer.id(), state));
                    }
                    let muted = state.muted();
                    (x.unread_count, x.pinned, muted, x.folder_id == Some(1), x.unread_mark, draft_text(&x.draft), (x.read_outbox_max_id, x.read_inbox_max_id))
                }
                _ => (0, false, false, false, false, String::new(), (0, 0)),
            };
            let (unread_mentions, unread_reactions) = match &d.raw {
                tl::enums::Dialog::Dialog(x) => (x.unread_mentions_count, x.unread_reactions_count),
                _ => (0, 0),
            };
            self.names.lock().unwrap().insert(peer.id(), peer_title(peer));
            let (last_text, last_spans, last_time, last_ts) = match &d.last_message {
                Some(m) => {
                    let mut text = preview_text(m);
                    if m.outgoing() {
                        text = lf!("Ви: {text}", "You: {text}");
                    } else if !matches!(peer, Peer::User(_) | Peer::Channel(_))
                        && let Some(s) = m.sender()
                    {
                        text = format!("{}: {text}", short_name(s));
                    }
                    let spans = m.fmt_entities().map(|e| crate::format::from_entities(m.text(), e, 0)).unwrap_or_default();
                    let spans = crate::format::preview_spans(&text, m.text(), &spans);
                    (text, spans, short_time(m.date()), m.date().as_second())
                }
                None => (String::new(), Vec::new(), String::new(), 0),
            };
            chats.push(ChatInfo {
                id: peer.id(),
                title: peer_title(peer),
                kind: peer_kind(peer),
                last_text,
                last_spans,
                last_time,
                last_ts,
                unread,
                pinned,
                contact: matches!(peer, Peer::User(u) if u.contact()),
                muted,
                archived,
                unread_mark,
                draft,
                presence: match peer {
                    Peer::User(u) if !u.is_self() && !u.is_bot() => Presence::from_status(u.status()),
                    _ => Presence::None,
                },
                forum: matches!(peer, Peer::Group(g) if matches!(&g.raw, tl::enums::Chat::Channel(c) if c.forum)),
                joined: true,
                can_post: can_post(peer),
                read_out,
                read_in,
                unread_mentions,
                unread_reactions,
                noforwards: noforwards(peer),
                can_pin: can_pin(peer),
                restricted: chat_restriction(peer),
                emoji_status: namecolor::emoji_status(peer).filter(|_| peer_kind(peer) != ChatKind::Saved),
                emoji_until: namecolor::emoji_until(peer),
                paid_stars: paid_stars(peer),
                bot_verification_icon: bot_verification_icon(peer),
            });
            peers.push(peer.clone());
        }
        self.cache_dialogs(chats.clone());
        self.out.send(Ev::CommunityDialogs(communities));
        self.out.send(Ev::Dialogs(chats));
        self.out.send(Ev::ChatSounds(sounds));
        if let Err(e) = self.load_folders().await {
            log_error(&e);
        }
        if let Some(loader) = &self.loader {
            for p in &peers {
                loader.avatar(p);
            }
        }
        if !crate::settings::Settings::load().proxy.is_empty() {
            self.load_promo().await;
        }
        Ok(())
    }

    /// The chat list goes to the cache with access hashes: with them a chat opens even before connecting.
    fn cache_dialogs(&self, chats: Vec<ChatInfo>) {
        let Some(c) = &self.out.cache else { return };
        let refs = self.refs.lock().unwrap();
        c.dialogs(
            chats
                .into_iter()
                .map(|chat| {
                    let auth = refs.get(&chat.id).map(|r| r.auth.hash());
                    (chat, auth)
                })
                .collect(),
        );
    }

    async fn fetch_history(&self, client: &Client, r: PeerRef, before: Option<i32>) -> Result<Vec<Msg>, String> {
        let mut iter = client.iter_messages(r).limit(PAGE);
        if let Some(id) = before {
            iter = iter.offset_id(id);
        }
        let mut out = Vec::with_capacity(PAGE);
        while let Some(m) = iter.next().await.map_err(|e| lf!("Історія: {e}", "History: {e}"))? {
            out.push(self.convert_loaded(r.id, &m));
        }
        out.reverse();
        Ok(out)
    }

    /// Converts a history message, also queuing the photo, avatar and author name.
    fn convert_loaded(&self, peer: PeerId, m: &Message) -> Msg {
        if let Some(loader) = &self.loader {
            if !matches!(m.media(), Some(Media::Photo(_))) || self.autodl.kinds(chat_kind(peer, m)).photos {
                loader.message_photo(peer, m);
            }
            if let Some(s) = m.sender() {
                loader.avatar(s);
            }
        }
        remember_name(&self.names, m);
        let mut msg = convert(m, &self.names);
        msg.peer = peer;
        msg
    }

    /// An action on a chat from the list; on error reload dialogs to undo the optimistic change in the UI.
    async fn chat_action<R: tl::RemoteCall>(&mut self, req: &R, what: &str) -> Result<(), String> {
        let client = self.client()?;
        if let Err(e) = client.invoke(req).await {
            let _ = self.load_dialogs().await;
            return Err(format!("{what}: {e}"));
        }
        Ok(())
    }

    async fn search(&self, peer: Option<PeerId>, query: String, kind: Option<SharedKind>, from: Option<PeerId>) -> Result<(), String> {
        let client = self.client()?;
        let mut hits = Vec::new();
        let err = |e| lf!("Пошук: {e}", "Search: {e}");
        match peer {
            // grammers can only filter by our own messages: one member needs the raw request.
            Some(peer) if from.is_some() => {
                let r = self.peer_ref(peer)?;
                let who = self.peer_ref(from.unwrap_or(peer))?;
                let req = tl::functions::messages::Search {
                    peer: r.into(),
                    q: query.clone(),
                    from_id: Some(who.into()),
                    saved_peer_id: None,
                    saved_reaction: None,
                    top_msg_id: None,
                    // A type filter with a sender is INPUT_FILTER_INVALID; the UI never sends both.
                    filter: tl::enums::MessagesFilter::InputMessagesFilterEmpty,
                    min_date: 0,
                    max_date: 0,
                    offset_id: 0,
                    add_offset: 0,
                    limit: SEARCH_LIMIT as i32,
                    max_id: 0,
                    min_id: 0,
                    hash: 0,
                };
                let ids: Vec<i32> = match client.invoke(&req).await.map_err(err)? {
                    tl::enums::messages::Messages::Messages(m) => m.messages,
                    tl::enums::messages::Messages::Slice(m) => m.messages,
                    tl::enums::messages::Messages::ChannelMessages(m) => m.messages,
                    tl::enums::messages::Messages::NotModified(_) => Vec::new(),
                }
                .iter()
                .map(|m| m.id())
                .collect();
                if !ids.is_empty() {
                    for m in client.get_messages_by_id(r, &ids).await.map_err(err)?.into_iter().flatten() {
                        let mut msg = convert(&m, &self.names);
                        msg.peer = peer;
                        hits.push(SearchHit { chat: String::new(), kind: ChatKind::User, msg });
                    }
                }
            }
            Some(peer) => {
                let r = self.peer_ref(peer)?;
                let mut iter = client.search_messages(r).query(&query).limit(SEARCH_LIMIT);
                if let Some(k) = kind {
                    iter = iter.filter(k.filter());
                }
                while let Some(m) = iter.next().await.map_err(err)? {
                    let mut msg = convert(&m, &self.names);
                    msg.peer = peer;
                    hits.push(SearchHit { chat: String::new(), kind: ChatKind::User, msg });
                }
            }
            None => {
                let mut iter = client.search_all_messages().query(&query).limit(SEARCH_LIMIT);
                // The Media search tab: photos and videos from all chats, drawn as a grid.
                if let Some(k) = kind {
                    iter = iter.filter(k.filter());
                }
                while let Some(m) = iter.next().await.map_err(err)? {
                    if let Ok(Some(r)) = m.peer_ref().await {
                        self.refs.lock().unwrap().entry(r.id).or_insert(r);
                    }
                    if let (Some(_), Some(loader)) = (kind, &self.loader) {
                        loader.message_photo(m.peer_id(), &m);
                    }
                    let (chat, kind) = m.peer().map_or_else(|| (String::new(), ChatKind::User), |p| (peer_title(p), peer_kind(p)));
                    hits.push(SearchHit { chat, kind, msg: convert(&m, &self.names) });
                }
            }
        }
        self.out.send(Ev::SearchResults { peer, query, kind, from, hits });
        Ok(())
    }
}

/// New chat: contacts, people search, creating groups and channels.
impl Worker {
    /// Remembers access to a found user or chat and fetches its avatar.
    async fn remember(&self, peer: &Peer) -> bool {
        let Ok(Some(r)) = peer.to_ref().await else { return false };
        self.refs.lock().unwrap().insert(peer.id(), r);
        self.names.lock().unwrap().insert(peer.id(), peer_title(peer));
        if let Some(loader) = &self.loader {
            loader.avatar(peer);
        }
        true
    }

    async fn load_contacts(&self) -> Result<(), String> {
        let client = self.client()?;
        let res = client
            .invoke(&tl::functions::contacts::GetContacts { hash: 0 })
            .await
            .map_err(|e| lf!("Контакти: {e}", "Contacts: {e}"))?;
        let tl::enums::contacts::Contacts::Contacts(res) = res else { return Ok(()) };
        let mut list = Vec::new();
        for raw in res.users {
            let peer = Peer::User(User::from_raw(&client, raw));
            if self.remember(&peer).await {
                list.push(person(&peer));
            }
        }
        list.sort_by_key(|c| c.title.to_lowercase());
        self.out.send(Ev::Contacts(list));
        Ok(())
    }

    async fn search_contacts(&self, query: String) -> Result<(), String> {
        let client = self.client()?;
        let req = tl::functions::contacts::Search { broadcasts: false, bots: false, q: query.clone(), limit: 30 };
        let tl::enums::contacts::Found::Found(res) = client.invoke(&req).await.map_err(|e| lf!("Пошук: {e}", "Search: {e}"))?;
        // Own results (contacts, dialogs) first, then global ones, as the server orders them.
        let wanted: Vec<PeerId> = res.my_results.iter().chain(&res.results).map(PeerId::from).collect();
        let mut chats = Vec::new();
        for raw in res.users {
            let peer = Peer::User(User::from_raw(&client, raw));
            if wanted.contains(&peer.id()) && self.remember(&peer).await {
                chats.push(person(&peer));
            }
        }
        chats.sort_by_key(|c| wanted.iter().position(|p| *p == c.id));
        self.out.send(Ev::ContactResults { query, chats });
        Ok(())
    }

}

#[cfg(test)]
mod tests {
    #[test]
    fn waveform_unpacks_5bit_values() {
        // 31, 0, 31, 0 in 5-bit packing.
        let packed = [0b0001_1111, 0b0111_1100, 0b0000_0000];
        assert_eq!(&super::unpack_waveform(&packed)[..4], &[31, 0, 31, 0]);
    }

    #[test]
    fn waveform_roundtrip() {
        let levels: Vec<u8> = (0..100).map(|i| (i * 7 % 32) as u8).collect();
        assert_eq!(super::unpack_waveform(&super::pack_waveform(&levels))[..100], levels[..]);
    }
}

fn log_error(e: &str) {
    crate::errlog::record(e);
}

/// Files of messages no longer in this account's queue (sent before a crash, or the demo's): removed.
fn prune_outbox(session: &std::path::Path, queued: &[Queued]) {
    let Ok(dirs) = std::fs::read_dir(session.with_file_name("outbox")) else { return };
    // A fresh folder may belong to a message the UI is queueing right now.
    let old = |d: &std::fs::DirEntry| d.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age > Duration::from_secs(3600));
    for d in dirs.flatten() {
        let key = d.file_name().to_string_lossy().parse::<i64>().ok();
        if old(&d) && !key.is_some_and(|k| queued.iter().any(|q| q.key == k)) {
            let _ = std::fs::remove_dir_all(d.path());
        }
    }
}

pub fn human_size(bytes: usize) -> String {
    let b = bytes as f64;
    match bytes {
        0..1024 => lf!("{bytes} Б", "{bytes} B"),
        1024..1_048_576 => lf!("{:.1} КБ", "{:.1} KB", b / 1024.0),
        1_048_576..1_073_741_824 => lf!("{:.1} МБ", "{:.1} MB", b / 1_048_576.0),
        _ => lf!("{:.2} ГБ", "{:.2} GB", b / 1_073_741_824.0),
    }
}


#[cfg(test)]
mod builtin_tests {
    /// Only meaningful in a build with keys: `GLASSGRAM_API_ID=… GLASSGRAM_API_HASH=… cargo test builtin`.
    #[test]
    fn builtin_keys_round_trip() {
        if let (Some(id), Some(hash)) = (option_env!("GLASSGRAM_API_ID"), option_env!("GLASSGRAM_API_HASH")) {
            assert_eq!(super::builtin_credentials(), Some((id.trim().parse().unwrap(), hash.trim().to_owned())));
        } else {
            assert_eq!(super::builtin_credentials(), None);
        }
    }
}
