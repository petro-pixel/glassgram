//! 2026 rich messages (`message.rich_message`): the layout is converted with the Instant View
//! blocks and drawn in the bubble; its files, music and buttons are added here. Files are fetched
//! again by document id from `messages.getRichMessage`, since file references expire.

use super::instant_view::{self, IvBlock, IvButton, IvPage, IvText, Media as PageMedia};
use super::*;

/// Converts a raw `RichMessage` directly to plain text (used by the AI rich editor).
pub(super) fn plain_text_of_raw(r: &tl::types::RichMessage) -> String {
    let page = tl::types::Page { part: r.part, rtl: r.rtl, v2: true, url: String::new(), blocks: r.blocks.clone(), photos: r.photos.clone(), documents: r.documents.clone(), views: None };
    plain_text(&instant_view::convert(&page))
}

/// The layout carried by the message itself, when it has one.
pub(super) fn layout(m: &tl::enums::Message) -> Option<IvPage> {
    let tl::enums::Message::Message(x) = m else { return None };
    let tl::enums::RichMessage::Message(r) = x.rich_message.as_ref()?;
    let page = tl::types::Page { part: r.part, rtl: r.rtl, v2: true, url: String::new(), blocks: r.blocks.clone(), photos: r.photos.clone(), documents: r.documents.clone(), views: None };
    let iv = instant_view::convert(&page);
    (!iv.blocks.is_empty()).then_some(iv)
}

/// The address a button type opens, for buttons that are plain links.
pub(super) fn button_link(t: &tl::enums::InlineButtonType) -> Option<String> {
    use tl::enums::InlineButtonType as T;
    match t {
        T::Url(u) => Some(u.url.clone()),
        T::UrlAuth(u) => Some(u.url.clone()),
        T::WebView(u) => Some(u.url.clone()),
        _ => None,
    }
}

fn button(b: &tl::enums::PageButton) -> IvButton {
    use tl::enums::InlineButtonType as T;
    let tl::enums::PageButton::Button(b) = b;
    // Log-in and mini app buttons open as plain links: a rich message has no bot to ask.
    let action = match (&b.r#type, button_link(&b.r#type)) {
        (_, Some(url)) => ButtonAction::Url(url),
        (T::Callback(c), _) if !c.requires_password => ButtonAction::Callback(c.data.clone()),
        (T::Copy(c), _) => ButtonAction::Copy(c.copy_text.clone()),
        _ => ButtonAction::Other,
    };
    let style = match &b.style {
        Some(tl::enums::RichButtonStyle::Style(s)) if s.bg_primary => ButtonStyle::Primary,
        Some(tl::enums::RichButtonStyle::Style(s)) if s.bg_danger => ButtonStyle::Danger,
        Some(tl::enums::RichButtonStyle::Style(s)) if s.bg_success => ButtonStyle::Success,
        _ => ButtonStyle::Plain,
    };
    IvButton { text: instant_view::rich(&b.text).text, action, style }
}

pub(super) fn buttons(x: &tl::types::PageBlockButtonRow) -> Option<IvBlock> {
    let row: Vec<IvButton> = x.buttons.iter().map(button).filter(|b| !b.text.trim().is_empty()).collect();
    (!row.is_empty()).then_some(IvBlock::Buttons(row))
}

/// A file block: music becomes a track, anything else a file row.
pub(super) fn document(id: i64, caption: &tl::enums::PageCaption, media: &PageMedia) -> Option<IvBlock> {
    let d = media.docs.get(&id)?;
    let (caption, _) = instant_view::caption(caption);
    let mut name = String::new();
    let mut audio = None;
    for a in &d.attributes {
        match a {
            tl::enums::DocumentAttribute::Filename(f) => name = f.file_name.clone(),
            tl::enums::DocumentAttribute::Audio(a) if !a.voice => audio = Some(a),
            _ => {}
        }
    }
    let bytes = d.size.max(0) as u64;
    if let Some(a) = audio {
        let title = a.title.clone().filter(|t| !t.is_empty()).unwrap_or_else(|| name.clone());
        let info = MediaInfo { kind: MediaKind::Audio, duration: a.duration as f64, size: (0, 0), title, performer: a.performer.clone().unwrap_or_default(), waveform: Vec::new(), bytes, doc: id };
        return Some(IvBlock::Audio { id, info, caption });
    }
    let name = if name.is_empty() { l!("Файл", "File").to_owned() } else { name };
    Some(IvBlock::Document { id, name, size: human_size(bytes as usize), caption })
}

/// The plain text of the layout, for previews, search and quotes when the message has no text.
pub fn plain_text(page: &IvPage) -> String {
    fn walk(blocks: &[IvBlock], out: &mut Vec<String>) {
        for b in blocks {
            let t: Option<&IvText> = match b {
                IvBlock::Title(t) | IvBlock::Subtitle(t) | IvBlock::Kicker(t) | IvBlock::Header(t) | IvBlock::Subheader(t) | IvBlock::Paragraph(t) | IvBlock::Footer(t) => Some(t),
                IvBlock::Blockquote { text, .. } | IvBlock::Pullquote { text, .. } => Some(text),
                IvBlock::Preformatted(code) => {
                    out.push(code.clone());
                    None
                }
                IvBlock::List(items) => {
                    items.iter().for_each(|(_, b)| walk(b, out));
                    None
                }
                _ => None,
            };
            if let Some(t) = t.filter(|t| !t.is_empty()) {
                out.push(t.text.clone());
            }
        }
    }
    let mut out = Vec::new();
    walk(&page.blocks, &mut out);
    out.join("\n")
}

