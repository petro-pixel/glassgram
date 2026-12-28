//! Demo rich message: the "Tech News" long read as a rich layout in its bubble, with a picture,
//! custom emoji, a table, a map card, a channel card, two tracks that play as a playlist (the
//! demo music's melodies), a file and a row of buttons.

use crate::app::App;
use crate::backend::{ButtonAction, ButtonStyle, Cmd, Ev, IvAlign, IvBlock, IvButton, IvPage, IvTableCell, IvText};
use crate::format::{Span, Style};
use crate::i18n::l;

/// Demo music tracks reused here: their documents are the rich message's tracks.
const TRACKS: [i32; 2] = [63, 64];
const PDF: i64 = 9_101;

fn linked(text: &str, part: &str, url: &str) -> IvText {
    let spans = text.find(part).map(|start| Span { start, end: start + part.len(), style: Style::Link, target: Some(url.into()) }).into_iter().collect();
    IvText { text: text.into(), spans, images: Vec::new() }
}

fn with_emoji(text: &str, marks: &[(&str, i64)]) -> IvText {
    let spans = marks
        .iter()
        .filter_map(|(part, id)| {
            let start = text.find(part)?;
            Some(Span { start, end: start + part.len(), style: Style::CustomEmoji, target: Some(id.to_string()) })
        })
        .collect();
    IvText { text: text.into(), spans, images: Vec::new() }
}

fn cell(text: &str, header: bool, align: IvAlign, colspan: i32) -> IvTableCell {
    IvTableCell { text: IvText::plain(text), header, align, colspan, rowspan: 1 }
}

pub(super) fn page(url: &str, cover: i64) -> IvPage {
    let t = IvText::plain;
    let mut blocks = vec![
        IvBlock::Kicker(with_emoji("LONG READ ⭐", &[("⭐", 9003)])),
        IvBlock::Title(with_emoji("Glass interfaces, ten years later 💎", &[("💎", 9001)])),
        IvBlock::Paragraph(linked("Blur, refraction and contrast: what changed since the first translucent desktops. The whole story is in the full article.", "the full article", url)),
        IvBlock::Media { id: cover, size: (1280, 720), video: false, caption: t("A glass panel over a busy wallpaper."), credit: IvText::default(), url: None },
        IvBlock::Table {
            title: t("Material properties"),
            bordered: true,
            striped: true,
            compact: false,
            rows: vec![
                vec![cell("Layer", true, IvAlign::Left, 1), cell("Blur", true, IvAlign::Center, 1), cell("Opacity", true, IvAlign::Right, 1)],
                vec![cell("Header", false, IvAlign::Left, 1), cell("24 px", false, IvAlign::Center, 1), cell("72%", false, IvAlign::Right, 1)],
                vec![cell("Composer", false, IvAlign::Left, 1), cell("20 px", false, IvAlign::Center, 1), cell("68%", false, IvAlign::Right, 1)],
                vec![cell("Bubbles", false, IvAlign::Left, 1), cell("Light tint", false, IvAlign::Center, 2)],
            ],
        },
        IvBlock::Map { lat: 50.4501, lon: 30.5234, zoom: 12, caption: t("Design studio location — Kyiv") },
        IvBlock::Channel { id: 10, title: "Rust Ukraine".into(), username: Some("rust_ukraine".into()), participants: Some(1_240) },
        IvBlock::Subheader(t("Listen while you read")),
    ];
    blocks.extend(TRACKS.iter().filter_map(|&id| Some(IvBlock::Audio { id: super::music::info(id)?.doc, info: super::music::info(id)?, caption: IvText::default() })));
    blocks.extend([
        IvBlock::Document { id: PDF, name: "glass-guidelines.pdf".into(), size: "2.4 MB".into(), caption: t("The design code, as a printable file") },
        IvBlock::Blockquote { text: t("The best glass is the one you don't notice until you need it."), caption: IvText::default() },
        IvBlock::Buttons(vec![
            IvButton { text: "Read on Telegraph".into(), action: ButtonAction::Url(url.into()), style: ButtonStyle::Primary },
            IvButton { text: "Copy link".into(), action: ButtonAction::Copy(url.into()), style: ButtonStyle::Plain },
        ]),
    ]);
    IvPage { url: String::new(), blocks, views: None, rtl: false, part: false }
}

