//! Ephemeral bot messages (2026): a bot's reply in a group that only we see
//! (`updateNewEphemeralMessage` and its edits and deletions). They have ids of their own and are
//! never cached; their callback buttons go through `ephemeral.getCallbackAnswer`.

use grammers_client::media::Photo;
use grammers_client::session::types::{PeerId, PeerRef};
use grammers_client::tl;

use super::convert::{doc_file_name, doc_media_info, markup_buttons};
use super::instant_view::{self, IvPage};
use super::loader::DocLoc;
use super::suggest::{self, WebPageInfo};
use super::{Button, Cmd, Ev, ImgKey, Loader, MediaInfo, Names, PHOTO_PT, Worker, best_thumb, convert, human_size, outbox};
use crate::format::{self, Span};
use crate::i18n::{l, lf};

/// Dedicated photo slot range so ephemeral images never collide with history or music ids.
const PHOTO_ID_BASE: i32 = -2_000_000;

/// Returns the `ImgKey` used for an ephemeral message's photo or thumbnail.
pub fn photo_key(peer: PeerId, id: i32) -> ImgKey {
    ImgKey::Photo(peer, PHOTO_ID_BASE.saturating_sub(id))
}

/// A message only we can see.
#[derive(Debug, Clone)]
pub struct EphemeralMsg {
    /// The chat it shows in.
    pub peer: PeerId,
    /// Its own id: not a message id of the chat.
    pub id: i32,
    /// The bot that sent it.
    pub from: String,
    /// Whether this is a group welcome message (`ephemeral.getWelcomeMessages`).
    pub welcome: bool,
    pub text: String,
    pub spans: Vec<Span>,
    pub buttons: Vec<Vec<Button>>,
    /// Attached video, GIF, round video, audio, or voice metadata.
    pub media: Option<MediaInfo>,
    /// Whether a photo or thumbnail is fetched into `photo_key(peer, id)`.
    pub photo: bool,
    /// Plain file document `(name, human_size)` when `media` is `None`.
    pub file: Option<(String, String)>,
    /// Link preview card when `m.media` is a webpage.
    pub webpage: Option<WebPageInfo>,
    /// Rich message layout (`ephemeralMessage.rich_message`).
    pub rich_page: Option<IvPage>,
    /// Protected content: hides the Forward button.
    pub noforwards: bool,
    /// Message id this ephemeral message replies to.
    #[cfg_attr(not(test), allow(dead_code))]
    pub reply_to: Option<i32>,
}

impl EphemeralMsg {
    /// Short single-line summary for reply bars and placeholders.
    pub fn snippet(&self) -> String {
        let raw = if !self.text.trim().is_empty() {
            self.text.clone()
        } else if let Some(page) = &self.rich_page {
            super::rich_message::plain_text(page)
        } else if let Some(w) = &self.webpage {
            if !w.title.is_empty() { w.title.clone() } else { w.url.clone() }
        } else if let Some((name, _)) = &self.file {
            name.clone()
        } else if let Some(m) = &self.media {
            m.title.clone()
        } else {
            String::new()
        };
        raw.replace('\n', " ").trim().to_owned()
    }
}

fn convert_rich(raw: Option<&tl::enums::RichMessage>) -> Option<IvPage> {
    let tl::enums::RichMessage::Message(r) = raw?;
    let page = tl::types::Page {
        part: r.part,
        rtl: r.rtl,
        v2: true,
        url: String::new(),
        blocks: r.blocks.clone(),
        photos: r.photos.clone(),
        documents: r.documents.clone(),
        views: None,
    };
    let iv = instant_view::convert(&page);
    (!iv.blocks.is_empty()).then_some(iv)
}

