//! Telegram Business: our location and opening hours (`account.updateBusinessLocation` /
//! `updateBusinessWorkHours`), greeting and away messages, quick replies (`messages.*QuickReply*`),
//! chat links (`account.*BusinessChatLink*`) and connected bots (`account.getConnectedBots`);
//! and another user's address and hours for their profile.

use super::*;

/// One week in minutes: intervals start in `0..WEEK` (Monday 00:00 is 0) and may end in the next week.
pub const WEEK: i32 = 7 * 24 * 60;

/// Opening hours: intervals in the business's own time zone.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WorkHours {
    /// Time zone id from `help.getTimezonesList` ("Europe/Kyiv").
    pub tz: String,
    /// The server's word on it right now; used when the zone is unknown.
    pub open_now: bool,
    /// (start, end) minutes from Monday 00:00, sorted.
    pub weekly: Vec<(i32, i32)>,
}

impl WorkHours {
    fn from_raw(raw: &tl::enums::BusinessWorkHours) -> Self {
        let tl::enums::BusinessWorkHours::Hours(h) = raw;
        let mut weekly: Vec<(i32, i32)> = h.weekly_open.iter().map(|tl::enums::BusinessWeeklyOpen::Open(o)| (o.start_minute, o.end_minute)).collect();
        weekly.sort();
        Self { tz: h.timezone_id.clone(), open_now: h.open_now, weekly }
    }

    fn raw(&self) -> tl::enums::BusinessWorkHours {
        let weekly_open = self.weekly.iter().map(|&(start_minute, end_minute)| tl::types::BusinessWeeklyOpen { start_minute, end_minute }.into()).collect();
        tl::types::BusinessWorkHours { open_now: false, timezone_id: self.tz.clone(), weekly_open }.into()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Timezone {
    pub id: String,
    /// "Kyiv (UTC+2)", as the server names it.
    pub name: String,
    /// Seconds east of UTC.
    pub offset: i32,
}

/// Another user's business card for their profile and empty chat intro.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BusinessInfo {
    pub address: String,
    /// Map point `(lat, lon)` when the business pinned one.
    pub geo: Option<(f64, f64)>,
    pub hours: Option<WorkHours>,
    /// UTC offset of the hours' time zone in seconds, when the list knows it.
    pub offset: Option<i32>,
    /// Intro shown on an empty private chat before the first message.
    pub intro: Option<Intro>,
}

/// Who an automatic message goes to.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Recipients {
    pub existing: bool,
    pub new: bool,
    pub contacts: bool,
    pub non_contacts: bool,
    /// The types and users above are exceptions ("all chats except…") rather than the only ones.
    pub exclude_selected: bool,
    /// Chosen users and their names; kept as they are when saving.
    pub users: Vec<(PeerId, String)>,
}

impl Recipients {
    fn from_raw(raw: &tl::enums::BusinessRecipients, names: &HashMap<i64, String>) -> Self {
        let tl::enums::BusinessRecipients::Recipients(r) = raw;
        let users = r.users.iter().flatten().map(|id| (PeerId::user_unchecked(*id), names.get(id).cloned().unwrap_or_default())).collect();
        Self { existing: r.existing_chats, new: r.new_chats, contacts: r.contacts, non_contacts: r.non_contacts, exclude_selected: r.exclude_selected, users }
    }
}

/// All 14 permission flags of a connected business bot (`businessBotRights`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BotRights {
    pub reply: bool,
    pub read_messages: bool,
    pub delete_sent_messages: bool,
    pub delete_received_messages: bool,
    pub edit_name: bool,
    pub edit_bio: bool,
    pub edit_profile_photo: bool,
    pub edit_username: bool,
    pub view_gifts: bool,
    pub sell_gifts: bool,
    pub change_gift_settings: bool,
    pub transfer_and_upgrade_gifts: bool,
    pub transfer_stars: bool,
    pub manage_stories: bool,
}

impl BotRights {
    /// Default rights when connecting a new bot: read and reply only.
    pub fn default_connect() -> Self {
        Self { reply: true, read_messages: true, ..Default::default() }
    }

    pub(super) fn from_raw(raw: &tl::enums::BusinessBotRights) -> Self {
        let tl::enums::BusinessBotRights::Rights(r) = raw;
        Self {
            reply: r.reply,
            read_messages: r.read_messages,
            delete_sent_messages: r.delete_sent_messages,
            delete_received_messages: r.delete_received_messages,
            edit_name: r.edit_name,
            edit_bio: r.edit_bio,
            edit_profile_photo: r.edit_profile_photo,
            edit_username: r.edit_username,
            view_gifts: r.view_gifts,
            sell_gifts: r.sell_gifts,
            change_gift_settings: r.change_gift_settings,
            transfer_and_upgrade_gifts: r.transfer_and_upgrade_gifts,
            transfer_stars: r.transfer_stars,
            manage_stories: r.manage_stories,
        }
    }

    pub(super) fn to_raw(self) -> tl::enums::BusinessBotRights {
        tl::types::BusinessBotRights {
            reply: self.reply,
            read_messages: self.read_messages,
            delete_sent_messages: self.delete_sent_messages,
            delete_received_messages: self.delete_received_messages,
            edit_name: self.edit_name,
            edit_bio: self.edit_bio,
            edit_profile_photo: self.edit_profile_photo,
            edit_username: self.edit_username,
            view_gifts: self.view_gifts,
            sell_gifts: self.sell_gifts,
            change_gift_settings: self.change_gift_settings,
            transfer_and_upgrade_gifts: self.transfer_and_upgrade_gifts,
            transfer_stars: self.transfer_stars,
            manage_stories: self.manage_stories,
        }
        .into()
    }
}