fn translate_text(t: &IvText, to: &str) -> IvText {
    if t.is_empty() {
        return t.clone();
    }
    let text = match (to, t.text.as_str()) {
        ("uk", "Glass interfaces, ten years later 💎") => "Скляні інтерфейси, десять років по тому 💎".into(),
        ("uk", "LONG READ ⭐") => "ДОВГИЙ ТЕКСТ ⭐".into(),
        ("uk", "Material properties") => "Властивості матеріалу".into(),
        ("uk", "Listen while you read") => "Слухайте під час читання".into(),
        ("uk", "Design studio location — Kyiv") => "Локація дизайн-студії — Київ".into(),
        ("uk", "The best glass is the one you don't notice until you need it.") => "Найкраще скло — те, якого не помічаєш, доки воно не потрібне.".into(),
        _ => format!("[{to}] {}", t.text),
    };
    let spans = if text.len() == t.text.len() { t.spans.clone() } else { Vec::new() };
    IvText { text, spans, images: Vec::new() }
}

fn translate_blocks(blocks: &[IvBlock], to: &str) -> Vec<IvBlock> {
    blocks
        .iter()
        .map(|b| match b {
            IvBlock::Title(t) => IvBlock::Title(translate_text(t, to)),
            IvBlock::Subtitle(t) => IvBlock::Subtitle(translate_text(t, to)),
            IvBlock::Kicker(t) => IvBlock::Kicker(translate_text(t, to)),
            IvBlock::Header(t) => IvBlock::Header(translate_text(t, to)),
            IvBlock::Subheader(t) => IvBlock::Subheader(translate_text(t, to)),
            IvBlock::Paragraph(t) => IvBlock::Paragraph(translate_text(t, to)),
            IvBlock::Footer(t) => IvBlock::Footer(translate_text(t, to)),
            IvBlock::Blockquote { text, caption } => IvBlock::Blockquote { text: translate_text(text, to), caption: translate_text(caption, to) },
            IvBlock::Pullquote { text, caption } => IvBlock::Pullquote { text: translate_text(text, to), caption: translate_text(caption, to) },
            IvBlock::List(items) => IvBlock::List(items.iter().map(|(m, b)| (m.clone(), translate_blocks(b, to))).collect()),
            IvBlock::Media { id, size, video, caption, credit, url } => IvBlock::Media { id: *id, size: *size, video: *video, caption: translate_text(caption, to), credit: credit.clone(), url: url.clone() },
            IvBlock::Table { title, rows, bordered, striped, compact } => IvBlock::Table {
                title: translate_text(title, to),
                rows: rows
                    .iter()
                    .map(|row| row.iter().map(|c| IvTableCell { text: translate_text(&c.text, to), ..c.clone() }).collect())
                    .collect(),
                bordered: *bordered,
                striped: *striped,
                compact: *compact,
            },
            IvBlock::Map { lat, lon, zoom, caption } => IvBlock::Map { lat: *lat, lon: *lon, zoom: *zoom, caption: translate_text(caption, to) },
            other => other.clone(),
        })
        .collect()
}

/// Answers `Cmd::RichFile`, `Cmd::TranslateRich`, and rich track save/listen commands.
pub(super) fn handle(app: &mut App, cmd: Cmd) {
    match cmd {
        Cmd::RichFile { peer, doc, track, .. } => {
            let tone = TRACKS.iter().find(|&&id| super::music::info(id).is_some_and(|i| i.doc == doc)).and_then(|&id| super::music::tone(id));
            match (track, tone) {
                (Some(id), Some(path)) => app.push_event(Ev::MediaReady { peer, id, path }),
                _ => app.push_event(Ev::Notice(l!("У демо-режимі файли не завантажуються", "Files aren't downloaded in demo mode").into())),
            }
        }
        Cmd::TranslateRich { peer, ids, to } => {
            let pages: Vec<(i32, IvPage)> = ids
                .iter()
                .filter_map(|&id| {
                    let msg = app.demo_history().find(|(p, _, _)| *p == peer)?.2.iter().find(|m| m.id == id)?;
                    let page = msg.rich_page.as_ref()?;
                    Some((id, IvPage { blocks: translate_blocks(&page.blocks, &to), ..(**page).clone() }))
                })
                .collect();
            app.push_event(Ev::TranslatedRich { peer, ids, to, result: Ok(pages) });
        }
        Cmd::SaveMusic { peer, unsave, rich: Some((_, doc)), .. } => {
            if let Some(&id) = TRACKS.iter().find(|&&id| super::music::info(id).is_some_and(|i| i.doc == doc)) {
                super::music::handle(app, Cmd::SaveMusic { peer, id, unsave, rich: None });
            }
        }
        // Listen statistics have no UI effect in demo mode.
        Cmd::ReportMusicListen { .. } => {}
        _ => {}
    }
}
