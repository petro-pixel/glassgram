//! Instant View: the server's parsed copy of an article (`webPage.cached_page`), fetched with
//! `messages.getWebPage` and turned into blocks the UI draws, as in Telegram Desktop.

use std::collections::HashMap;

use grammers_client::media::Photo;
use grammers_client::tl;

use serde::{Deserialize, Serialize};

use super::{ButtonAction, ButtonStyle, Cmd, DocLoc, Ev, ImgKey, Loader, MediaInfo, Worker, PHOTO_PT};
use crate::format::{Span, Style};
use crate::i18n::{l, lf};

/// How many pictures of one page are fetched: long photo reports would flood the loader.
const MAX_PICTURES: usize = 60;
/// Nesting limit for lists, quotes and details inside each other.
const MAX_DEPTH: u8 = 6;

/// An inline picture inside rich text (`textImage`), fetched as `ImgKey::Page(doc_id)`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IvInlineImage {
    /// Byte range of the placeholder character in `IvText::text`.
    pub start: usize,
    pub end: usize,
    pub doc_id: i64,
    pub w: i32,
    pub h: i32,
}

/// Horizontal alignment for table cells.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum IvAlign {
    #[default]
    Left,
    Center,
    Right,
}

fn one_i32() -> i32 {
    1
}

/// One cell of an Instant View or rich message table.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct IvTableCell {
    pub text: IvText,
    #[serde(default)]
    pub header: bool,
    #[serde(default)]
    pub align: IvAlign,
    #[serde(default = "one_i32")]
    pub colspan: i32,
    #[serde(default = "one_i32")]
    pub rowspan: i32,
}

/// Text with formatting, in the same byte-offset spans as message text.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct IvText {
    pub text: String,
    pub spans: Vec<Span>,
    /// Inline images placed inside `text`, fetched as `ImgKey::Page(doc_id)`.
    #[serde(default)]
    pub images: Vec<IvInlineImage>,
}

impl IvText {
    pub fn plain(text: &str) -> Self {
        Self { text: text.to_owned(), spans: Vec::new(), images: Vec::new() }
    }

    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.images.is_empty()
    }
}

/// A related article at the end of the page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IvArticle {
    pub url: String,
    pub title: String,
    pub description: String,
    /// Picture id, arriving as `ImgKey::Page(id)`.
    pub photo: Option<i64>,
}

/// One block of the page; kinds we can't draw are dropped while converting.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum IvBlock {
    Title(IvText),
    Subtitle(IvText),
    /// The small line above the title.
    Kicker(IvText),
    AuthorDate { author: IvText, date: i64 },
    Header(IvText),
    Subheader(IvText),
    Paragraph(IvText),
    Preformatted(String),
    Footer(IvText),
    Divider,
    /// Items with their marker ("•", "1."), each a few blocks.
    List(Vec<(String, Vec<IvBlock>)>),
    Blockquote { text: IvText, caption: IvText },
    Pullquote { text: IvText, caption: IvText },
    /// A photo (or a video's cover when `video`) by id, its size and caption; `url` makes it a link.
    Media { id: i64, size: (i32, i32), video: bool, caption: IvText, credit: IvText, url: Option<String> },
    /// An embedded page or post we can't run: a link card.
    Embed { url: String, caption: IvText },
    Related { title: IvText, articles: Vec<IvArticle> },
    /// A file by document id, with its name and size.
    Document { id: i64, name: String, size: String, caption: IvText },
    /// A music file by document id: tracks of one message play as a playlist.
    Audio { id: i64, info: MediaInfo, caption: IvText },
    /// A row of buttons (`pageBlockButtonRow`).
    Buttons(Vec<IvButton>),
    /// A table (`pageBlockTable`) with header, borders, zebra stripes and spans.
    Table {
        title: IvText,
        rows: Vec<Vec<IvTableCell>>,
        #[serde(default)]
        bordered: bool,
        #[serde(default)]
        striped: bool,
        #[serde(default)]
        compact: bool,
    },
    /// A map card (`pageBlockMap`).
    Map {
        lat: f64,
        lon: f64,
        zoom: i32,
        caption: IvText,
    },
    /// A channel card (`pageBlockChannel`).
    Channel {
        id: i64,
        title: String,
        username: Option<String>,
        participants: Option<i32>,
    },
}

/// A button inside a rich message; its action comes from the sender, so it is untrusted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IvButton {
    pub text: String,
    pub action: ButtonAction,
    pub style: ButtonStyle,
}

/// A page ready to draw.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct IvPage {
    pub url: String,
    pub blocks: Vec<IvBlock>,
    pub views: Option<i32>,
    pub rtl: bool,
    /// Only the start of a rich message: the rest comes with `messages.getRichMessage`.
    #[serde(default)]
    pub part: bool,
}

