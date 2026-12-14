//! HTML widgets in bot messages (layer 233, Telegram Desktop 7.4): `messageMediaWidget` carries a
//! zlib-packed HTML page and two texts only the bot writes, the chat state and the shared state.
//! The page itself runs in the separate WebView process (`webview.rs`), never here; this side
//! unpacks it, asks the bot on the widget's behalf (`getBotWidgetQueryAnswer`), polls the shared
//! state (`getWidgetPublicData`) and turns `updateMessageWidgetData` into an event.

use std::io::Read;

use grammers_client::session::types::PeerId;
use grammers_client::tl;
use serde::{Deserialize, Serialize};

use super::{Cmd, Ev, Worker};
use crate::i18n::l;

/// The server never packs more than 32 KB of HTML; a bigger stream is not one it produced.
const MAX_HTML: u64 = 32 * 1024;
/// The longest title taken from the page's `<title>`.
const MAX_TITLE: usize = 64;
/// Shared-state poll period when the server names none (its default).
pub const DEFAULT_PERIOD: i32 = 30;

/// A widget as the bubble and the widget window need it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct WidgetInfo {
    /// Size anchors in CSS px; 0 means "auto" on that axis.
    pub width: i32,
    pub height: i32,
    /// The unpacked page. It never changes after sending.
    pub html: String,
    /// The page's `<title>`, for the card; empty when it has none.
    pub title: String,
    /// The shared state (seen in forwards too) and its hash for `getWidgetPublicData`.
    pub public_data: Option<String>,
    pub public_hash: i64,
    /// The chat state: only in the original's chat, never in a copy.
    pub chat_data: Option<String>,
    /// Set for a shared widget (a server object, like a poll): only those have a live shared state.
    pub widget_id: Option<i64>,
    /// A forwarded copy: it is told nothing about the chat it is in.
    pub is_copy: bool,
    /// The widget may ask the bot; the card shows the network marker.
    pub can_query: bool,
    /// It may also ask without a tap (the private chat with the bot).
    pub background_query: bool,
}

impl WidgetInfo {
    /// A state change from `updateMessageWidgetData` (or the demo): `None` keeps, `""` clears.
    pub fn apply(&mut self, public: Option<String>, public_hash: Option<i64>, chat: Option<String>) {
        if let Some(p) = public {
            self.public_data = (!p.is_empty()).then_some(p);
            self.public_hash = public_hash.unwrap_or(0);
        }
        // A copy never has a chat state.
        if let Some(c) = chat.filter(|_| !self.is_copy) {
            self.chat_data = (!c.is_empty()).then_some(c);
        }
    }

    fn from_tl(w: &tl::types::MessageMediaWidget) -> Option<Self> {
        let html = inflate(&w.payload)?;
        Some(Self {
            width: w.width.max(0),
            height: w.height.max(0),
            title: title(&html),
            html,
            public_data: w.public_data.clone().filter(|d| !d.is_empty()),
            public_hash: w.public_data_hash.unwrap_or(0),
            chat_data: w.chat_data.clone().filter(|d| !d.is_empty()),
            widget_id: w.widget_id,
            is_copy: w.is_copy,
            can_query: w.can_query,
            background_query: w.background_query,
        })
    }
}

/// The payload is a zlib stream (RFC 1950), not gzip: the server packs it with `gzcompress`.
fn inflate(payload: &[u8]) -> Option<String> {
    let mut html = String::new();
    flate2::read::ZlibDecoder::new(payload).take(MAX_HTML + 1).read_to_string(&mut html).ok()?;
    (html.len() as u64 <= MAX_HTML && !html.contains('\0')).then_some(html)
}

/// Text of the first `<title>`, without tags or entities beyond the common ones.
fn title(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let Some(start) = lower.find("<title").and_then(|i| lower[i..].find('>').map(|j| i + j + 1)) else { return String::new() };
    let Some(len) = lower[start..].find("</title") else { return String::new() };
    let raw = html[start..start + len].replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'");
    let text = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    text.chars().take(MAX_TITLE).collect()
}

fn media(raw: &tl::enums::Message) -> Option<&tl::types::MessageMediaWidget> {
    match raw {
        tl::enums::Message::Message(x) => match &x.media {
            Some(tl::enums::MessageMedia::Widget(w)) => Some(w),
            _ => None,
        },
        _ => None,
    }
}

/// The message's widget; `None` also for a payload that doesn't unpack (see `is_broken`).
pub(super) fn of_message(raw: &tl::enums::Message) -> Option<WidgetInfo> {
    media(raw).and_then(WidgetInfo::from_tl)
}

/// The message carries a widget (whether or not its payload unpacks).
pub(super) fn is_widget(raw: &tl::enums::Message) -> bool {
    media(raw).is_some()
}

/// What the chat list shows for a widget without a caption.
pub(super) fn label(raw: &tl::enums::Message) -> Option<&'static str> {
    media(raw).map(|_| l!("Віджет", "Widget"))
}