fn convert_media(raw: Option<&tl::enums::MessageMedia>) -> (Option<MediaInfo>, bool, Option<(String, String)>, Option<WebPageInfo>) {
    match raw {
        Some(tl::enums::MessageMedia::Photo(p)) => {
            let has_photo = matches!(p.photo, Some(tl::enums::Photo::Photo(_)));
            (None, has_photo, None, None)
        }
        Some(tl::enums::MessageMedia::Document(d)) => {
            let Some(tl::enums::Document::Document(doc)) = &d.document else {
                return (None, false, None, None);
            };
            let has_thumb = doc.thumbs.iter().flatten().any(|t| matches!(t, tl::enums::PhotoSize::Size(_) | tl::enums::PhotoSize::Progressive(_)));
            let file_name = doc_file_name(doc);
            if let Some(info) = doc_media_info(doc, file_name.clone()) {
                (Some(info), has_thumb, None, None)
            } else {
                let name = if file_name.is_empty() { l!("Файл", "File").to_owned() } else { file_name };
                let size = human_size(doc.size.max(0) as usize);
                (None, has_thumb, Some((name, size)), None)
            }
        }
        Some(tl::enums::MessageMedia::WebPage(w)) => {
            let wp = suggest::web_page(&w.webpage);
            let has_photo = wp.as_ref().is_some_and(|x| x.photo);
            (None, has_photo, None, wp)
        }
        _ => (None, false, None, None),
    }
}