/// `RichText` flattened into text and spans.
pub(super) fn rich(t: &tl::enums::RichText) -> IvText {
    let mut out = IvText::default();
    push_rich(&mut out, t, 0);
    out
}

fn push_rich(out: &mut IvText, t: &tl::enums::RichText, depth: u8) {
    use tl::enums::RichText as R;
    if depth > 32 {
        return;
    }
    let start = out.text.len();
    let (inner, style, target): (Option<&tl::enums::RichText>, Option<Style>, Option<String>) = match t {
        R::TextEmpty => return,
        R::TextPlain(x) => {
            out.text.push_str(&x.text);
            return;
        }
        R::TextConcat(x) => {
            for t in &x.texts {
                push_rich(out, t, depth + 1);
            }
            return;
        }
        R::TextMath(x) => {
            out.text.push_str(&x.source);
            out.spans.push(Span { start, end: out.text.len(), style: Style::Code, target: None });
            return;
        }
        R::TextCustomEmoji(x) => {
            let alt = if x.alt.is_empty() { "⬜" } else { x.alt.as_str() };
            out.text.push_str(alt);
            out.spans.push(Span { start, end: out.text.len(), style: Style::CustomEmoji, target: Some(x.document_id.to_string()) });
            return;
        }
        R::TextImage(x) => {
            // Object replacement char holds the slot for the inline document texture.
            out.text.push('\u{FFFC}');
            out.images.push(IvInlineImage { start, end: out.text.len(), doc_id: x.document_id, w: x.w, h: x.h });
            return;
        }
        R::TextBold(x) => (Some(&x.text), Some(Style::Bold), None),
        // Marked text is highlighted in Telegram; bold is the nearest style we have.
        R::TextMarked(x) => (Some(&x.text), Some(Style::Bold), None),
        R::TextItalic(x) => (Some(&x.text), Some(Style::Italic), None),
        R::TextUnderline(x) => (Some(&x.text), Some(Style::Underline), None),
        R::TextStrike(x) => (Some(&x.text), Some(Style::Strike), None),
        R::TextFixed(x) => (Some(&x.text), Some(Style::Code), None),
        R::TextSpoiler(x) => (Some(&x.text), Some(Style::Spoiler), None),
        R::TextUrl(x) => (Some(&x.text), Some(Style::Link), Some(x.url.clone())),
        R::TextEmail(x) => (Some(&x.text), Some(Style::Link), Some(format!("mailto:{}", x.email))),
        R::TextAutoUrl(x) => (Some(&x.text), Some(Style::Link), None),
        R::TextSubscript(x) => (Some(&x.text), None, None),
        R::TextSuperscript(x) => (Some(&x.text), None, None),
        R::TextPhone(x) => (Some(&x.text), None, None),
        R::TextAnchor(x) => (Some(&x.text), None, None),
        R::TextMention(x) => (Some(&x.text), None, None),
        R::TextHashtag(x) => (Some(&x.text), None, None),
        R::TextBotCommand(x) => (Some(&x.text), None, None),
        R::TextCashtag(x) => (Some(&x.text), None, None),
        R::TextAutoEmail(x) => (Some(&x.text), None, None),
        R::TextAutoPhone(x) => (Some(&x.text), None, None),
        R::TextBankCard(x) => (Some(&x.text), None, None),
        R::TextMentionName(x) => (Some(&x.text), None, None),
        R::TextDate(x) => (Some(&x.text), None, None),
        R::TextDiff(x) => (Some(&x.text), None, None),
        // Only link buttons work inside text; the rest read as their label.
        R::TextButton(x) => match super::rich_message::button_link(&x.r#type) {
            Some(url) => (Some(&x.text), Some(Style::Link), Some(url)),
            None => (Some(&x.text), None, None),
        },
        R::TextTonAddress(x) => (Some(&x.text), None, None),
    };
    if let Some(inner) = inner {
        push_rich(out, inner, depth + 1);
    }
    // An auto-detected link points at its own text.
    let target = match (style, target) {
        (Some(Style::Link), None) => Some(out.text[start..].to_owned()),
        (_, t) => t,
    };
    if let Some(style) = style
        && out.text.len() > start
    {
        out.spans.push(Span { start, end: out.text.len(), style, target });
    }
}

/// The page's photos and documents by id, for blocks that refer to them.
pub(super) struct Media<'a> {
    photos: HashMap<i64, &'a tl::types::Photo>,
    pub(super) docs: HashMap<i64, &'a tl::types::Document>,
}

