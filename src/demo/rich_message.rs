//! Demo rich message: the "Tech News" long read as a rich layout in its bubble, with a picture,
//! two tracks that play as a playlist (the demo music's melodies), a file and a row of buttons.

use crate::app::App;
use crate::backend::{ButtonAction, ButtonStyle, Cmd, Ev, IvBlock, IvButton, IvPage, IvText};
use crate::format::{Span, Style};
use crate::i18n::l;

/// Demo music tracks reused here: their documents are the rich message's tracks.
const TRACKS: [i32; 2] = [63, 64];
const PDF: i64 = 9_101;

fn linked(text: &str, part: &str, url: &str) -> IvText {
    let spans = text.find(part).map(|start| Span { start, end: start + part.len(), style: Style::Link, target: Some(url.into()) }).into_iter().collect();
    IvText { text: text.into(), spans }
}

pub(super) fn page(url: &str, cover: i64) -> IvPage {
    let t = IvText::plain;
    let mut blocks = vec![
        IvBlock::Kicker(t("LONG READ")),
        IvBlock::Title(t("Glass interfaces, ten years later")),
        IvBlock::Paragraph(linked("Blur, refraction and contrast: what changed since the first translucent desktops. The whole story is in the full article.", "the full article", url)),
        IvBlock::Media { id: cover, size: (1280, 720), video: false, caption: t("A glass panel over a busy wallpaper."), credit: IvText::default(), url: None },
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

/// Answers `Cmd::RichFile`: tracks play the demo melodies, files are not saved in the demo.
pub(super) fn handle(app: &mut App, cmd: Cmd) {
    let Cmd::RichFile { peer, doc, track, .. } = cmd else { return };
    let tone = TRACKS.iter().find(|&&id| super::music::info(id).is_some_and(|i| i.doc == doc)).and_then(|&id| super::music::tone(id));
    match (track, tone) {
        (Some(id), Some(path)) => app.push_event(Ev::MediaReady { peer, id, path }),
        _ => app.push_event(Ev::Notice(l!("У демо-режимі файли не завантажуються", "Files aren't downloaded in demo mode").into())),
    }
}