/// What a reply quotes: its plain text, or the text of its rich quote.
pub(super) fn quote_of_header(h: &tl::types::MessageReplyHeader) -> Option<String> {
    let plain = h.quote_text.clone().filter(|t| !t.is_empty());
    plain.or_else(|| {
        let parts: Vec<String> = h.quote_rich.as_ref()?.iter().map(|t| instant_view::rich(t).text).collect();
        Some(parts.join("\n"))
    })
}

/// The quote as rich text: the API wants `quote_rich` for replies to rich messages.
pub(super) fn quote_rich(q: &Quote) -> Vec<tl::enums::RichText> {
    vec![tl::types::TextPlain { text: q.text.clone() }.into()]
}

/// Document `doc` of rich message `id`, fetched fresh.
async fn fetch_doc(client: &Client, r: PeerRef, id: i32, doc: i64) -> Result<tl::enums::Document, String> {
    use tl::enums::messages::Messages as M;
    let answer = client.invoke(&tl::functions::messages::GetRichMessage { peer: r.into(), id }).await.map_err(|e| lf!("Не вдалося завантажити файл: {e}", "Could not load the file: {e}"))?;
    let list = match answer {
        M::Messages(m) => m.messages,
        M::Slice(m) => m.messages,
        M::ChannelMessages(m) => m.messages,
        M::NotModified(_) => Vec::new(),
    };
    list.into_iter()
        .find_map(|m| match m {
            tl::enums::Message::Message(x) if x.id == id => {
                let tl::enums::RichMessage::Message(r) = x.rich_message?;
                r.documents.into_iter().find(|d| matches!(d, tl::enums::Document::Document(d) if d.id == doc))
            }
            _ => None,
        })
        .ok_or_else(|| l!("Файл не знайдено", "File not found").to_owned())
}

fn as_media(doc: tl::enums::Document) -> Media {
    let raw = tl::types::MessageMediaDocument {
        nopremium: false,
        spoiler: false,
        video: false,
        round: false,
        voice: false,
        document: Some(doc),
        alt_documents: None,
        video_cover: None,
        video_timestamp: None,
        ttl_seconds: None,
    };
    Media::Document(grammers_client::media::Document::from_raw_media(raw))
}

/// A track into the media cache, named by its document so messages never share a file.
async fn cache_track(client: &Client, peer: PeerId, doc: i64, media: &Media) -> Result<PathBuf, String> {
    let ext = upload::media_path(peer, 0, media).extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_else(|| "bin".into());
    let path = data_dir().join("media").join(format!("rich_{doc}.{ext}"));
    if tokio::fs::metadata(&path).await.is_err() {
        let _ = tokio::fs::create_dir_all(data_dir().join("media")).await;
        let part = path.with_extension("part");
        client.download_media(media, &part).await.map_err(|e| lf!("Музика: {e}", "Music: {e}"))?;
        tokio::fs::rename(&part, &path).await.map_err(|e| e.to_string())?;
    }
    Ok(path)
}

impl Worker {
    pub(super) async fn rich_message_cmd(&mut self, cmd: Cmd) -> Result<(), String> {
        let Cmd::RichFile { peer, id, doc, track } = cmd else { return Ok(()) };
        let client = self.client()?;
        let r = self.peer_ref(peer)?;
        let out = self.out.clone();
        tokio::spawn(async move {
            let result = async {
                let media = as_media(fetch_doc(&client, r, id, doc).await?);
                match track {
                    Some(track) => cache_track(&client, peer, doc, &media).await.map(|path| Ev::MediaReady { peer, id: track, path }),
                    None => upload::save_to_downloads(&client, &media, format!("telegram_{doc}")).await.map(Ev::Downloaded),
                }
            }
            .await;
            out.send(result.unwrap_or_else(Ev::Error));
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn button_actions() {
        let text: tl::enums::RichText = tl::types::TextPlain { text: "Open".into() }.into();
        let url = tl::types::PageButton { text: text.clone(), r#type: tl::types::InlineButtonTypeUrl { url: "https://example.org".into() }.into(), style: None }.into();
        let pay = tl::types::PageButton { text, r#type: tl::enums::InlineButtonType::Buy, style: None }.into();
        let Some(IvBlock::Buttons(row)) = buttons(&tl::types::PageBlockButtonRow { align_left: false, align_center: false, align_right: false, buttons: vec![url, pay] }) else { panic!("no row") };
        assert_eq!(row[0].action, ButtonAction::Url("https://example.org".into()));
        assert_eq!(row[1].action, ButtonAction::Other);
    }
}