impl Media<'_> {
    fn photo_size(&self, id: i64) -> Option<(i32, i32)> {
        let p = self.photos.get(&id)?;
        p.sizes.iter().filter_map(size_of).max_by_key(|(w, h)| w * h)
    }

    fn video_size(&self, id: i64) -> (i32, i32) {
        self.docs
            .get(&id)
            .and_then(|d| {
                d.attributes.iter().find_map(|a| match a {
                    tl::enums::DocumentAttribute::Video(v) => Some((v.w, v.h)),
                    _ => None,
                })
            })
            .unwrap_or((640, 360))
    }
}

fn size_of(s: &tl::enums::PhotoSize) -> Option<(i32, i32)> {
    match s {
        tl::enums::PhotoSize::Size(s) => Some((s.w, s.h)),
        tl::enums::PhotoSize::Progressive(s) => Some((s.w, s.h)),
        tl::enums::PhotoSize::PhotoCachedSize(s) => Some((s.w, s.h)),
        _ => None,
    }
}

pub(super) fn caption(c: &tl::enums::PageCaption) -> (IvText, IvText) {
    let tl::enums::PageCaption::Caption(c) = c;
    (rich(&c.text), rich(&c.credit))
}

/// Converts the page; unknown or empty blocks are skipped.
pub(super) fn convert(page: &tl::types::Page) -> IvPage {
    let media = Media {
        photos: page.photos.iter().filter_map(|p| match p {
            tl::enums::Photo::Photo(p) => Some((p.id, p)),
            _ => None,
        }).collect(),
        docs: page.documents.iter().filter_map(|d| match d {
            tl::enums::Document::Document(d) => Some((d.id, d)),
            _ => None,
        }).collect(),
    };
    let mut blocks = Vec::new();
    for b in &page.blocks {
        push_block(&mut blocks, b, &media, 0);
    }
    IvPage { url: page.url.clone(), blocks, views: page.views, rtl: page.rtl, part: page.part }
}

fn push_block(out: &mut Vec<IvBlock>, b: &tl::enums::PageBlock, media: &Media, depth: u8) {
    use tl::enums::PageBlock as B;
    if depth > MAX_DEPTH {
        return;
    }
    let text = |t: &tl::enums::RichText, f: fn(IvText) -> IvBlock| {
        let t = rich(t);
        (!t.is_empty()).then(|| f(t))
    };
    let block = match b {
        B::Title(x) => text(&x.text, IvBlock::Title),
        B::Subtitle(x) => text(&x.text, IvBlock::Subtitle),
        B::Kicker(x) => text(&x.text, IvBlock::Kicker),
        B::AuthorDate(x) => Some(IvBlock::AuthorDate { author: rich(&x.author), date: x.published_date as i64 }),
        B::Header(x) => text(&x.text, IvBlock::Header),
        B::Heading1(x) => text(&x.text, IvBlock::Header),
        B::Heading2(x) => text(&x.text, IvBlock::Header),
        B::Subheader(x) => text(&x.text, IvBlock::Subheader),
        B::Heading3(x) => text(&x.text, IvBlock::Subheader),
        B::Heading4(x) => text(&x.text, IvBlock::Subheader),
        B::Heading5(x) => text(&x.text, IvBlock::Subheader),
        B::Heading6(x) => text(&x.text, IvBlock::Subheader),
        B::Paragraph(x) => text(&x.text, IvBlock::Paragraph),
        B::Thinking(x) => text(&x.text, IvBlock::Paragraph),
        B::Footer(x) => text(&x.text, IvBlock::Footer),
        B::Preformatted(x) => Some(IvBlock::Preformatted(rich(&x.text).text)),
        B::Math(x) => Some(IvBlock::Preformatted(x.source.clone())),
        B::Divider => Some(IvBlock::Divider),
        B::List(x) => Some(list(x, media, depth)),
        B::OrderedList(x) => Some(ordered_list(x, media, depth)),
        B::Blockquote(x) => Some(IvBlock::Blockquote { text: rich(&x.text), caption: rich(&x.caption) }),
        B::BlockquoteBlocks(x) => {
            // Paragraphs of a quote joined into one, so it keeps a single bar.
            let mut t = IvText::default();
            for b in children(&x.blocks, media, depth) {
                if let IvBlock::Paragraph(p) = b {
                    if !t.text.is_empty() {
                        t.text.push_str("\n\n");
                    }
                    let shift = t.text.len();
                    t.text.push_str(&p.text);
                    t.spans.extend(p.spans.into_iter().map(|s| Span { start: s.start + shift, end: s.end + shift, ..s }));
                    t.images.extend(p.images.into_iter().map(|im| IvInlineImage { start: im.start + shift, end: im.end + shift, ..im }));
                }
            }
            Some(IvBlock::Blockquote { text: t, caption: rich(&x.caption) })
        }
        B::Pullquote(x) => Some(IvBlock::Pullquote { text: rich(&x.text), caption: rich(&x.caption) }),
        B::Photo(x) => media.photo_size(x.photo_id).map(|size| {
            let (caption, credit) = caption(&x.caption);
            IvBlock::Media { id: x.photo_id, size, video: false, caption, credit, url: x.url.clone() }
        }),
        B::Video(x) => {
            let (caption, credit) = caption(&x.caption);
            Some(IvBlock::Media { id: x.video_id, size: media.video_size(x.video_id), video: true, caption, credit, url: None })
        }
        B::Cover(x) => {
            push_block(out, &x.cover, media, depth + 1);
            None
        }
        B::Collage(x) => {
            out.extend(children(&x.items, media, depth));
            caption_block(&x.caption)
        }
        B::Slideshow(x) => {
            out.extend(children(&x.items, media, depth));
            caption_block(&x.caption)
        }
        B::Details(x) => {
            out.extend(text(&x.title, IvBlock::Subheader));
            out.extend(children(&x.blocks, media, depth));
            None
        }
        B::Embed(x) => x.url.clone().filter(|u| !u.is_empty()).map(|url| IvBlock::Embed { url, caption: caption(&x.caption).0 }),
        B::EmbedPost(x) => {
            if !x.author.is_empty() {
                out.push(IvBlock::Subheader(IvText::plain(&x.author)));
            }
            out.extend(children(&x.blocks, media, depth));
            (!x.url.is_empty()).then(|| IvBlock::Embed { url: x.url.clone(), caption: caption(&x.caption).0 })
        }
        B::RelatedArticles(x) => {
            let articles: Vec<IvArticle> = x.articles.iter().map(|a| {
                let tl::enums::PageRelatedArticle::Article(a) = a;
                IvArticle {
                    url: a.url.clone(),
                    title: a.title.clone().unwrap_or_else(|| a.url.clone()),
                    description: a.description.clone().unwrap_or_default(),
                    photo: a.photo_id.filter(|id| media.photos.contains_key(id)),
                }
            }).collect();
            (!articles.is_empty()).then(|| IvBlock::Related { title: rich(&x.title), articles })
        }
        B::Table(x) => table(x),
        B::Map(x) => map(x),
        B::Channel(x) => channel(x),
        B::Document(x) => super::rich_message::document(x.document_id, &x.caption, media),
        B::Audio(x) => super::rich_message::document(x.audio_id, &x.caption, media),
        B::ButtonRow(x) => super::rich_message::buttons(x),
        // Anchors and anything newer are skipped.
        _ => None,
    };
    out.extend(block);
}