/// Which chats a connected business bot can access (`businessBotRecipients`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BotRecipients {
    pub existing: bool,
    pub new: bool,
    pub contacts: bool,
    pub non_contacts: bool,
    pub exclude_selected: bool,
    pub users: Vec<(PeerId, String)>,
    pub exclude_users: Vec<(PeerId, String)>,
}

impl BotRecipients {
    pub(super) fn from_raw(raw: &tl::enums::BusinessBotRecipients, names: &HashMap<i64, String>) -> Self {
        let tl::enums::BusinessBotRecipients::Recipients(r) = raw;
        let map_users = |list: &Option<Vec<i64>>| {
            list.iter().flatten().map(|id| (PeerId::user_unchecked(*id), names.get(id).cloned().unwrap_or_default())).collect()
        };
        Self {
            existing: r.existing_chats,
            new: r.new_chats,
            contacts: r.contacts,
            non_contacts: r.non_contacts,
            exclude_selected: r.exclude_selected,
            users: map_users(&r.users),
            exclude_users: map_users(&r.exclude_users),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Greeting {
    pub shortcut: i32,
    pub recipients: Recipients,
    /// Sent again after this many days without messages (7, 14, 21 or 28).
    pub days: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AwaySchedule {
    Always,
    OutsideHours,
    /// From and to, Unix seconds.
    Custom(i32, i32),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Away {
    pub shortcut: i32,
    /// Only when we are offline.
    pub offline_only: bool,
    pub schedule: AwaySchedule,
    pub recipients: Recipients,
}

/// Sticker attached to a business intro (`businessIntro.sticker`).
#[derive(Debug, Clone, PartialEq)]
pub struct IntroSticker {
    pub id: i64,
    pub access_hash: i64,
    pub file_reference: Vec<u8>,
    pub emoji: String,
}

/// A business intro, shown to people opening our chat for the first time (`businessIntro`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Intro {
    pub title: String,
    pub description: String,
    pub sticker: Option<IntroSticker>,
}

/// Our own business settings, with the time zones to pick from.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MyBusiness {
    pub address: String,
    pub geo: Option<(f64, f64)>,
    pub hours: Option<WorkHours>,
    pub greeting: Option<Greeting>,
    pub away: Option<Away>,
    pub intro: Option<Intro>,
    pub timezones: Vec<Timezone>,
}

/// A quick reply shortcut ("/hello").
#[derive(Debug, Clone, PartialEq)]
pub struct QuickReply {
    pub id: i32,
    pub name: String,
    /// Text of its first message, for the list.
    pub top: String,
    pub count: i32,
}

/// One message of a shortcut: id, text with markup, and optional media summary.
#[derive(Debug, Clone, PartialEq)]
pub struct QuickMsg {
    pub id: i32,
    pub text: String,
    pub media: bool,
    pub media_label: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChatLink {
    /// https://t.me/m/…; the slug is its last part.
    pub link: String,
    pub title: String,
    /// The suggested first message, with markup.
    pub message: String,
    pub views: i32,
}

impl ChatLink {
    pub fn slug(&self) -> &str {
        self.link.rsplit('/').next().unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ConnectedBot {
    pub id: PeerId,
    pub name: String,
    pub username: String,
    pub rights: BotRights,
    pub recipients: BotRecipients,
}

#[derive(Debug)]
pub enum BusinessCmd {
    /// Our business settings and the time zones → `BusinessEv::Loaded`.
    Load,
    /// Empty address removes the location.
    SetLocation { address: String, geo: Option<(f64, f64)> },
    SetHours(Option<WorkHours>),
    SetGreeting(Option<Greeting>),
    SetAway(Option<Away>),
    /// Our business intro; `None` removes it (`account.updateBusinessIntro`).
    SetIntro(Option<Intro>),
    LoadQuickReplies,
    /// Messages of one shortcut → `BusinessEv::QuickMessages`.
    LoadQuickMessages(i32),
    /// Adds a text message to a shortcut by its name, creating the shortcut if there is none.
    AddQuickMessage { shortcut: String, text: String },
    /// Uploads a file/photo and attaches it to a shortcut with an optional caption.
    AddQuickMedia { shortcut: String, path: PathBuf, caption: String },
    EditQuickMessage { shortcut: i32, id: i32, text: String },
    DeleteQuickMessage { shortcut: i32, id: i32 },
    RenameQuickReply { shortcut: i32, name: String },
    DeleteQuickReply(i32),
    /// Sends all messages of a shortcut to a chat.
    SendQuickReply { peer: PeerId, shortcut: i32 },
    LoadLinks,
    /// Creates a link, or edits the one with this slug.
    SaveLink { slug: Option<String>, title: String, message: String },
    DeleteLink(String),
    /// Resolves a `t.me/m/<slug>` business chat link → `BusinessEv::ResolvedLink`.
    ResolveLink(String),
    LoadBots,
    /// Connects a bot by username: it may reply in all 1-to-1 chats except contacts.
    ConnectBot(String),
    /// Updates rights and recipients of an already-connected bot.
    UpdateBot { bot: PeerId, rights: BotRights, recipients: BotRecipients },
    DisconnectBot(PeerId),
    /// Disables the connected business bot in one specific private chat.
    DisableChatBot(PeerId),
}

#[derive(Debug)]
pub enum BusinessEv {
    Loaded(MyBusiness),
    QuickReplies(Vec<QuickReply>),
    QuickMessages { shortcut: i32, msgs: Vec<QuickMsg> },
    /// Live update signalled quick replies (and optionally one shortcut id) changed.
    QuickRepliesChanged(Option<i32>),
    Links(Vec<ChatLink>),
    /// Resolved `t.me/m/<slug>` link: target business chat and pre-filled message markup.
    ResolvedLink { chat: ChatInfo, message: String },
    Bots(Vec<ConnectedBot>),
}

/// Slug of a `t.me/m/<slug>` (or `telegram.me/m/<slug>`, `telegram.dog/m/<slug>`) business chat link.
pub fn tme_business_link(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")).unwrap_or(url);
    let rest = rest.strip_prefix("www.").unwrap_or(rest);
    let rest = ["t.me/", "telegram.me/", "telegram.dog/"].iter().find_map(|h| rest.strip_prefix(h))?;
    let path = rest.split(['?', '#']).next()?.trim_end_matches('/');
    let slug = path.strip_prefix("m/")?;
    let ok = !slug.is_empty() && slug.len() <= 64 && slug.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    ok.then(|| slug.to_owned())
}

/// Maps live quick-reply updates to `BusinessEv::QuickRepliesChanged`.
pub(super) fn update_event(u: &tl::enums::Update) -> Option<Ev> {
    use tl::enums::Update as U;
    let shortcut = match u {
        U::QuickReplies(_) | U::NewQuickReply(_) | U::DeleteQuickReply(_) => None,
        U::QuickReplyMessage(m) => match &m.message {
            tl::enums::Message::Message(x) => x.quick_reply_shortcut_id,
            _ => None,
        },
        U::DeleteQuickReplyMessages(d) => Some(d.shortcut_id),
        _ => return None,
    };
    Some(Ev::Business(BusinessEv::QuickRepliesChanged(shortcut)))
}

/// The server's time zone list, asked once per run.
static TIMEZONES: Mutex<Vec<Timezone>> = Mutex::new(Vec::new());

async fn timezones(client: &Client) -> Vec<Timezone> {
    let known = TIMEZONES.lock().unwrap().clone();
    if !known.is_empty() {
        return known;
    }
    let Ok(tl::enums::help::TimezonesList::List(l)) = client.invoke(&tl::functions::help::GetTimezonesList { hash: 0 }).await else { return Vec::new() };
    let list: Vec<Timezone> = l.timezones.into_iter().map(|tl::enums::Timezone::Timezone(t)| Timezone { id: t.id, name: t.name, offset: t.utc_offset }).collect();
    *TIMEZONES.lock().unwrap() = list.clone();
    list
}

pub(super) fn geo_point(raw: Option<&tl::enums::GeoPoint>) -> Option<(f64, f64)> {
    match raw {
        Some(tl::enums::GeoPoint::Point(p)) => Some((p.lat, p.long)),
        _ => None,
    }
}

pub(super) fn location_of(raw: Option<&tl::enums::BusinessLocation>) -> (String, Option<(f64, f64)>) {
    match raw {
        Some(tl::enums::BusinessLocation::Location(l)) => (l.address.clone(), geo_point(l.geo_point.as_ref())),
        None => (String::new(), None),
    }
}

fn input_geo(geo: Option<(f64, f64)>) -> Option<tl::enums::InputGeoPoint> {
    geo.map(|(lat, long)| tl::types::InputGeoPoint { lat, long, accuracy_radius: None }.into())
}

fn intro_sticker_of(raw: Option<&tl::enums::Document>, loader: Option<&Loader>) -> Option<IntroSticker> {
    let Some(tl::enums::Document::Document(doc)) = raw else { return None };
    if let Some(loader) = loader {
        let thumb = if doc.mime_type == "image/webp" {
            String::new()
        } else {
            doc.thumbs
                .iter()
                .flatten()
                .find_map(|t| match t {
                    tl::enums::PhotoSize::Size(s) => Some(s.r#type.clone()),
                    _ => None,
                })
                .unwrap_or_default()
        };
        if doc.mime_type == "image/webp" || !thumb.is_empty() {
            let file = format!("bi{}{}.img", doc.id, if thumb.is_empty() { "" } else { "_t" });
            loader.fetch(ImgKey::Page(doc.id), file, STICKER_PT, DocLoc { doc: doc.clone(), thumb });
        }
    }
    let emoji = doc
        .attributes
        .iter()
        .find_map(|a| match a {
            tl::enums::DocumentAttribute::Sticker(s) => Some(s.alt.clone()),
            _ => None,
        })
        .unwrap_or_default();
    Some(IntroSticker { id: doc.id, access_hash: doc.access_hash, file_reference: doc.file_reference.clone(), emoji })
}

fn intro_of(raw: Option<&tl::enums::BusinessIntro>, loader: Option<&Loader>) -> Option<Intro> {
    let Some(tl::enums::BusinessIntro::Intro(i)) = raw else { return None };
    Some(Intro { title: i.title.clone(), description: i.description.clone(), sticker: intro_sticker_of(i.sticker.as_ref(), loader) })
}

/// A user's address, coordinates, opening hours and intro from their full info.
pub(super) async fn info_of(client: &Client, loader: Option<&Loader>, u: &tl::types::UserFull) -> Option<BusinessInfo> {
    let (address, geo) = location_of(u.business_location.as_ref());
    let hours = u.business_work_hours.as_ref().map(WorkHours::from_raw);
    let intro = intro_of(u.business_intro.as_ref(), loader);
    if address.is_empty() && geo.is_none() && hours.is_none() && intro.is_none() {
        return None;
    }
    let offset = match &hours {
        Some(h) => timezones(client).await.into_iter().find(|t| t.id == h.tz).map(|t| t.offset),
        None => None,
    };
    Some(BusinessInfo { address, geo, hours, offset, intro })
}

fn input_users(list: &[(PeerId, String)], refs: &HashMap<PeerId, PeerRef>) -> Option<Vec<tl::enums::InputUser>> {
    let users: Vec<tl::enums::InputUser> = list.iter().filter_map(|(id, _)| refs.get(id)).map(|x| (*x).into()).collect();
    (!users.is_empty()).then_some(users)
}

fn input_recipients(r: &Recipients, refs: &HashMap<PeerId, PeerRef>) -> tl::enums::InputBusinessRecipients {
    tl::types::InputBusinessRecipients {
        existing_chats: r.existing,
        new_chats: r.new,
        contacts: r.contacts,
        non_contacts: r.non_contacts,
        exclude_selected: r.exclude_selected,
        users: input_users(&r.users, refs),
    }
    .into()
}

fn input_bot_recipients(r: &BotRecipients, refs: &HashMap<PeerId, PeerRef>) -> tl::enums::InputBusinessBotRecipients {
    tl::types::InputBusinessBotRecipients {
        existing_chats: r.existing,
        new_chats: r.new,
        contacts: r.contacts,
        non_contacts: r.non_contacts,
        exclude_selected: r.exclude_selected,
        users: input_users(&r.users, refs),
        exclude_users: input_users(&r.exclude_users, refs),
    }
    .into()
}

fn away_schedule(s: AwaySchedule) -> tl::enums::BusinessAwayMessageSchedule {
    match s {
        AwaySchedule::Always => tl::enums::BusinessAwayMessageSchedule::Always,
        AwaySchedule::OutsideHours => tl::enums::BusinessAwayMessageSchedule::OutsideWorkHours,
        AwaySchedule::Custom(start_date, end_date) => tl::types::BusinessAwayMessageScheduleCustom { start_date, end_date }.into(),
    }
}

fn media_label(media: Option<&tl::enums::MessageMedia>) -> String {
    use tl::enums::MessageMedia as MM;
    match media {
        None | Some(MM::Empty) => String::new(),
        Some(MM::Photo(_)) => l!("Фото", "Photo").to_owned(),
        Some(MM::Document(d)) => match &d.document {
            Some(tl::enums::Document::Document(doc)) => {
                let mut label = None;
                for attr in &doc.attributes {
                    match attr {
                        tl::enums::DocumentAttribute::Filename(f) if !f.file_name.is_empty() => label = Some(f.file_name.clone()),
                        tl::enums::DocumentAttribute::Sticker(s) => return format!("{} {}", s.alt, l!("Стікер", "Sticker")).trim().to_owned(),
                        tl::enums::DocumentAttribute::Audio(a) if a.voice => return l!("Голосове", "Voice").to_owned(),
                        tl::enums::DocumentAttribute::Video(v) if v.round_message => return l!("Відеоповідомлення", "Video message").to_owned(),
                        tl::enums::DocumentAttribute::Video(_) if label.is_none() => label = Some(l!("Відео", "Video").to_owned()),
                        tl::enums::DocumentAttribute::Audio(_) if label.is_none() => label = Some(l!("Аудіо", "Audio").to_owned()),
                        _ => {}
                    }
                }
                label.unwrap_or_else(|| l!("Файл", "File").to_owned())
            }
            _ => l!("Файл", "File").to_owned(),
        },
        Some(_) => l!("Вкладення", "Attachment").to_owned(),
    }
}

/// Text with markup of a raw message, and its media summary when present.
fn quick_text(m: &tl::enums::Message) -> Option<QuickMsg> {
    let tl::enums::Message::Message(m) = m else { return None };
    let spans = format::from_entities(&m.message, m.entities.as_deref().unwrap_or_default(), 0);
    let media_label = media_label(m.media.as_ref());
    Some(QuickMsg { id: m.id, text: format::to_markup(&m.message, &spans), media: m.media.is_some(), media_label })
}

impl Worker {
    pub(super) async fn business_cmd(&mut self, cmd: BusinessCmd) -> Result<(), String> {
        let client = self.client()?;
        let saved = |e: &dyn std::fmt::Display| lf!("Не збережено: {e}", "Not saved: {e}");
        match cmd {
            BusinessCmd::Load => self.load_business(&client).await?,
            BusinessCmd::SetLocation { address, geo } => {
                let address = address.trim().to_owned();
                let (geo_point, address) = if address.is_empty() { (None, None) } else { (input_geo(geo), Some(address)) };
                let req = tl::functions::account::UpdateBusinessLocation { geo_point, address };
                client.invoke(&req).await.map_err(|e| saved(&e))?;
                self.load_business(&client).await?;
            }
            BusinessCmd::SetHours(h) => {
                client.invoke(&tl::functions::account::UpdateBusinessWorkHours { business_work_hours: h.as_ref().map(WorkHours::raw) }).await.map_err(|e| saved(&e))?;
                self.load_business(&client).await?;
            }
            BusinessCmd::SetGreeting(g) => {
                let refs = self.refs.lock().unwrap().clone();
                let message = g.map(|g| tl::types::InputBusinessGreetingMessage { shortcut_id: g.shortcut, recipients: input_recipients(&g.recipients, &refs), no_activity_days: g.days }.into());
                client.invoke(&tl::functions::account::UpdateBusinessGreetingMessage { message }).await.map_err(|e| saved(&e))?;
                self.load_business(&client).await?;
            }
            BusinessCmd::SetAway(a) => {
                let refs = self.refs.lock().unwrap().clone();
                let message = a.map(|a| {
                    tl::types::InputBusinessAwayMessage { offline_only: a.offline_only, shortcut_id: a.shortcut, schedule: away_schedule(a.schedule), recipients: input_recipients(&a.recipients, &refs) }.into()
                });
                client.invoke(&tl::functions::account::UpdateBusinessAwayMessage { message }).await.map_err(|e| saved(&e))?;
                self.load_business(&client).await?;
            }
            BusinessCmd::SetIntro(i) => {
                let intro = match i {
                    Some(i) => {
                        let sticker = match i.sticker {
                            Some(s) if s.access_hash == 0 && s.file_reference.is_empty() => {
                                let d = self.docs.get(&s.id).ok_or_else(|| l!("Стікер не знайдено", "Sticker not found").to_owned())?;
                                Some(super::stickers::input_doc(d))
                            }
                            Some(s) => Some(tl::types::InputDocument { id: s.id, access_hash: s.access_hash, file_reference: s.file_reference }.into()),
                            None => None,
                        };
                        Some(tl::types::InputBusinessIntro { title: i.title, description: i.description, sticker }.into())
                    }
                    None => None,
                };
                client.invoke(&tl::functions::account::UpdateBusinessIntro { intro }).await.map_err(|e| saved(&e))?;
                self.load_business(&client).await?;
            }
            cmd @ (BusinessCmd::LoadQuickReplies
            | BusinessCmd::LoadQuickMessages(_)
            | BusinessCmd::AddQuickMessage { .. }
            | BusinessCmd::AddQuickMedia { .. }
            | BusinessCmd::EditQuickMessage { .. }
            | BusinessCmd::DeleteQuickMessage { .. }
            | BusinessCmd::RenameQuickReply { .. }
            | BusinessCmd::DeleteQuickReply(_)
            | BusinessCmd::SendQuickReply { .. }) => self.quick_cmd(&client, cmd).await?,
            BusinessCmd::LoadLinks => self.load_links(&client).await?,
            BusinessCmd::SaveLink { slug, title, message } => {
                let (message, entities) = format::parse(&message);
                let title = title.trim().to_owned();
                let link: tl::enums::InputBusinessChatLink =
                    tl::types::InputBusinessChatLink { message, entities: (!entities.is_empty()).then_some(entities), title: (!title.is_empty()).then_some(title) }.into();
                match slug {
                    Some(slug) => client.invoke(&tl::functions::account::EditBusinessChatLink { slug, link }).await.map(|_| ()),
                    None => client.invoke(&tl::functions::account::CreateBusinessChatLink { link }).await.map(|_| ()),
                }
                .map_err(|e| saved(&e))?;
                self.load_links(&client).await?;
            }
            BusinessCmd::DeleteLink(slug) => {
                client.invoke(&tl::functions::account::DeleteBusinessChatLink { slug }).await.map_err(|e| lf!("Не видалено: {e}", "Not deleted: {e}"))?;
                self.load_links(&client).await?;
            }
            BusinessCmd::ResolveLink(slug) => self.resolve_link(&client, slug).await?,
            BusinessCmd::LoadBots => self.load_bots(&client).await?,
            BusinessCmd::ConnectBot(name) => self.connect_bot(&client, &name).await?,
            BusinessCmd::UpdateBot { bot, rights, recipients } => {
                let r = self.peer_ref(bot)?;
                let refs = self.refs.lock().unwrap().clone();
                let req = tl::functions::account::UpdateConnectedBot {
                    deleted: false,
                    rights: Some(rights.to_raw()),
                    bot: r.into(),
                    recipients: input_bot_recipients(&recipients, &refs),
                };
                client.invoke(&req).await.map_err(|e| saved(&e))?;
                self.load_bots(&client).await?;
                self.out.send(Ev::Notice(l!("Збережено", "Saved").into()));
            }
            BusinessCmd::DisconnectBot(id) => {
                let r = self.peer_ref(id)?;
                let recipients = input_bot_recipients(&BotRecipients::default(), &HashMap::new());
                let req = tl::functions::account::UpdateConnectedBot { deleted: true, rights: None, bot: r.into(), recipients };
                client.invoke(&req).await.map_err(|e| lf!("Бота не відключено: {e}", "Bot not disconnected: {e}"))?;
                self.load_bots(&client).await?;
            }
            BusinessCmd::DisableChatBot(peer) => {
                let r = self.peer_ref(peer)?;
                client
                    .invoke(&tl::functions::account::DisablePeerConnectedBot { peer: r.into() })
                    .await
                    .map_err(|e| lf!("Бота не вимкнено: {e}", "Bot not disabled: {e}"))?;
                self.out.send(Ev::Paid(PaidEv::BusinessBot { peer, bot: None }));
                self.out.send(Ev::Notice(l!("Бота вимкнено в цьому чаті", "Bot disabled in this chat").into()));
            }
        }
        Ok(())
    }

    async fn quick_cmd(&self, client: &Client, cmd: BusinessCmd) -> Result<(), String> {
        let saved = |e: &dyn std::fmt::Display| lf!("Не збережено: {e}", "Not saved: {e}");
        match cmd {
            BusinessCmd::LoadQuickReplies => {
                fetch_quick_replies(client, &self.out).await?;
            }
            BusinessCmd::LoadQuickMessages(shortcut) => self.load_quick_messages(client, shortcut).await?,
            BusinessCmd::AddQuickMessage { shortcut, text } => {
                let (message, entities) = format::parse(&text);
                let req = tl::functions::messages::SendMessage {
                    no_webpage: false,
                    silent: false,
                    background: false,
                    clear_draft: false,
                    noforwards: false,
                    update_stickersets_order: false,
                    invert_media: false,
                    allow_paid_floodskip: false,
                    peer: tl::enums::InputPeer::PeerSelf,
                    reply_to: None,
                    message,
                    random_id: jiff::Timestamp::now().as_nanosecond() as i64,
                    reply_markup: None,
                    entities: (!entities.is_empty()).then_some(entities),
                    schedule_date: None,
                    schedule_repeat_period: None,
                    send_as: None,
                    quick_reply_shortcut: Some(tl::types::InputQuickReplyShortcut { shortcut: shortcut.clone() }.into()),
                    effect: None,
                    allow_paid_stars: None,
                    suggested_post: None,
                    rich_message: None,
                };
                client.invoke(&req).await.map_err(|e| saved(&e))?;
                let list = fetch_quick_replies(client, &self.out).await?;
                if let Some(q) = list.iter().find(|q| q.name == shortcut) {
                    self.load_quick_messages(client, q.id).await?;
                }
            }
            BusinessCmd::AddQuickMedia { shortcut, path, caption } => {
                let (client, out) = (client.clone(), self.out.clone());
                tokio::spawn(async move {
                    if let Err(e) = send_quick_media(&client, &out, shortcut, path, caption).await {
                        out.send(Ev::Error(e));
                    }
                });
            }
            BusinessCmd::EditQuickMessage { shortcut, id, text } => {
                let (message, entities) = format::parse(&text);
                let req = tl::functions::messages::EditMessage {
                    no_webpage: false,
                    invert_media: false,
                    peer: tl::enums::InputPeer::PeerSelf,
                    id,
                    message: Some(message),
                    media: None,
                    reply_markup: None,
                    entities: Some(entities),
                    schedule_date: None,
                    schedule_repeat_period: None,
                    quick_reply_shortcut_id: Some(shortcut),
                    rich_message: None,
                };
                client.invoke(&req).await.map_err(|e| saved(&e))?;
                fetch_quick_replies(client, &self.out).await?;
                self.load_quick_messages(client, shortcut).await?;
            }
            BusinessCmd::DeleteQuickMessage { shortcut, id } => {
                client.invoke(&tl::functions::messages::DeleteQuickReplyMessages { shortcut_id: shortcut, id: vec![id] }).await.map_err(|e| lf!("Не видалено: {e}", "Not deleted: {e}"))?;
                fetch_quick_replies(client, &self.out).await?;
                self.load_quick_messages(client, shortcut).await?;
            }
            BusinessCmd::RenameQuickReply { shortcut, name } => {
                client.invoke(&tl::functions::messages::EditQuickReplyShortcut { shortcut_id: shortcut, shortcut: name }).await.map_err(|e| saved(&e))?;
                fetch_quick_replies(client, &self.out).await?;
            }
            BusinessCmd::DeleteQuickReply(shortcut) => {
                client.invoke(&tl::functions::messages::DeleteQuickReplyShortcut { shortcut_id: shortcut }).await.map_err(|e| lf!("Не видалено: {e}", "Not deleted: {e}"))?;
                fetch_quick_replies(client, &self.out).await?;
            }
            BusinessCmd::SendQuickReply { peer, shortcut } => {
                let r = self.peer_ref(peer)?;
                let ids: Vec<i32> = fetch_quick_messages(client, shortcut).await?.into_iter().map(|m| m.id).collect();
                if ids.is_empty() {
                    return Ok(());
                }
                let base = jiff::Timestamp::now().as_nanosecond() as i64;
                let random_id = (0..ids.len() as i64).map(|k| base + k).collect();
                let n = ids.len();
                client
                    .invoke(&tl::functions::messages::SendQuickReplyMessages { peer: r.into(), shortcut_id: shortcut, id: ids, random_id })
                    .await
                    .map_err(|e| lf!("Не надіслано: {e}", "Not sent: {e}"))?;
                self.emit_latest(peer, n).await;
            }
            _ => {}
        }
        Ok(())
    }

    async fn connect_bot(&self, client: &Client, name: &str) -> Result<(), String> {
        let bot = self.resolve_peer(name).await?;
        let Peer::User(u) = &bot else { return Err(l!("Це не бот", "This is not a bot").into()) };
        if !u.is_bot() {
            return Err(l!("Це не бот", "This is not a bot").into());
        }
        let r = self.peer_ref(bot.id())?;
        let recipients = BotRecipients { existing: true, new: true, non_contacts: true, ..Default::default() };
        let req = tl::functions::account::UpdateConnectedBot {
            deleted: false,
            rights: Some(BotRights::default_connect().to_raw()),
            bot: r.into(),
            recipients: input_bot_recipients(&recipients, &HashMap::new()),
        };
        client.invoke(&req).await.map_err(|e| lf!("Бота не підключено: {e}", "Bot not connected: {e}"))?;
        self.load_bots(client).await?;
        Ok(())
    }

    async fn resolve_link(&self, client: &Client, slug: String) -> Result<(), String> {
        let not_found = || l!("Посилання недійсне", "The link is invalid").to_owned();
        let tl::enums::account::ResolvedBusinessChatLinks::Links(res) =
            client.invoke(&tl::functions::account::ResolveBusinessChatLink { slug }).await.map_err(|_| not_found())?;
        let id = PeerId::from(&res.peer);
        let peer = res
            .users
            .into_iter()
            .map(|u| Peer::User(User::from_raw(client, u)))
            .chain(res.chats.into_iter().map(|c| Peer::from_raw(client, c)))
            .find(|p| p.id() == id)
            .ok_or_else(not_found)?;
        if !self.remember(&peer).await {
            return Err(not_found());
        }
        let spans = format::from_entities(&res.message, res.entities.as_deref().unwrap_or_default(), 0);
        let message = format::to_markup(&res.message, &spans);
        self.out.send(Ev::Business(BusinessEv::ResolvedLink { chat: found_chat(&peer, String::new()), message }));
        Ok(())
    }

    async fn load_business(&mut self, client: &Client) -> Result<(), String> {
        let req = tl::functions::users::GetFullUser { id: tl::enums::InputUser::UserSelf };
        let tl::enums::users::UserFull::Full(f) = client.invoke(&req).await.map_err(|e| lf!("Telegram Business: {e}", "Telegram Business: {e}"))?;
        let tl::enums::UserFull::Full(u) = f.full_user;
        // The chosen users of greeting and away messages: names for the page, refs for saving.
        let mut names = HashMap::new();
        for raw in f.users {
            let peer = Peer::User(User::from_raw(client, raw));
            if self.remember(&peer).await {
                names.insert(peer.id().bare_id_unchecked(), peer_title(&peer));
            }
        }
        let (address, geo) = location_of(u.business_location.as_ref());
        let greeting = u.business_greeting_message.as_ref().map(|tl::enums::BusinessGreetingMessage::Message(g)| Greeting {
            shortcut: g.shortcut_id,
            recipients: Recipients::from_raw(&g.recipients, &names),
            days: g.no_activity_days,
        });
        let away = u.business_away_message.as_ref().map(|tl::enums::BusinessAwayMessage::Message(a)| Away {
            shortcut: a.shortcut_id,
            offline_only: a.offline_only,
            schedule: match &a.schedule {
                tl::enums::BusinessAwayMessageSchedule::Always => AwaySchedule::Always,
                tl::enums::BusinessAwayMessageSchedule::OutsideWorkHours => AwaySchedule::OutsideHours,
                tl::enums::BusinessAwayMessageSchedule::Custom(c) => AwaySchedule::Custom(c.start_date, c.end_date),
            },
            recipients: Recipients::from_raw(&a.recipients, &names),
        });
        if let Some(tl::enums::BusinessIntro::Intro(i)) = &u.business_intro
            && let Some(tl::enums::Document::Document(doc)) = &i.sticker
        {
            self.docs.insert(doc.id, doc.clone());
        }
        let intro = intro_of(u.business_intro.as_ref(), self.loader.as_ref());
        let hours = u.business_work_hours.as_ref().map(WorkHours::from_raw);
        let timezones = timezones(client).await;
        self.out.send(Ev::Business(BusinessEv::Loaded(MyBusiness { address, geo, hours, greeting, away, intro, timezones })));
        Ok(())
    }

    async fn load_quick_messages(&self, client: &Client, shortcut: i32) -> Result<(), String> {
        let msgs = fetch_quick_messages(client, shortcut).await?;
        self.out.send(Ev::Business(BusinessEv::QuickMessages { shortcut, msgs }));
        Ok(())
    }

    async fn load_links(&self, client: &Client) -> Result<(), String> {
        let tl::enums::account::BusinessChatLinks::Links(res) =
            client.invoke(&tl::functions::account::GetBusinessChatLinks {}).await.map_err(|e| lf!("Посилання на чат: {e}", "Chat links: {e}"))?;
        let list = res
            .links
            .into_iter()
            .map(|tl::enums::BusinessChatLink::Link(l)| {
                let spans = format::from_entities(&l.message, l.entities.as_deref().unwrap_or_default(), 0);
                ChatLink { message: format::to_markup(&l.message, &spans), link: l.link, title: l.title.unwrap_or_default(), views: l.views }
            })
            .collect();
        self.out.send(Ev::Business(BusinessEv::Links(list)));
        Ok(())
    }

    async fn load_bots(&self, client: &Client) -> Result<(), String> {
        let tl::enums::account::ConnectedBots::Bots(res) =
            client.invoke(&tl::functions::account::GetConnectedBots {}).await.map_err(|e| lf!("Чат-боти: {e}", "Chatbots: {e}"))?;
        let mut users = HashMap::new();
        let mut names = HashMap::new();
        for raw in res.users {
            let peer = Peer::User(User::from_raw(client, raw));
            if self.remember(&peer).await {
                let bare = peer.id().bare_id_unchecked();
                names.insert(bare, peer_title(&peer));
                users.insert(bare, peer);
            }
        }
        let list = res
            .connected_bots
            .into_iter()
            .map(|tl::enums::ConnectedBot::Bot(b)| {
                let peer = users.get(&b.bot_id);
                ConnectedBot {
                    id: PeerId::user_unchecked(b.bot_id),
                    name: peer.map(peer_title).unwrap_or_default(),
                    username: peer.and_then(|p| p.username()).unwrap_or_default().to_owned(),
                    rights: BotRights::from_raw(&b.rights),
                    recipients: BotRecipients::from_raw(&b.recipients, &names),
                }
            })
            .collect();
        self.out.send(Ev::Business(BusinessEv::Bots(list)));
        Ok(())
    }
}

async fn fetch_quick_replies(client: &Client, out: &Emitter) -> Result<Vec<QuickReply>, String> {
    let res = client.invoke(&tl::functions::messages::GetQuickReplies { hash: 0 }).await.map_err(|e| lf!("Швидкі відповіді: {e}", "Quick replies: {e}"))?;
    let list = match res {
        tl::enums::messages::QuickReplies::Replies(r) => {
            let tops: Vec<QuickMsg> = r.messages.iter().filter_map(quick_text).collect();
            r.quick_replies
                .into_iter()
                .map(|tl::enums::QuickReply::Reply(q)| {
                    let top = tops.iter().find(|m| m.id == q.top_message).map(|m| {
                        if m.text.is_empty() && m.media {
                            if m.media_label.is_empty() { l!("📎 Вкладення", "📎 Attachment").to_owned() } else { format!("📎 {}", m.media_label) }
                        } else {
                            m.text.clone()
                        }
                    });
                    QuickReply { id: q.shortcut_id, name: q.shortcut, top: top.unwrap_or_default(), count: q.count }
                })
                .collect()
        }
        tl::enums::messages::QuickReplies::NotModified => Vec::new(),
    };
    out.send(Ev::Business(BusinessEv::QuickReplies(list.clone())));
    Ok(list)
}

async fn fetch_quick_messages(client: &Client, shortcut: i32) -> Result<Vec<QuickMsg>, String> {
    use tl::enums::messages::Messages as M;
    let res = client
        .invoke(&tl::functions::messages::GetQuickReplyMessages { shortcut_id: shortcut, id: None, hash: 0 })
        .await
        .map_err(|e| lf!("Швидкі відповіді: {e}", "Quick replies: {e}"))?;
    let raw = match res {
        M::Messages(m) => m.messages,
        M::Slice(m) => m.messages,
        M::ChannelMessages(m) => m.messages,
        M::NotModified(_) => Vec::new(),
    };
    let mut msgs: Vec<QuickMsg> = raw.iter().filter_map(quick_text).collect();
    msgs.sort_by_key(|m| m.id);
    Ok(msgs)
}

async fn send_quick_media(client: &Client, out: &Emitter, shortcut: String, path: PathBuf, caption: String) -> Result<(), String> {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let is_photo = matches!(ext.as_str(), "jpg" | "jpeg" | "png");
    let media = if is_photo {
        let src = path.clone();
        let small = tokio::task::spawn_blocking(move || upload::compress_photo(&src)).await.ok().flatten();
        let res = upload::upload(client, small.as_deref().unwrap_or(&path), 0, 0, 0, out).await;
        if let Some(p) = small {
            let _ = tokio::fs::remove_file(p).await;
        }
        reply::photo(res?.0, false)
    } else {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
        let (up, _) = upload::upload(client, &path, 0, 0, 0, out).await?;
        reply::document(up, &name, None, Vec::new())
    };
    let (message, entities) = format::parse(&caption);
    let req = tl::functions::messages::SendMedia {
        silent: false,
        background: false,
        clear_draft: false,
        noforwards: false,
        update_stickersets_order: false,
        invert_media: false,
        allow_paid_floodskip: false,
        peer: tl::enums::InputPeer::PeerSelf,
        reply_to: None,
        media,
        message,
        random_id: jiff::Timestamp::now().as_nanosecond() as i64,
        reply_markup: None,
        entities: (!entities.is_empty()).then_some(entities),
        schedule_date: None,
        schedule_repeat_period: None,
        send_as: None,
        quick_reply_shortcut: Some(tl::types::InputQuickReplyShortcut { shortcut: shortcut.clone() }.into()),
        effect: None,
        allow_paid_stars: None,
        suggested_post: None,
    };
    client.invoke(&req).await.map_err(|e| lf!("Не збережено: {e}", "Not saved: {e}"))?;
    let list = fetch_quick_replies(client, out).await?;
    if let Some(q) = list.iter().find(|q| q.name == shortcut) {
        let msgs = fetch_quick_messages(client, q.id).await?;
        out.send(Ev::Business(BusinessEv::QuickMessages { shortcut: q.id, msgs }));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tme_business_links() {
        assert_eq!(tme_business_link("https://t.me/m/GlassDemo01"), Some("GlassDemo01".into()));
        assert_eq!(tme_business_link("t.me/m/abc_12-3?ref=ig#top"), Some("abc_12-3".into()));
        assert_eq!(tme_business_link("http://www.telegram.me/m/shop/"), Some("shop".into()));
        assert_eq!(tme_business_link("https://telegram.dog/m/hello_world"), Some("hello_world".into()));
        assert_eq!(tme_business_link("https://t.me/m/"), None);
        assert_eq!(tme_business_link("https://t.me/m/a/b"), None);
        assert_eq!(tme_business_link("https://t.me/m/a%2Fb"), None);
        assert_eq!(tme_business_link("https://evil.example/t.me/m/abc"), None);
        assert_eq!(tme_business_link("https://t.me/durov"), None);
    }

    #[test]
    fn bot_rights_round_trip() {
        let all_on = BotRights {
            reply: true,
            read_messages: false,
            delete_sent_messages: true,
            delete_received_messages: false,
            edit_name: true,
            edit_bio: false,
            edit_profile_photo: true,
            edit_username: false,
            view_gifts: true,
            sell_gifts: false,
            change_gift_settings: true,
            transfer_and_upgrade_gifts: false,
            transfer_stars: true,
            manage_stories: true,
        };
        assert_eq!(BotRights::from_raw(&all_on.to_raw()), all_on);
        assert!(BotRights::default_connect().reply && BotRights::default_connect().read_messages);
        assert!(!BotRights::default_connect().transfer_stars);
    }

    #[test]
    fn business_location_geo() {
        let loc = tl::enums::BusinessLocation::Location(tl::types::BusinessLocation {
            address: "Khreshchatyk 22".into(),
            geo_point: Some(tl::types::GeoPoint { long: 30.5218, lat: 50.4475, access_hash: 7, accuracy_radius: None }.into()),
        });
        assert_eq!(location_of(Some(&loc)), ("Khreshchatyk 22".into(), Some((50.4475, 30.5218))));
        let empty = tl::enums::BusinessLocation::Location(tl::types::BusinessLocation { address: "Main St".into(), geo_point: Some(tl::enums::GeoPoint::Empty) });
        assert_eq!(location_of(Some(&empty)), ("Main St".into(), None));
        assert_eq!(location_of(None), (String::new(), None));
    }

    #[test]
    fn quick_reply_updates() {
        let qr = tl::enums::Update::QuickReplies(tl::types::UpdateQuickReplies { quick_replies: Vec::new() });
        assert!(matches!(update_event(&qr), Some(Ev::Business(BusinessEv::QuickRepliesChanged(None)))));
        let del = tl::enums::Update::DeleteQuickReplyMessages(tl::types::UpdateDeleteQuickReplyMessages { shortcut_id: 42, messages: vec![1, 2] });
        assert!(matches!(update_event(&del), Some(Ev::Business(BusinessEv::QuickRepliesChanged(Some(42))))));
        let other = tl::enums::Update::SavedRingtones;
        assert!(update_event(&other).is_none());
    }
}
