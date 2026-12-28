//! 2026 rich messages (`message.rich_message`): the layout is converted with the Instant View
//! blocks and drawn in the bubble; its files, music and buttons are added here. Files are fetched
//! again by document id from `messages.getRichMessage`, since file references expire.

use super::instant_view::{self, IvBlock, IvButton, IvPage, IvText, Media as PageMedia};
use super::*;
use crate::format::Style;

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
    fn push_text(t: &IvText, out: &mut Vec<String>) {
        let clean = t.text.replace('\u{FFFC}', "");
        if !clean.trim().is_empty() {
            out.push(clean);
        }
    }
    fn walk(blocks: &[IvBlock], out: &mut Vec<String>) {
        for b in blocks {
            match b {
                IvBlock::Title(t) | IvBlock::Subtitle(t) | IvBlock::Kicker(t) | IvBlock::Header(t) | IvBlock::Subheader(t) | IvBlock::Paragraph(t) | IvBlock::Footer(t) => push_text(t, out),
                IvBlock::Blockquote { text, .. } | IvBlock::Pullquote { text, .. } => push_text(text, out),
                IvBlock::Preformatted(code) => out.push(code.clone()),
                IvBlock::List(items) => items.iter().for_each(|(_, b)| walk(b, out)),
                IvBlock::Table { title, rows, .. } => {
                    push_text(title, out);
                    for row in rows {
                        let line = row
                            .iter()
                            .map(|c| c.text.text.replace('\u{FFFC}', ""))
                            .filter(|s| !s.trim().is_empty())
                            .collect::<Vec<_>>()
                            .join(" · ");
                        if !line.is_empty() {
                            out.push(line);
                        }
                    }
                }
                IvBlock::Map { caption, .. } => push_text(caption, out),
                IvBlock::Channel { title, .. } if !title.trim().is_empty() => out.push(title.clone()),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(&page.blocks, &mut out);
    out.join("\n")
}

/// What a reply quotes (text and formatting spans): prefers `quote_rich`, else `quote_text` + `quote_entities`.
pub(super) fn quote_of_header(h: &tl::types::MessageReplyHeader) -> Option<(String, Vec<Span>)> {
    if let Some(parts) = h.quote_rich.as_ref().filter(|p| !p.is_empty()) {
        let mut text = String::new();
        let mut spans = Vec::new();
        for (i, part) in parts.iter().enumerate() {
            if i > 0 {
                text.push('\n');
            }
            let shift = text.len();
            let rich = instant_view::rich(part);
            text.push_str(&rich.text);
            spans.extend(rich.spans.into_iter().map(|s| Span { start: s.start + shift, end: s.end + shift, ..s }));
        }
        return (!text.is_empty()).then_some((text, spans));
    }
    let plain = h.quote_text.clone().filter(|t| !t.is_empty())?;
    let spans = h
        .quote_entities
        .as_deref()
        .map(|ents| format::from_entities(&plain, ents, 0))
        .unwrap_or_default();
    Some((plain, spans))
}

/// Builds a single `RichText` line from `text` and its byte-offset `spans`.
fn rich_line(text: &str, spans: &[Span]) -> tl::enums::RichText {
    if text.is_empty() {
        return tl::types::TextPlain { text: String::new() }.into();
    }
    if spans.is_empty() {
        return tl::types::TextPlain { text: text.to_owned() }.into();
    }
    let mut cuts = vec![0, text.len()];
    for s in spans {
        let a = s.start.min(text.len());
        let b = s.end.min(text.len());
        if text.is_char_boundary(a) {
            cuts.push(a);
        }
        if text.is_char_boundary(b) {
            cuts.push(b);
        }
    }
    cuts.sort_unstable();
    cuts.dedup();
    let mut parts = Vec::new();
    for w in cuts.windows(2) {
        let (a, b) = (w[0], w[1]);
        if a >= b {
            continue;
        }
        let slice = &text[a..b];
        let covering = |st: Style| spans.iter().any(|s| s.style == st && s.start <= a && s.end >= b);
        let emoji = spans.iter().find(|s| s.style == Style::CustomEmoji && s.start <= a && s.end >= b).and_then(Span::emoji_id);
        let mut node: tl::enums::RichText = match emoji {
            Some(document_id) => tl::types::TextCustomEmoji { document_id, alt: slice.to_owned() }.into(),
            None => tl::types::TextPlain { text: slice.to_owned() }.into(),
        };
        if covering(Style::Code) || covering(Style::Pre) {
            node = tl::types::TextFixed { text: node }.into();
        }
        if covering(Style::Bold) {
            node = tl::types::TextBold { text: node }.into();
        }
        if covering(Style::Italic) {
            node = tl::types::TextItalic { text: node }.into();
        }
        if covering(Style::Underline) {
            node = tl::types::TextUnderline { text: node }.into();
        }
        if covering(Style::Strike) {
            node = tl::types::TextStrike { text: node }.into();
        }
        if covering(Style::Spoiler) {
            node = tl::types::TextSpoiler { text: node }.into();
        }
        if let Some(url) = spans
            .iter()
            .find(|s| s.style == Style::Link && s.start <= a && s.end >= b)
            .and_then(|s| s.target.clone())
        {
            node = tl::types::TextUrl { text: node, url, webpage_id: 0 }.into();
        }
        parts.push(node);
    }
    match parts.len() {
        0 => tl::types::TextPlain { text: text.to_owned() }.into(),
        1 => parts.remove(0),
        _ => tl::types::TextConcat { texts: parts }.into(),
    }
}

/// The quote as rich text: the API wants `quote_rich` for replies to rich messages.
pub(super) fn quote_rich(q: &Quote) -> Vec<tl::enums::RichText> {
    let mut out = Vec::new();
    let mut start = 0;
    for line in q.text.split('\n') {
        let end = start + line.len();
        let line_spans: Vec<Span> = q
            .spans
            .iter()
            .filter(|s| s.start < end && s.end > start)
            .map(|s| Span { start: s.start.max(start) - start, end: s.end.min(end) - start, ..s.clone() })
            .collect();
        out.push(rich_line(line, &line_spans));
        start = end + 1;
    }
    out
}

/// Document `doc` of rich message `id`, fetched fresh.
pub(super) async fn fetch_doc(client: &Client, r: PeerRef, id: i32, doc: i64) -> Result<tl::enums::Document, String> {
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

    #[test]
    fn quote_rich_preserves_formatting_and_lines() {
        let text = "Hello bold link 💎\nLine strike code".to_owned();
        let span = |part: &str, style: Style, target: Option<&str>| {
            let start = text.find(part).unwrap();
            Span { start, end: start + part.len(), style, target: target.map(str::to_owned) }
        };
        let q = Quote {
            spans: vec![
                span("bold link", Style::Bold, None),
                span("link", Style::Link, Some("https://example.org")),
                span("💎", Style::CustomEmoji, Some("9001")),
                span("strike", Style::Strike, None),
                span("code", Style::Code, None),
            ],
            text,
            offset: 0,
            rich: true,
        };
        let built = quote_rich(&q);
        assert_eq!(built.len(), 2);
        let h = tl::types::MessageReplyHeader {
            reply_to_scheduled: false,
            forum_topic: false,
            quote: true,
            reply_to_ephemeral: false,
            reply_to_msg_id: Some(1),
            reply_to_peer_id: None,
            reply_from: None,
            reply_media: None,
            reply_to_top_id: None,
            quote_text: None,
            quote_entities: None,
            quote_offset: Some(0),
            todo_item_id: None,
            poll_option: None,
            quote_rich: Some(built),
        };
        let (back, spans) = quote_of_header(&h).unwrap();
        assert_eq!(back, q.text);
        let has = |part: &str, style: Style, target: Option<&str>| {
            spans.iter().any(|s| s.style == style && &back[s.start..s.end] == part && s.target.as_deref() == target)
        };
        assert!(has("bold ", Style::Bold, None));
        assert!(has("link", Style::Bold, None));
        assert!(has("link", Style::Link, Some("https://example.org")));
        assert!(has("💎", Style::CustomEmoji, Some("9001")));
        assert!(has("strike", Style::Strike, None));
        assert!(has("code", Style::Code, None));
    }

    #[test]
    fn quote_rich_overlapping_styles_and_plain_text_strips_placeholders() {
        let q = Quote {
            text: "abcdef".into(),
            offset: 0,
            spans: vec![
                Span { start: 0, end: 4, style: Style::Bold, target: None },
                Span { start: 2, end: 6, style: Style::Italic, target: None },
                Span { start: 0, end: 2, style: Style::Underline, target: None },
                Span { start: 4, end: 6, style: Style::Spoiler, target: None },
            ],
            rich: true,
        };
        let built = quote_rich(&q);
        assert_eq!(built.len(), 1);
        let back = instant_view::rich(&built[0]);
        assert_eq!(back.text, "abcdef");
        assert!(back.spans.iter().any(|s| s.style == Style::Bold && &back.text[s.start..s.end] == "cd"));
        assert!(back.spans.iter().any(|s| s.style == Style::Italic && &back.text[s.start..s.end] == "cd"));
        assert!(back.spans.iter().any(|s| s.style == Style::Underline && &back.text[s.start..s.end] == "ab"));
        assert!(back.spans.iter().any(|s| s.style == Style::Spoiler && &back.text[s.start..s.end] == "ef"));

        let page = IvPage {
            blocks: vec![
                IvBlock::Paragraph(IvText { text: "A\u{FFFC}B".into(), spans: Vec::new(), images: Vec::new() }),
                IvBlock::Channel { id: 10, title: "Rust UA".into(), username: None, participants: None },
            ],
            ..IvPage::default()
        };
        assert_eq!(plain_text(&page), "AB\nRust UA");
    }
}