/// The plain text of a list item or table cell, as a paragraph unless empty.
fn paragraph(t: &tl::enums::RichText) -> Option<IvBlock> {
    let t = rich(t);
    (!t.is_empty()).then_some(IvBlock::Paragraph(t))
}

fn list(x: &tl::types::PageBlockList, media: &Media, depth: u8) -> IvBlock {
    let items = x.items.iter().map(|it| {
        let blocks = match it {
            tl::enums::PageListItem::Text(t) => paragraph(&t.text).into_iter().collect(),
            tl::enums::PageListItem::Blocks(t) => children(&t.blocks, media, depth),
        };
        ("•".to_owned(), blocks)
    });
    IvBlock::List(items.collect())
}

fn ordered_list(x: &tl::types::PageBlockOrderedList, media: &Media, depth: u8) -> IvBlock {
    let first = x.start.unwrap_or(1);
    let n = x.items.len() as i32;
    let items = x.items.iter().enumerate().map(|(i, it)| {
        let i = i as i32;
        let auto = if x.reversed { first + n - 1 - i } else { first + i };
        let (num, blocks) = match it {
            tl::enums::PageListOrderedItem::Text(t) => (t.num.clone(), paragraph(&t.text).into_iter().collect()),
            tl::enums::PageListOrderedItem::Blocks(t) => (t.num.clone(), children(&t.blocks, media, depth)),
        };
        (format!("{}.", num.unwrap_or_else(|| auto.to_string())), blocks)
    });
    IvBlock::List(items.collect())
}