fn fetch_media_for(m: &tl::types::EphemeralMessage, peer: PeerId, loader: &Loader) {
    let key = photo_key(peer, m.id);
    let pid = peer.bot_api_dialog_id_unchecked();
    match &m.media {
        Some(tl::enums::MessageMedia::Photo(tl::types::MessageMediaPhoto { photo: Some(raw @ tl::enums::Photo::Photo(_)), .. })) => {
            let photo = Photo::from_raw(raw.clone());
            let file = format!("e{pid}_{}.jpg", m.id);
            match best_thumb(&photo) {
                Some(size) => loader.fetch(key, file, PHOTO_PT, size),
                None => loader.fetch(key, file, PHOTO_PT, photo),
            }
        }
        Some(tl::enums::MessageMedia::Document(tl::types::MessageMediaDocument { document: Some(tl::enums::Document::Document(doc)), .. })) => {
            if let Some(thumb) = doc
                .thumbs
                .iter()
                .flatten()
                .filter_map(|t| match t {
                    tl::enums::PhotoSize::Size(s) => Some((s.w, s.r#type.clone())),
                    tl::enums::PhotoSize::Progressive(s) => Some((s.w, s.r#type.clone())),
                    _ => None,
                })
                .max_by_key(|t| t.0)
            {
                let file = format!("ev{pid}_{}.jpg", m.id);
                loader.fetch(key, file, PHOTO_PT, DocLoc { doc: doc.clone(), thumb: thumb.1 });
            }
        }
        Some(tl::enums::MessageMedia::WebPage(tl::types::MessageMediaWebPage { webpage: tl::enums::WebPage::Page(p), .. })) => {
            if let Some(raw @ tl::enums::Photo::Photo(_)) = &p.photo {
                loader.page_photo(key, format!("ew{pid}_{}.jpg", m.id), Photo::from_raw(raw.clone()));
            }
        }
        _ => {}
    }
}

/// Fetches photos or thumbnails carried by live ephemeral message updates.
pub(super) fn fetch_update_media(u: &tl::enums::Update, loader: &Loader) {
    let msg = match u {
        tl::enums::Update::NewEphemeralMessage(n) => &n.message,
        tl::enums::Update::EditEphemeralMessage(e) => &e.message,
        _ => return,
    };
    let tl::enums::EphemeralMessage::Message(m) = msg;
    let peer = m.peer_id.as_ref().map_or(PeerId::from(&m.from_id), PeerId::from);
    fetch_media_for(m, peer, loader);
}

fn convert_ephemeral(m: &tl::enums::EphemeralMessage, names: &Names) -> EphemeralMsg {
    let tl::enums::EphemeralMessage::Message(m) = m;
    let from = PeerId::from(&m.from_id);
    let peer = m.peer_id.as_ref().map_or(from, PeerId::from);
    let text = m.message.clone();
    let spans = format::from_entities(&text, m.entities.as_deref().unwrap_or_default(), 0);
    let (media, photo, file, webpage) = convert_media(m.media.as_ref());
    let reply_to = match &m.reply_to {
        Some(tl::enums::MessageReplyHeader::Header(h)) => h.reply_to_msg_id,
        _ => None,
    };
    EphemeralMsg {
        peer,
        id: m.id,
        from: names.lock().unwrap().get(&from).cloned().unwrap_or_default(),
        welcome: m.welcome_template,
        spans,
        text,
        buttons: markup_buttons(m.reply_markup.clone(), from.bare_id_unchecked()),
        media,
        photo,
        file,
        webpage,
        rich_page: convert_rich(m.rich_message.as_ref()),
        noforwards: m.noforwards,
        reply_to,
    }
}

/// The ephemeral updates, as events.
pub(super) fn update_event(u: &tl::enums::Update, names: &Names) -> Option<Ev> {
    Some(match u {
        tl::enums::Update::NewEphemeralMessage(n) => Ev::Ephemeral(convert_ephemeral(&n.message, names)),
        tl::enums::Update::EditEphemeralMessage(e) => Ev::Ephemeral(convert_ephemeral(&e.message, names)),
        tl::enums::Update::DeleteEphemeralMessages(d) => Ev::EphemeralGone { peer: PeerId::from(&d.peer), ids: d.ids.clone() },
        _ => return None,
    })
}

/// Builds `messages.forwardMessages` with `from_ephemeral: true`.
pub(super) fn forward_ephemeral_req(from: PeerRef, to: PeerRef, id: i32, random_id: i64) -> tl::functions::messages::ForwardMessages {
    tl::functions::messages::ForwardMessages {
        silent: false,
        background: false,
        with_my_score: false,
        drop_author: false,
        drop_media_captions: false,
        noforwards: false,
        allow_paid_floodskip: false,
        from_ephemeral: true,
        from_peer: from.into(),
        id: vec![id],
        random_id: vec![random_id],
        to_peer: to.into(),
        top_msg_id: None,
        reply_to: None,
        schedule_date: None,
        schedule_repeat_period: None,
        send_as: None,
        quick_reply_shortcut: None,
        effect: None,
        video_timestamp: None,
        allow_paid_stars: None,
        suggested_post: None,
    }
}

impl Worker {
    pub(super) async fn ephemeral_cmd(&mut self, cmd: Cmd) -> Result<(), String> {
        let client = self.client()?;
        let out = self.out.clone();
        match cmd {
            Cmd::PressEphemeral { peer, id, data } => {
                let req = tl::functions::ephemeral::GetCallbackAnswer { peer: self.peer_ref(peer)?.into(), id, data: Some(data) };
                tokio::spawn(async move {
                    match client.invoke(&req).await {
                        Ok(a) => super::inline::bot_answer(&out, a),
                        Err(e) => out.send(Ev::Error(lf!("Кнопка: {e}", "Button: {e}"))),
                    }
                });
            }
            Cmd::LoadWelcomeMessages(peer) => {
                let req = tl::functions::ephemeral::GetWelcomeMessages { peer: self.peer_ref(peer)?.into(), hash: 0 };
                let (names, loader) = (self.names.clone(), self.loader.clone());
                tokio::spawn(async move {
                    match client.invoke(&req).await {
                        Ok(tl::enums::ephemeral::WelcomeMessages::Messages(w)) => {
                            let msgs = w
                                .messages
                                .iter()
                                .map(|m| {
                                    if let Some(loader) = &loader {
                                        let tl::enums::EphemeralMessage::Message(raw) = m;
                                        fetch_media_for(raw, peer, loader);
                                    }
                                    let mut msg = convert_ephemeral(m, &names);
                                    msg.peer = peer;
                                    msg.welcome = true;
                                    msg
                                })
                                .collect();
                            out.send(Ev::WelcomeMessages { peer, msgs });
                        }
                        Ok(tl::enums::ephemeral::WelcomeMessages::NotModified) => {}
                        Err(e) => super::log_error(&format!("welcome messages: {e}")),
                    }
                });
            }
            Cmd::DismissWelcomeMessage { peer, id } => {
                let req = tl::functions::ephemeral::DeleteWelcomeMessage { peer: self.peer_ref(peer)?.into(), id };
                tokio::spawn(async move {
                    if let Err(e) = client.invoke(&req).await {
                        crate::errlog::record(&format!("dismiss welcome message: {e}"));
                    }
                });
            }
            Cmd::DismissWelcomeMessages(peer) => {
                let req = tl::functions::ephemeral::DeleteAllWelcomeMessages { peer: self.peer_ref(peer)?.into() };
                tokio::spawn(async move {
                    if let Err(e) = client.invoke(&req).await {
                        crate::errlog::record(&format!("dismiss welcome messages: {e}"));
                    }
                });
            }
            Cmd::ForwardEphemeral { from, id, to } => {
                let (src, dst) = (self.peer_ref(from)?, self.peer_ref(to)?);
                let rid = jiff::Timestamp::now().as_nanosecond() as i64;
                let req = forward_ephemeral_req(src, dst, id, rid);
                let (names, loader) = (self.names.clone(), self.loader.clone());
                let title = names.lock().unwrap().get(&to).cloned().unwrap_or_default();
                tokio::spawn(async move {
                    match client.invoke(&req).await {
                        Ok(updates) => {
                            if let Some(msg_id) = outbox::sent_id(&updates, rid)
                                && let Ok(Some(m)) = client.get_messages_by_id(dst, &[msg_id]).await.map(|l| l.into_iter().flatten().next())
                            {
                                if let Some(loader) = &loader {
                                    loader.message_photo(to, &m);
                                }
                                let mut msg = convert(&m, &names);
                                msg.peer = to;
                                out.send(Ev::NewMsg(msg));
                            }
                            out.send(Ev::Notice(lf!("Переслано → {title}", "Forwarded → {title}")));
                        }
                        Err(e) => out.send(Ev::Error(lf!("Не переслано: {e}", "Not forwarded: {e}"))),
                    }
                });
            }
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_msg(id: i32) -> tl::types::EphemeralMessage {
        tl::types::EphemeralMessage {
            out: false,
            welcome_template: false,
            invert_media: false,
            noforwards: false,
            id,
            from_id: tl::types::PeerUser { user_id: 77 }.into(),
            peer_id: Some(tl::types::PeerChannel { channel_id: 900 }.into()),
            receiver_id: 1,
            top_msg_id: None,
            date: 0,
            message: "only for you".into(),
            entities: None,
            media: None,
            reply_markup: None,
            reply_to: None,
            rich_message: None,
            chat_instance: None,
            anchor_msg_id: None,
        }
    }

    #[test]
    fn group_reply_shows_in_the_group_with_the_bot_name() {
        let bot = PeerId::user_unchecked(77);
        let names: Names = std::sync::Arc::new(std::sync::Mutex::new([(bot, "Group Bot".to_owned())].into()));
        let u = tl::enums::Update::NewEphemeralMessage(tl::types::UpdateNewEphemeralMessage { message: base_msg(5).into() });
        let Some(Ev::Ephemeral(m)) = update_event(&u, &names) else { panic!("no event") };
        assert_eq!(m.peer, PeerId::channel_unchecked(900));
        assert_eq!((m.id, m.from.as_str(), m.text.as_str()), (5, "Group Bot", "only for you"));
        let gone = tl::enums::Update::DeleteEphemeralMessages(tl::types::UpdateDeleteEphemeralMessages { peer: tl::types::PeerChannel { channel_id: 900 }.into(), ids: vec![5] });
        assert!(matches!(update_event(&gone, &names), Some(Ev::EphemeralGone { ids, .. }) if ids == [5]));
    }

    #[test]
    fn welcome_message_flag_is_preserved() {
        let bot = PeerId::user_unchecked(77);
        let names: Names = std::sync::Arc::new(std::sync::Mutex::new([(bot, "Welcome Bot".to_owned())].into()));
        let mut msg = base_msg(9);
        msg.welcome_template = true;
        msg.message = "Welcome aboard".into();
        let converted = convert_ephemeral(&msg.into(), &names);
        assert!(converted.welcome);
        assert_eq!(converted.from, "Welcome Bot");
    }

    #[test]
    fn photo_key_uses_dedicated_negative_range() {
        let peer = PeerId::channel_unchecked(900);
        assert_eq!(photo_key(peer, 42), ImgKey::Photo(peer, -2_000_042));
    }

    #[test]
    fn converts_media_rich_message_noforwards_and_reply_to() {
        let bot = PeerId::user_unchecked(77);
        let names: Names = std::sync::Arc::new(std::sync::Mutex::new([(bot, "AI Bot".to_owned())].into()));
        let mut msg = base_msg(12);
        msg.message.clear();
        msg.noforwards = true;
        msg.reply_to = Some(
            tl::types::MessageReplyHeader {
                reply_to_scheduled: false,
                forum_topic: false,
                quote: false,
                reply_to_ephemeral: false,
                reply_to_msg_id: Some(33),
                reply_to_peer_id: None,
                reply_from: None,
                reply_media: None,
                reply_to_top_id: None,
                quote_text: None,
                quote_entities: None,
                quote_offset: None,
                todo_item_id: None,
                poll_option: None,
                quote_rich: None,
            }
            .into(),
        );
        msg.media = Some(
            tl::types::MessageMediaDocument {
                nopremium: false,
                spoiler: false,
                video: true,
                round: false,
                voice: false,
                document: Some(
                    tl::types::Document {
                        id: 55,
                        access_hash: 1,
                        file_reference: Vec::new(),
                        date: 0,
                        mime_type: "video/mp4".into(),
                        size: 2048,
                        thumbs: Some(vec![tl::types::PhotoSize { r#type: "m".into(), w: 320, h: 180, size: 100 }.into()]),
                        video_thumbs: None,
                        dc_id: 2,
                        attributes: vec![
                            tl::types::DocumentAttributeFilename { file_name: "clip.mp4".into() }.into(),
                            tl::types::DocumentAttributeVideo {
                                round_message: false,
                                supports_streaming: true,
                                nosound: false,
                                duration: 9.0,
                                w: 640,
                                h: 360,
                                preload_prefix_size: None,
                                video_start_ts: None,
                                video_codec: None,
                            }
                            .into(),
                        ],
                    }
                    .into(),
                ),
                alt_documents: None,
                video_cover: None,
                video_timestamp: None,
                ttl_seconds: None,
            }
            .into(),
        );
        msg.rich_message = Some(
            tl::types::RichMessage {
                rtl: false,
                part: false,
                blocks: vec![tl::types::PageBlockParagraph { text: tl::types::TextPlain { text: "Rich summary".into() }.into() }.into()],
                photos: Vec::new(),
                documents: Vec::new(),
            }
            .into(),
        );
        let converted = convert_ephemeral(&msg.into(), &names);
        assert!(converted.noforwards);
        assert!(converted.photo);
        assert_eq!(converted.reply_to, Some(33));
        assert_eq!(converted.media.as_ref().map(|m| m.title.as_str()), Some("clip.mp4"));
        assert!(converted.rich_page.is_some());
        assert_eq!(converted.snippet(), "Rich summary");
    }

    #[test]
    fn converts_webpage_media() {
        let names: Names = std::sync::Arc::new(std::sync::Mutex::new(Default::default()));
        let mut msg = base_msg(15);
        msg.media = Some(
            tl::types::MessageMediaWebPage {
                force_large_media: false,
                force_small_media: false,
                manual: false,
                safe: true,
                webpage: tl::types::WebPage {
                    has_large_media: false,
                    video_cover_photo: false,
                    id: 1,
                    url: "https://example.org".into(),
                    display_url: "example.org".into(),
                    hash: 0,
                    r#type: None,
                    site_name: Some("Example".into()),
                    title: Some("Hello World".into()),
                    description: Some("Summary".into()),
                    photo: None,
                    embed_url: None,
                    embed_type: None,
                    embed_width: None,
                    embed_height: None,
                    duration: None,
                    author: None,
                    document: None,
                    cached_page: None,
                    attributes: None,
                }
                .into(),
            }
            .into(),
        );
        let converted = convert_ephemeral(&msg.into(), &names);
        assert_eq!(converted.webpage.as_ref().map(|w| w.title.as_str()), Some("Hello World"));
        assert!(!converted.photo);
    }

    #[test]
    fn forward_ephemeral_request_sets_flag() {
        let from = PeerRef { id: PeerId::channel_unchecked(900), auth: grammers_client::session::types::PeerAuth::default() };
        let to = PeerRef { id: PeerId::user_unchecked(42), auth: grammers_client::session::types::PeerAuth::default() };
        let req = forward_ephemeral_req(from, to, 19, 999);
        assert!(req.from_ephemeral);
        assert_eq!(req.id, vec![19]);
        assert_eq!(req.random_id, vec![999]);
    }
}