/// An inline result that is a widget gets a name in the list when the bot gave none.
pub(super) fn inline_title(msg: &tl::enums::BotInlineMessage, title: String) -> String {
    match msg {
        tl::enums::BotInlineMessage::Widget(_) if title.is_empty() => l!("Віджет", "Widget").to_owned(),
        _ => title,
    }
}

/// `updateMessageWidgetData`: the bot changed a widget's state. A field that is absent stays as it
/// was; an empty one was cleared.
pub(super) fn update_event(u: &tl::types::UpdateMessageWidgetData) -> Ev {
    Ev::WidgetData { peer: PeerId::from(&u.peer), id: u.msg_id, public: u.public_data.clone(), public_hash: u.public_data_hash, chat: u.chat_data.clone() }
}

/// The longest answer a bot may give a widget (bytes); a longer one is not passed on.
const MAX_ANSWER: usize = 1024;

/// The widget SDK's `WidgetRequestError` code for a failed request.
fn error_code(e: &grammers_client::InvocationError) -> String {
    match e {
        grammers_client::InvocationError::Rpc(r) if r.name.contains("TIMEOUT") => "TIMEOUT",
        grammers_client::InvocationError::Rpc(r) if r.name.contains("FLOOD") => "RATE_LIMITED",
        grammers_client::InvocationError::Rpc(r) if r.name.contains("NOT_ALLOWED") || r.name.contains("FORBIDDEN") => "NOT_ALLOWED",
        _ => "FAILED",
    }
    .into()
}

impl Worker {
    pub(super) async fn widgets_cmd(&mut self, cmd: Cmd) -> Result<(), String> {
        let client = self.client()?;
        let out = self.out.clone();
        match cmd {
            Cmd::WidgetQuery { peer, id, req, data } => {
                let r = self.peer_ref(peer)?;
                // The bot has 15 s to answer: never hold up other commands meanwhile.
                tokio::spawn(async move {
                    let query_type = tl::types::WidgetQueryTypeData { with_wallet: false }.into();
                    let call = tl::functions::messages::GetBotWidgetQueryAnswer { peer: r.into(), msg_id: id, query_type, data: data.into_bytes() };
                    let result = match client.invoke(&call).await {
                        Ok(tl::enums::messages::BotWidgetQueryAnswer::Answer(a)) if a.result.as_ref().is_none_or(|r| r.len() <= MAX_ANSWER) => Ok(a.result),
                        Ok(_) => Err("INVALID_ANSWER".into()),
                        Err(e) => Err(error_code(&e)),
                    };
                    out.send(Ev::WidgetAnswer { peer, id, req, result });
                });
            }
            Cmd::WidgetPublicData { peer, id, hash } => {
                let r = self.peer_ref(peer)?;
                tokio::spawn(async move {
                    let call = tl::functions::messages::GetWidgetPublicData { peer: r.into(), msg_id: id, hash };
                    // A failed poll only waits for the next one.
                    let (data, period) = match client.invoke(&call).await {
                        Ok(tl::enums::messages::WidgetPublicData::Data(d)) => (Some((d.hash, d.data)), d.period),
                        Ok(tl::enums::messages::WidgetPublicData::NotModified(n)) => (None, n.period),
                        Err(e) => {
                            super::log_error(&format!("widget public data: {e}"));
                            (None, DEFAULT_PERIOD)
                        }
                    };
                    out.send(Ev::WidgetPublicData { peer, id, data, period });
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
    use std::io::Write;

    fn pack(html: &str) -> Vec<u8> {
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
        let _ = z.write_all(html.as_bytes());
        z.finish().unwrap_or_default()
    }

    #[test]
    fn unpacks_zlib_and_reads_the_title() {
        let w = tl::types::MessageMediaWidget {
            is_copy: false,
            can_query: true,
            background_query: false,
            width: 320,
            height: -4,
            payload: pack("<html><head><TITLE> Weather &amp; wind </TITLE></head><body>hi</body></html>"),
            public_data: Some(String::new()),
            public_data_hash: None,
            chat_data: Some("turn:1".into()),
            widget_id: None,
        };
        let info = WidgetInfo::from_tl(&w).expect("a widget");
        assert_eq!(info.title, "Weather & wind");
        assert_eq!((info.width, info.height), (320, 0));
        assert_eq!(info.public_data, None);
        assert_eq!(info.chat_data.as_deref(), Some("turn:1"));
    }

    #[test]
    fn refuses_gzip_and_garbage() {
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        let _ = gz.write_all(b"<p>x</p>");
        assert!(inflate(&gz.finish().unwrap_or_default()).is_none());
        assert!(inflate(b"not a stream").is_none());
        assert!(inflate(&pack(&"a".repeat(MAX_HTML as usize + 1))).is_none());
    }
}