/// Structured table preserving style flags, alignment, and cell spans.
fn table(x: &tl::types::PageBlockTable) -> Option<IvBlock> {
    let title = rich(&x.title);
    let rows: Vec<Vec<IvTableCell>> = x
        .rows
        .iter()
        .map(|row| {
            let tl::enums::PageTableRow::Row(row) = row;
            row.cells
                .iter()
                .map(|c| {
                    let tl::enums::PageTableCell::Cell(c) = c;
                    let align = if c.align_right {
                        IvAlign::Right
                    } else if c.align_center {
                        IvAlign::Center
                    } else {
                        IvAlign::Left
                    };
                    IvTableCell {
                        text: c.text.as_ref().map(rich).unwrap_or_default(),
                        header: c.header,
                        align,
                        colspan: c.colspan.unwrap_or(1).max(1),
                        rowspan: c.rowspan.unwrap_or(1).max(1),
                    }
                })
                .collect()
        })
        .collect();
    if rows.is_empty() && title.is_empty() {
        return None;
    }
    Some(IvBlock::Table { title, rows, bordered: x.bordered, striped: x.striped, compact: x.compact })
}

fn map(x: &tl::types::PageBlockMap) -> Option<IvBlock> {
    let tl::enums::GeoPoint::Point(g) = &x.geo else { return None };
    Some(IvBlock::Map { lat: g.lat, lon: g.long, zoom: x.zoom.clamp(1, 20), caption: caption(&x.caption).0 })
}

fn channel(x: &tl::types::PageBlockChannel) -> Option<IvBlock> {
    let tl::enums::Chat::Channel(c) = &x.channel else { return None };
    Some(IvBlock::Channel {
        id: c.id,
        title: c.title.clone(),
        username: c.username.clone().filter(|u| !u.is_empty()),
        participants: c.participants_count,
    })
}

fn children(blocks: &[tl::enums::PageBlock], media: &Media, depth: u8) -> Vec<IvBlock> {
    let mut out = Vec::new();
    for b in blocks {
        push_block(&mut out, b, media, depth + 1);
    }
    out
}

fn caption_block(c: &tl::enums::PageCaption) -> Option<IvBlock> {
    let (text, _) = caption(c);
    (!text.is_empty()).then(|| IvBlock::Footer(text))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PicKind {
    Photo,
    Video,
    Inline,
}

fn text_images(t: &IvText, out: &mut Vec<(i64, PicKind)>) {
    out.extend(t.images.iter().map(|im| (im.doc_id, PicKind::Inline)));
}

/// Ids of pictures and inline images the blocks show, in order.
fn pictures(blocks: &[IvBlock], out: &mut Vec<(i64, PicKind)>) {
    for b in blocks {
        match b {
            IvBlock::Title(t)
            | IvBlock::Subtitle(t)
            | IvBlock::Kicker(t)
            | IvBlock::AuthorDate { author: t, .. }
            | IvBlock::Header(t)
            | IvBlock::Subheader(t)
            | IvBlock::Paragraph(t)
            | IvBlock::Footer(t) => text_images(t, out),
            IvBlock::Blockquote { text, caption } | IvBlock::Pullquote { text, caption } => {
                text_images(text, out);
                text_images(caption, out);
            }
            IvBlock::Media { id, video, caption, credit, .. } => {
                out.push((*id, if *video { PicKind::Video } else { PicKind::Photo }));
                text_images(caption, out);
                text_images(credit, out);
            }
            IvBlock::Embed { caption, .. }
            | IvBlock::Document { caption, .. }
            | IvBlock::Audio { caption, .. }
            | IvBlock::Map { caption, .. } => text_images(caption, out),
            IvBlock::List(items) => items.iter().for_each(|(_, b)| pictures(b, out)),
            IvBlock::Related { title, articles } => {
                text_images(title, out);
                out.extend(articles.iter().filter_map(|a| a.photo.map(|id| (id, PicKind::Photo))));
            }
            IvBlock::Table { title, rows, .. } => {
                text_images(title, out);
                for row in rows {
                    for cell in row {
                        text_images(&cell.text, out);
                    }
                }
            }
            IvBlock::Preformatted(_) | IvBlock::Divider | IvBlock::Buttons(_) | IvBlock::Channel { .. } => {}
        }
    }
}

fn best_doc_thumb(d: &tl::types::Document) -> Option<String> {
    d.thumbs
        .iter()
        .flatten()
        .filter_map(|t| match t {
            tl::enums::PhotoSize::Size(s) => Some((s.w, s.r#type.clone())),
            tl::enums::PhotoSize::Progressive(s) => Some((s.w, s.r#type.clone())),
            _ => None,
        })
        .max_by_key(|t| t.0)
        .map(|t| t.1)
}

/// Starts downloading the page's pictures: photos by their best size, videos by their cover,
/// and inline documents either whole (for images / `.tgs`) or by their largest thumbnail.
pub(super) fn load_pictures(loader: &Loader, page: &tl::types::Page, iv: &IvPage) {
    let mut ids = Vec::new();
    pictures(&iv.blocks, &mut ids);
    for (id, kind) in ids.into_iter().take(MAX_PICTURES) {
        match kind {
            PicKind::Video => {
                let doc = page.documents.iter().find_map(|d| match d {
                    tl::enums::Document::Document(d) if d.id == id => Some(d),
                    _ => None,
                });
                if let (Some(doc), Some(thumb)) = (doc, doc.and_then(best_doc_thumb)) {
                    loader.fetch(ImgKey::Page(id), format!("iv{id}.jpg"), PHOTO_PT, DocLoc { doc: doc.clone(), thumb });
                }
            }
            PicKind::Inline => {
                let doc = page.documents.iter().find_map(|d| match d {
                    tl::enums::Document::Document(d) if d.id == id => Some(d),
                    _ => None,
                });
                if let Some(doc) = doc {
                    let whole = (doc.mime_type.starts_with("image/") && doc.size <= 2 * 1024 * 1024)
                        || doc.mime_type == "application/x-tgsticker";
                    let thumb = if whole { Some(String::new()) } else { best_doc_thumb(doc) };
                    if let Some(thumb) = thumb {
                        loader.fetch(ImgKey::Page(id), format!("iv{id}.jpg"), PHOTO_PT, DocLoc { doc: doc.clone(), thumb });
                    }
                }
            }
            PicKind::Photo => {
                if let Some(photo) = page.photos.iter().find(|p| matches!(p, tl::enums::Photo::Photo(p) if p.id == id)) {
                    loader.page_photo(ImgKey::Page(id), format!("iv{id}.jpg"), Photo::from_raw(photo.clone()));
                }
            }
        }
    }
}

/// Whether the message carries a rich layout.
pub(super) fn has_rich(m: &tl::enums::Message) -> bool {
    matches!(m, tl::enums::Message::Message(x) if x.rich_message.is_some())
}

/// The rich layout of message `id` in a `getRichMessage` answer, as a page the reader can draw.
fn rich_page(answer: tl::enums::messages::Messages, id: i32, key: &str) -> Option<tl::types::Page> {
    use tl::enums::messages::Messages as M;
    let list = match answer {
        M::Messages(m) => m.messages,
        M::Slice(m) => m.messages,
        M::ChannelMessages(m) => m.messages,
        M::NotModified(_) => Vec::new(),
    };
    list.into_iter().find_map(|m| match m {
        tl::enums::Message::Message(x) if x.id == id => {
            let tl::enums::RichMessage::Message(r) = x.rich_message?;
            Some(tl::types::Page { part: r.part, rtl: r.rtl, v2: true, url: key.to_owned(), blocks: r.blocks, photos: r.photos, documents: r.documents, views: None })
        }
        _ => None,
    })
}

impl Worker {
    fn rich_message(&self, peer: grammers_client::session::types::PeerId, id: i32, key: String) -> Result<(), String> {
        let client = self.client()?;
        let r = self.peer_ref(peer)?;
        let (out, loader) = (self.out.clone(), self.loader.clone());
        tokio::spawn(async move {
            let result = match client.invoke(&tl::functions::messages::GetRichMessage { peer: r.into(), id }).await {
                Ok(answer) => match rich_page(answer, id, &key) {
                    Some(page) => {
                        let iv = convert(&page);
                        if let Some(loader) = &loader {
                            load_pictures(loader, &page, &iv);
                        }
                        Ok(iv)
                    }
                    None => Err(l!("Сервер не повернув вміст повідомлення", "The server returned no message content").to_owned()),
                },
                Err(e) => Err(lf!("Не вдалося завантажити повідомлення: {e}", "Could not load the message: {e}")),
            };
            out.send(Ev::InstantView { url: key, result });
        });
        Ok(())
    }

    pub(super) async fn instant_view_cmd(&mut self, cmd: Cmd) -> Result<(), String> {
        let url = match cmd {
            Cmd::InstantView { url } => url,
            Cmd::RichMessage { peer, id, key } => return self.rich_message(peer, id, key),
            _ => return Ok(()),
        };
        let client = self.client()?;
        let (out, loader) = (self.out.clone(), self.loader.clone());
        tokio::spawn(async move {
            let req = tl::functions::messages::GetWebPage { url: url.clone(), hash: 0 };
            let result = match client.invoke(&req).await {
                Ok(tl::enums::messages::WebPage::Page(w)) => match w.webpage {
                    tl::enums::WebPage::Page(tl::types::WebPage { cached_page: Some(tl::enums::Page::Page(page)), .. }) => {
                        let iv = convert(&page);
                        if let Some(loader) = &loader {
                            load_pictures(loader, &page, &iv);
                        }
                        Ok(iv)
                    }
                    tl::enums::WebPage::Pending(_) => Err(l!("Сторінку ще готують, спробуйте трохи пізніше", "The page is still being prepared, try again a bit later").to_owned()),
                    _ => Err(l!("Для цієї сторінки немає миттєвого перегляду", "This page has no Instant View").to_owned()),
                },
                Err(e) => Err(lf!("Не вдалося завантажити статтю: {e}", "Could not load the article: {e}")),
            };
            out.send(Ev::InstantView { url, result });
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(s: &str) -> tl::enums::RichText {
        tl::types::TextPlain { text: s.into() }.into()
    }

    #[test]
    fn rich_text_spans() {
        let link: tl::enums::RichText = tl::types::TextUrl { text: plain("the docs"), url: "https://docs.rs".into(), webpage_id: 0 }.into();
        let t: tl::enums::RichText = tl::types::TextConcat { texts: vec![plain("Read "), tl::types::TextBold { text: link }.into(), plain(" now")] }.into();
        let r = rich(&t);
        assert_eq!(r.text, "Read the docs now");
        assert!(r.spans.iter().any(|s| s.style == Style::Link && s.target.as_deref() == Some("https://docs.rs") && &r.text[s.start..s.end] == "the docs"));
        assert!(r.spans.iter().any(|s| s.style == Style::Bold && (s.start, s.end) == (5, 13)));
    }

    #[test]
    fn blocks_and_unknown() {
        let caption = tl::types::PageCaption { text: plain("c"), credit: tl::enums::RichText::TextEmpty }.into();
        let item = tl::types::PageListOrderedItemText { checkbox: false, checked: false, num: None, text: plain("one"), value: None, r#type: None }.into();
        let page = tl::types::Page {
            part: false,
            rtl: false,
            v2: true,
            url: "https://telegra.ph/a".into(),
            blocks: vec![
                tl::types::PageBlockTitle { text: plain("Title") }.into(),
                tl::enums::PageBlock::Unsupported,
                tl::types::PageBlockParagraph { text: tl::enums::RichText::TextEmpty }.into(),
                tl::types::PageBlockOrderedList { reversed: false, items: vec![item], start: Some(3), r#type: None }.into(),
                tl::types::PageBlockPhoto { spoiler: false, photo_id: 7, caption, url: None, webpage_id: None }.into(),
            ],
            photos: Vec::new(),
            documents: Vec::new(),
            views: Some(5),
        };
        let iv = convert(&page);
        // The empty paragraph, the unsupported block and the photo missing from `photos` are dropped.
        assert_eq!(iv.blocks.len(), 2);
        assert_eq!(iv.blocks[0], IvBlock::Title(IvText::plain("Title")));
        assert!(matches!(&iv.blocks[1], IvBlock::List(items) if items[0].0 == "3."));
        assert_eq!(iv.views, Some(5));
    }

    #[test]
    fn custom_emoji_and_inline_image() {
        let t: tl::enums::RichText = tl::types::TextConcat {
            texts: vec![
                tl::types::TextCustomEmoji { document_id: 111, alt: "💎".into() }.into(),
                plain(" "),
                tl::types::TextCustomEmoji { document_id: 222, alt: String::new() }.into(),
                plain(" "),
                tl::types::TextImage { document_id: 333, w: 32, h: 24 }.into(),
            ],
        }
        .into();
        let r = rich(&t);
        assert_eq!(r.text, "💎 ⬜ \u{FFFC}");
        assert_eq!(r.spans.len(), 2);
        assert_eq!((r.spans[0].style, r.spans[0].emoji_id(), &r.text[r.spans[0].start..r.spans[0].end]), (Style::CustomEmoji, Some(111), "💎"));
        assert_eq!((r.spans[1].style, r.spans[1].emoji_id(), &r.text[r.spans[1].start..r.spans[1].end]), (Style::CustomEmoji, Some(222), "⬜"));
        assert_eq!(r.images, vec![IvInlineImage { start: r.text.len() - '\u{FFFC}'.len_utf8(), end: r.text.len(), doc_id: 333, w: 32, h: 24 }]);

        let page = IvPage { blocks: vec![IvBlock::Paragraph(r)], ..IvPage::default() };
        let mut pics = Vec::new();
        pictures(&page.blocks, &mut pics);
        assert_eq!(pics, vec![(333, PicKind::Inline)]);
    }

    fn test_channel(id: i64, title: &str, username: Option<&str>, participants_count: Option<i32>) -> tl::types::Channel {
        tl::types::Channel {
            creator: false,
            left: false,
            broadcast: true,
            verified: false,
            megagroup: false,
            restricted: false,
            signatures: false,
            min: false,
            scam: false,
            has_link: false,
            has_geo: false,
            slowmode_enabled: false,
            call_active: false,
            call_not_empty: false,
            fake: false,
            gigagroup: false,
            noforwards: false,
            join_to_send: false,
            join_request: false,
            forum: false,
            stories_hidden: false,
            stories_hidden_min: false,
            stories_unavailable: false,
            signature_profiles: false,
            autotranslation: false,
            broadcast_messages_allowed: false,
            monoforum: false,
            forum_tabs: false,
            id,
            access_hash: Some(42),
            title: title.to_owned(),
            username: username.map(str::to_owned),
            photo: tl::enums::ChatPhoto::Empty,
            date: 0,
            restriction_reason: None,
            admin_rights: None,
            banned_rights: None,
            default_banned_rights: None,
            participants_count,
            usernames: None,
            stories_max_id: None,
            color: None,
            profile_color: None,
            emoji_status: None,
            level: None,
            subscription_until_date: None,
            bot_verification_icon: None,
            send_paid_messages_stars: None,
            forum_sidebar: false,
            in_news: false,
            pinned_msg_id: None,
            linked_monoforum_id: None,
            linked_community_id: None,
        }
    }

    #[test]
    fn converts_table_map_and_channel() {
        let cell = |text: &str, header, align_center, align_right, colspan, rowspan| {
            tl::types::PageTableCell {
                header,
                align_center,
                align_right,
                valign_middle: false,
                valign_bottom: false,
                text: Some(plain(text)),
                colspan,
                rowspan,
            }
            .into()
        };
        let caption: tl::enums::PageCaption = tl::types::PageCaption { text: plain("Kyiv center"), credit: tl::enums::RichText::TextEmpty }.into();
        let page = tl::types::Page {
            part: false,
            rtl: false,
            v2: true,
            url: String::new(),
            blocks: vec![
                tl::types::PageBlockTable {
                    bordered: true,
                    striped: true,
                    compact: false,
                    title: plain("Stats"),
                    rows: vec![
                        tl::types::PageTableRow { cells: vec![cell("Name", true, false, false, Some(2), None), cell("Score", true, false, true, None, Some(2))] }.into(),
                        tl::types::PageTableRow { cells: vec![cell("A", false, true, false, None, None), cell("B", false, false, false, None, None)] }.into(),
                    ],
                }
                .into(),
                tl::types::PageBlockMap {
                    geo: tl::types::GeoPoint { long: 30.5234, lat: 50.4501, access_hash: 1, accuracy_radius: None }.into(),
                    zoom: 12,
                    w: 600,
                    h: 300,
                    caption: caption.clone(),
                }
                .into(),
                tl::types::PageBlockMap { geo: tl::enums::GeoPoint::Empty, zoom: 12, w: 600, h: 300, caption }.into(),
                tl::types::PageBlockChannel { channel: test_channel(10, "Rust Ukraine", Some("rust_ukraine"), Some(1240)).into() }.into(),
                tl::types::PageBlockChannel { channel: tl::enums::Chat::Empty(tl::types::ChatEmpty { id: 9 }).into() }.into(),
            ],
            photos: Vec::new(),
            documents: Vec::new(),
            views: None,
        };
        let iv = convert(&page);
        assert_eq!(iv.blocks.len(), 3);
        match &iv.blocks[0] {
            IvBlock::Table { title, rows, bordered, striped, compact } => {
                assert_eq!(title.text, "Stats");
                assert!(*bordered && *striped && !*compact);
                assert_eq!((rows[0][0].header, rows[0][0].colspan, rows[0][0].rowspan), (true, 2, 1));
                assert_eq!((rows[0][1].align, rows[0][1].rowspan), (IvAlign::Right, 2));
                assert_eq!(rows[1][0].align, IvAlign::Center);
            }
            other => panic!("expected table, got {other:?}"),
        }
        assert_eq!(
            iv.blocks[1],
            IvBlock::Map { lat: 50.4501, lon: 30.5234, zoom: 12, caption: IvText::plain("Kyiv center") }
        );
        assert_eq!(
            iv.blocks[2],
            IvBlock::Channel { id: 10, title: "Rust Ukraine".into(), username: Some("rust_ukraine".into()), participants: Some(1240) }
        );
    }

    #[test]
    fn serde_defaults_keep_old_cache_working() {
        let old: IvText = serde_json::from_str(r#"{"text":"hi","spans":[]}"#).unwrap();
        assert!(old.images.is_empty());
        let cell: IvTableCell = serde_json::from_str(r#"{"text":{"text":"x","spans":[]}}"#).unwrap();
        assert_eq!((cell.header, cell.align, cell.colspan, cell.rowspan), (false, IvAlign::Left, 1, 1));
    }
}
