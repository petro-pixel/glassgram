//! Rich messages (autumn 2026) in the bubble, as in Telegram Desktop: the layout that comes with the
//! message is drawn as content (no glass on the text): headings, paragraphs, lists, quotes, code,
//! pictures, files, music and button rows. Music plays as a playlist of the message's tracks
//! through the music bar; files are saved to Downloads; buttons show their link in a tooltip and
//! open it with `App::open_link`. The full layout still opens in the Instant View reader.

use std::borrow::Cow;
use std::sync::Arc;

use super::*;
use crate::backend::{ButtonStyle, IvBlock, IvButton, IvPage, IvText, MediaInfo};
use crate::format::Span;

/// Playlist ids of a rich message's tracks: this and down, away from message ids and from
/// profile music (`-1 - index`).
pub(super) const TRACK_BASE: i32 = -1_000_000_000;
/// Pictures in the bubble are not taller than this.
const PICTURE_MAX_H: f32 = 320.0;

#[derive(Default)]
pub(super) struct RichMessages {
    /// Messages whose pictures were asked for.
    asked: HashSet<(PeerId, i32)>,
    /// Messages drawn without some of their pictures this frame (bubbles are drawn through `&App`).
    want: RefCell<Vec<(PeerId, i32)>>,
    /// The message whose tracks are the music queue.
    playlist: Option<(PeerId, i32)>,
}

/// What the bubble of one rich message needs from `App`, handed over through the context, since
/// bubbles are drawn by free functions.
#[derive(Clone, Default)]
struct Shown {
    /// The track in the player: (document, playing, loading, progress).
    track: Option<(i64, bool, bool, f32)>,
    pictures: Vec<(i64, TextureHandle)>,
}

fn shown_id(m: &Msg) -> egui::Id {
    egui::Id::unique(("rich-shown", m.peer, m.id))
}

/// The tracks of a layout in reading order.
pub(super) fn tracks(blocks: &[IvBlock], out: &mut Vec<MediaInfo>) {
    for b in blocks {
        match b {
            IvBlock::Audio { info, .. } => out.push(info.clone()),
            IvBlock::List(items) => items.iter().for_each(|(_, b)| tracks(b, out)),
            _ => {}
        }
    }
}

fn pictures(blocks: &[IvBlock], out: &mut Vec<i64>) {
    for b in blocks {
        match b {
            IvBlock::Media { id, .. } => out.push(*id),
            IvBlock::List(items) => items.iter().for_each(|(_, b)| pictures(b, out)),
            _ => {}
        }
    }
}

impl App {
    /// Before the bubble is drawn: its pictures and the playing track, and a request for missing pictures.
    pub(super) fn rich_prepare(&self, ui: &Ui, peer: PeerId, m: &Msg) {
        let Some(page) = &m.rich_page else { return };
        let mut ids = Vec::new();
        pictures(&page.blocks, &mut ids);
        let pics: Vec<(i64, TextureHandle)> = ids.iter().filter_map(|id| Some((*id, self.textures.get(&ImgKey::Page(*id))?.clone()))).collect();
        if pics.len() < ids.len() && !self.rich_messages.asked.contains(&(peer, m.id)) {
            self.rich_messages.want.borrow_mut().push((peer, m.id));
        }
        let track = self.rich_reader_track(peer, Some(m.id));
        ui.ctx().data_mut(|d| d.insert_temp(shown_id(m), Shown { track, pictures: pics }));
    }

    /// The track of rich message `msg` in the player: (document, playing, loading, progress).
    pub(super) fn rich_reader_track(&self, peer: PeerId, msg: Option<i32>) -> Option<(i64, bool, bool, f32)> {
        let (p, id) = self.music.current?;
        if p != peer || id > TRACK_BASE || msg.is_none_or(|msg| self.rich_messages.playlist != Some((peer, msg))) {
            return None;
        }
        let doc = self.rich_queue(peer)?.into_iter().find(|(t, _)| *t == id)?.1.doc;
        let player = &self.playback.player;
        let current = player.is(peer, id);
        Some((doc, current && player.playing(), self.playback.wanted.contains_key(&(peer, id)), if current { player.progress() } else { 0.0 }))
    }

    /// Asks once for the pictures of rich messages drawn without them.
    pub(super) fn rich_fetch_pictures(&mut self) {
        for (peer, id) in std::mem::take(self.rich_messages.want.get_mut()) {
            if self.rich_messages.asked.insert((peer, id)) {
                // The answer is a page for the reader under a key nobody waits for: only its pictures matter.
                self.send(Cmd::RichMessage { peer, id, key: format!("rich-pictures:{peer:?}:{id}") });
            }
        }
    }

    /// The music queue while a rich message's tracks play.
    pub(super) fn rich_queue(&self, peer: PeerId) -> Option<Vec<(i32, MediaInfo)>> {
        let (p, msg) = self.rich_messages.playlist.filter(|(p, _)| *p == peer)?;
        let page = self.find(p, msg)?.rich_page.as_ref()?;
        let mut list = Vec::new();
        tracks(&page.blocks, &mut list);
        Some(list.into_iter().enumerate().map(|(k, info)| (TRACK_BASE - k as i32, info)).collect())
    }

    /// The request that fetches playlist track `id`.
    pub(super) fn rich_track_cmd(&self, peer: PeerId, id: i32) -> Option<Cmd> {
        let (_, msg) = self.rich_messages.playlist.filter(|(p, _)| *p == peer)?;
        let doc = self.rich_queue(peer)?.into_iter().find(|(t, _)| *t == id)?.1.doc;
        Some(Cmd::RichFile { peer, id: msg, doc, track: Some(id) })
    }

    pub(super) fn rich_action(&mut self, peer: PeerId, a: Action) {
        match a {
            Action::RichFile(msg, doc) => self.rich_file(peer, msg, doc),
            Action::RichTrack(msg, doc) => self.rich_play(peer, msg, doc),
            Action::RichButton(msg, b) => self.rich_button(peer, Some(msg), b),
            Action::RichLink(url, true) => self.opening = Some(confirm::Opening::Link(url)),
            Action::RichLink(url, false) => self.open_link(&url),
            _ => {}
        }
    }

    pub(super) fn rich_file(&mut self, peer: PeerId, msg: i32, doc: i64) {
        if self.protected(peer, &[msg]) {
            self.toast = Some((l!("У цьому чаті заборонено зберігати файли", "Saving files is restricted in this chat").into(), 0.0, true));
            return;
        }
        self.toast = Some((l!("Завантаження…", "Downloading…").into(), 0.0, false));
        self.send(Cmd::RichFile { peer, id: msg, doc, track: None });
    }

    /// Starts the message's tracks as the music queue from `doc`, or pauses / resumes it.
    pub(super) fn rich_play(&mut self, peer: PeerId, msg: i32, doc: i64) {
        if self.rich_messages.playlist != Some((peer, msg)) {
            // Playlist ids are reused by every rich message: files of the previous one don't apply.
            self.playback.files.retain(|(p, id), _| *p != peer || *id > TRACK_BASE);
            self.rich_messages.playlist = Some((peer, msg));
        }
        let Some(id) = self.rich_queue(peer).and_then(|q| q.into_iter().find(|(_, i)| i.doc == doc)).map(|(id, _)| id) else { return };
        let player = &mut self.playback.player;
        match (player.is(peer, id), player.playing()) {
            (true, true) => player.pause(),
            (true, false) => player.resume(),
            _ => self.music_play(peer, id),
        }
    }

    /// A button of a rich message (`msg: None` — of a web page in the reader).
    pub(super) fn rich_button(&mut self, peer: PeerId, msg: Option<i32>, b: IvButton) {
        match (b.action, msg) {
            (ButtonAction::Url(url), _) => self.open_link(&url),
            (ButtonAction::Copy(text), _) => {
                self.ctx.copy_text(text);
                self.toast = Some((l!("Скопійовано", "Copied").into(), 0.0, false));
            }
            (ButtonAction::Callback(data), Some(id)) => self.send(Cmd::PressButton { peer, id, data }),
            _ => self.toast = Some((l!("Цей тип кнопки ще не підтримується", "This button type is not supported yet").into(), 0.0, true)),
        }
    }
}

/// One laid out piece of the layout, at `at` from the card's top left.
struct Item<'a> {
    at: egui::Vec2,
    size: egui::Vec2,
    kind: Kind<'a>,
}

enum Kind<'a> {
    Text(Arc<egui::Galley>, Cow<'a, IvText>),
    /// A list marker.
    Mark(Arc<egui::Galley>),
    /// The accent bar of a quote.
    Bar,
    Code(Arc<egui::Galley>),
    Rule,
    Picture { id: i64, video: bool },
    File { id: i64, name: &'a str, size: &'a str },
    Track(&'a MediaInfo),
    Buttons(&'a [IvButton]),
}

/// Lays blocks out top to bottom in a column `w` wide.
struct Lay<'a> {
    p: egui::Painter,
    out: bool,
    revealed: bool,
    w: f32,
    k: f32,
    y: f32,
    items: Vec<Item<'a>>,
}

const ROW_H: f32 = 46.0;
const BUTTON_H: f32 = 34.0;

impl<'a> Lay<'a> {
    fn new(ui: &Ui, out: bool, revealed: bool, w: f32) -> Self {
        Self { p: ui.painter().clone(), out, revealed, w, k: glass::msg_font() / 15.0, y: 0.0, items: Vec::new() }
    }

    fn gap(&mut self, g: f32) {
        if !self.items.is_empty() {
            self.y += g * self.k;
        }
    }

    fn push(&mut self, x: f32, size: egui::Vec2, kind: Kind<'a>) {
        self.items.push(Item { at: vec2(x, self.y), size, kind });
        self.y += size.y;
    }

    fn text(&mut self, t: Cow<'a, IvText>, x: f32, size: f32, color: Color32, extra: Option<Style>) {
        let mut spans = t.spans.clone();
        if let Some(style) = extra {
            spans.push(Span { start: 0, end: t.text.len(), style, target: None });
        }
        let job = format::layout(&t.text, &spans, size * self.k, color, glass::link(self.out), (self.w - x).max(20.0), self.revealed);
        let g = self.p.layout_job(job);
        self.push(x, g.size(), Kind::Text(g, t));
    }

    fn caption(&mut self, t: &'a IvText, x: f32) {
        if !t.is_empty() {
            self.y += 4.0 * self.k;
            self.text(Cow::Borrowed(t), x, 12.5, ink_dim(), None);
        }
    }

    fn blocks(&mut self, blocks: &'a [IvBlock], x: f32, depth: u8) {
        for b in blocks {
            self.block(b, x, depth);
        }
    }

    fn block(&mut self, b: &'a IvBlock, x: f32, depth: u8) {
        let bold = Some(Style::Bold);
        let t = |t: &'a IvText| Cow::Borrowed(t);
        match b {
            IvBlock::Kicker(s) => {
                self.gap(6.0);
                self.text(t(s), x, 12.5, glass::link(self.out), bold);
            }
            IvBlock::Title(s) => {
                self.gap(6.0);
                self.text(t(s), x, 17.0, ink(), bold);
            }
            IvBlock::Subtitle(s) => {
                self.gap(4.0);
                self.text(t(s), x, 15.0, ink_dim(), None);
            }
            IvBlock::AuthorDate { author, .. } if !author.is_empty() => {
                self.gap(4.0);
                self.text(t(author), x, 12.5, ink_dim(), None);
            }
            IvBlock::AuthorDate { .. } => {}
            IvBlock::Header(s) => {
                self.gap(12.0);
                self.text(t(s), x, 16.0, ink(), bold);
            }
            IvBlock::Subheader(s) => {
                self.gap(10.0);
                self.text(t(s), x, 15.0, ink(), bold);
            }
            IvBlock::Paragraph(s) => {
                self.gap(8.0);
                self.text(t(s), x, 15.0, ink(), None);
            }
            IvBlock::Footer(s) => {
                self.gap(8.0);
                self.text(t(s), x, 12.5, ink_dim(), None);
            }
            IvBlock::Preformatted(code) => {
                self.gap(8.0);
                let spans = [Span { start: 0, end: code.len(), style: Style::Pre, target: None }];
                let g = self.p.layout_job(format::layout(code, &spans, 13.5 * self.k, ink(), glass::link(self.out), (self.w - x - 20.0).max(20.0), true));
                let size = vec2(self.w - x, g.size().y + 16.0);
                self.push(x, size, Kind::Code(g));
            }
            IvBlock::Divider => {
                self.gap(8.0);
                self.push(x, vec2(self.w - x, 1.0), Kind::Rule);
            }
            IvBlock::List(items) => self.list(items, x, depth),
            IvBlock::Blockquote { text, caption } | IvBlock::Pullquote { text, caption } => {
                self.gap(8.0);
                let top = self.y;
                let n = self.items.len();
                self.items.push(Item { at: vec2(x, top), size: egui::Vec2::ZERO, kind: Kind::Bar });
                self.text(t(text), x + 12.0, 15.0, ink(), Some(Style::Italic));
                self.caption(caption, x + 12.0);
                self.items[n].size = vec2(3.0, self.y - top);
            }
            IvBlock::Media { id, size, video, caption, .. } => {
                self.gap(8.0);
                let w = self.w - x;
                let ratio = size.1.max(1) as f32 / size.0.max(1) as f32;
                let h = (w * ratio).clamp(60.0, PICTURE_MAX_H);
                self.push(x, vec2(w, h), Kind::Picture { id: *id, video: *video });
                self.caption(caption, x);
            }
            IvBlock::Embed { url, caption } => {
                self.gap(8.0);
                let link = IvText { text: url.clone(), spans: vec![Span { start: 0, end: url.len(), style: Style::Link, target: Some(url.clone()) }] };
                self.text(Cow::Owned(link), x, 14.0, ink(), None);
                self.caption(caption, x);
            }
            // Related articles belong to web pages; the reader shows them.
            IvBlock::Related { .. } => {}
            IvBlock::Document { id, name, size, caption } => {
                self.gap(6.0);
                self.push(x, vec2(self.w - x, ROW_H * self.k), Kind::File { id: *id, name, size });
                self.caption(caption, x);
            }
            IvBlock::Audio { info, caption, .. } => {
                self.gap(6.0);
                self.push(x, vec2(self.w - x, ROW_H * self.k), Kind::Track(info));
                self.caption(caption, x);
            }
            IvBlock::Buttons(row) => {
                self.gap(8.0);
                self.push(x, vec2(self.w - x, BUTTON_H * self.k), Kind::Buttons(row));
            }
        }
    }

    fn list(&mut self, items: &'a [(String, Vec<IvBlock>)], x: f32, depth: u8) {
        let mark_w = items.iter().map(|(m, _)| m.chars().count()).max().unwrap_or(1) as f32 * 8.0 * self.k + 8.0;
        for (mark, blocks) in items {
            self.gap(4.0);
            let g = self.p.layout_no_wrap(mark.clone(), FontId::proportional(15.0 * self.k), ink_dim());
            let (at, size) = (vec2(x, self.y), g.size());
            // The marker takes no height: the item's first line sits next to it.
            let y = self.y;
            self.items.push(Item { at, size, kind: Kind::Mark(g) });
            let before = self.items.len();
            self.blocks(blocks, x + mark_w, depth + 1);
            // The item's own top gap would push its first line below the marker.
            if let Some(first) = self.items.get(before) {
                let shift = first.at.y - y;
                for it in &mut self.items[before..] {
                    it.at.y -= shift;
                }
                self.y -= shift;
            }
            self.y = self.y.max(y + size.y);
        }
    }
}

/// Height of the layout in a bubble column `w` wide.
pub(super) fn card_height(ui: &Ui, m: &Msg, page: &IvPage, w: f32, revealed: bool) -> f32 {
    let mut lay = Lay::new(ui, m.out, revealed, w);
    lay.blocks(&page.blocks, 0.0, 0);
    lay.y
}

/// Draws the layout into `rect` and answers clicks on links, files, tracks and buttons.
pub(super) fn draw_card(ui: &mut Ui, m: &Msg, page: &IvPage, rect: Rect, revealed: bool) -> Option<Action> {
    let mut lay = Lay::new(ui, m.out, revealed, rect.width());
    lay.blocks(&page.blocks, 0.0, 0);
    let shown: Shown = ui.ctx().data(|d| d.get_temp(shown_id(m))).unwrap_or_default();
    let p = ui.painter().clone();
    let mut action = None;
    for (i, it) in lay.items.iter().enumerate() {
        let r = Rect::from_min_size(rect.min + it.at, it.size);
        let id = ui.scope_id().with(("rich", m.id, i));
        let a = match &it.kind {
            Kind::Text(g, t) => {
                p.galley(r.min, g.clone(), ink());
                text_click(ui, m.id, id, r, g, t, revealed)
            }
            Kind::Mark(g) => {
                p.galley(r.min, g.clone(), ink_dim());
                None
            }
            Kind::Bar => {
                p.rect_filled(r, 2.0, if m.out { ink() } else { glass::chat_accent() });
                None
            }
            Kind::Code(g) => {
                p.rect_filled(r, 8.0, glass::veil(16));
                p.galley(r.min + vec2(10.0, 8.0), g.clone(), ink());
                None
            }
            Kind::Rule => {
                p.hline(r.x_range(), r.center().y, egui::Stroke::new(1.0, glass::veil(40)));
                None
            }
            Kind::Picture { id: pic, video } => picture(ui, id, r, shown.pictures.iter().find(|(k, _)| k == pic).map(|(_, t)| t), *video).then_some(Action::RichMessage(m.id)),
            Kind::File { id: doc, name, size } => file_row(ui, id, r, m.out, name, size).then_some(Action::RichFile(m.id, *doc)),
            Kind::Track(info) => {
                let state = shown.track.filter(|t| t.0 == info.doc);
                track_row(ui, id, r, m.out, info, state.map(|t| (t.1, t.2, t.3))).then_some(Action::RichTrack(m.id, info.doc))
            }
            Kind::Buttons(row) => button_row(ui, id, r, row).map(|b| Action::RichButton(m.id, b)),
        };
        action = a.or(action);
    }
    action
}

/// Links and spoilers in a text piece.
fn text_click(ui: &mut Ui, msg: i32, id: egui::Id, r: Rect, g: &Arc<egui::Galley>, t: &IvText, revealed: bool) -> Option<Action> {
    let active = t.spans.iter().any(|s| (s.style == Style::Link && s.target.is_some()) || (s.style == Style::Spoiler && !revealed));
    if !active {
        return None;
    }
    let resp = ui.interact(r, id, Sense::click());
    let pos = resp.hover_pos()?;
    let ch = g.cursor_from_pos(pos - r.min).index.0;
    let span = format::span_at(&t.spans, format::char_to_byte(&t.text, ch))?;
    if span.style == Style::Spoiler && !revealed {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        return resp.clicked().then_some(Action::RevealSpoiler(msg));
    }
    let target = span.target.clone().filter(|_| span.style == Style::Link)?;
    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    let hidden = format::hidden_link(t.text.get(span.start..span.end).unwrap_or_default(), &target);
    resp.on_hover_text(&target).clicked().then_some(Action::RichLink(target, hidden))
}

/// A picture of the layout; a click opens the whole message in the reader.
fn picture(ui: &mut Ui, id: egui::Id, r: Rect, tex: Option<&TextureHandle>, video: bool) -> bool {
    let p = ui.painter();
    match tex {
        Some(t) => glass::image_rounded(p, r, 12.0, t.id(), t.size_vec2()),
        None => {
            p.rect_filled(r, 12.0, glass::veil(14));
            icons::draw(p, Rect::from_center_size(r.center(), vec2(26.0, 26.0)), Icon::Camera, ink_dim());
        }
    }
    if video {
        p.circle_filled(r.center(), 24.0, Color32::from_black_alpha(130));
        icons::draw(p, Rect::from_center_size(r.center(), vec2(22.0, 22.0)), Icon::Play, glass::ON_DARK);
    }
    let resp = ui.interact(r, id, Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.on_hover_text(l!("Відкрити повністю", "Open in full")).clicked()
}

/// The round button of a file or track row, tinted like the bubble's own media button.
fn round_button(ui: &Ui, c: Rect, out: bool, hovered: bool) {
    let p = ui.painter();
    let tint = if out { Color32::WHITE } else { glass::chat_accent() };
    glass::glass(p, c, Glass::tinted(c.height() / 2.0, tint, if out { 70 } else { 180 }));
    if hovered {
        p.circle_filled(c.center(), c.height() / 2.0, glass::veil(20));
    }
}

/// Two lines next to a round button: the bold title and a dim line under it.
fn row_text(ui: &Ui, r: Rect, title: &str, sub: &str) {
    let x = r.left() + r.height() + 8.0;
    let w = (r.right() - x).max(10.0);
    let k = glass::msg_font() / 15.0;
    let bold = FontId::new(14.5 * k, egui::FontFamily::Name(format::BOLD.into()));
    let mut job = LayoutJob::single_section(title.to_owned(), egui::TextFormat::simple(bold, ink()));
    job.wrap = TextWrapping::truncate_at_width(w);
    let p = ui.painter();
    p.galley(pos2(x, r.top() + 4.0 * k), p.layout_job(job), ink());
    p.text(pos2(x, r.bottom() - 4.0 * k), Align2::LEFT_BOTTOM, sub, FontId::proportional(12.0 * k), rgba(ink(), 170));
}

pub(super) fn file_row(ui: &mut Ui, id: egui::Id, r: Rect, out: bool, name: &str, size: &str) -> bool {
    let resp = ui.interact(r, id, Sense::click());
    let c = Rect::from_min_size(r.min, vec2(r.height() - 4.0, r.height() - 4.0)).translate(vec2(0.0, 2.0));
    round_button(ui, c, out, resp.hovered());
    icons::draw(ui.painter(), Rect::from_center_size(c.center(), vec2(18.0, 18.0)), Icon::Download, ink());
    row_text(ui, r, name, size);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.on_hover_text(l!("Зберегти в Завантаження", "Save to Downloads")).clicked()
}

/// A track: play / pause, "performer — title", and the time or the played part.
pub(super) fn track_row(ui: &mut Ui, id: egui::Id, r: Rect, out: bool, info: &MediaInfo, state: Option<(bool, bool, f32)>) -> bool {
    let resp = ui.interact(r, id, Sense::click());
    let c = Rect::from_min_size(r.min, vec2(r.height() - 4.0, r.height() - 4.0)).translate(vec2(0.0, 2.0));
    round_button(ui, c, out, resp.hovered());
    let (playing, loading, progress) = state.unwrap_or((false, false, 0.0));
    let p = ui.painter().clone();
    if loading {
        bubbles::spinner(&p, c.center(), 10.0);
    } else {
        let icon = if playing { Icon::Pause } else { Icon::Play };
        icons::draw(&p, Rect::from_center_size(c.center() + vec2(if playing { 0.0 } else { 1.5 }, 0.0), vec2(17.0, 17.0)), icon, ink());
    }
    let title = match (info.performer.as_str(), info.title.as_str()) {
        ("", "") => l!("Аудіо", "Audio").to_owned(),
        ("", t) => t.to_owned(),
        (who, "") => who.to_owned(),
        (who, t) => format!("{who} — {t}"),
    };
    row_text(ui, r, &title, &player::clock(info.duration));
    if state.is_some() {
        let x = c.right() + 8.0 + 44.0;
        let bar = Rect::from_min_max(pos2(x, r.bottom() - 10.0), pos2(r.right() - 4.0, r.bottom() - 7.0));
        if bar.width() > 20.0 {
            p.rect_filled(bar, 2.0, rgba(ink(), 70));
            p.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * progress, bar.height())), 2.0, ink());
        }
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

/// Buttons side by side; a link button shows its address in the tooltip.
pub(super) fn button_row(ui: &mut Ui, id: egui::Id, r: Rect, row: &[IvButton]) -> Option<IvButton> {
    let n = row.len().max(1) as f32;
    let w = (r.width() - 6.0 * (n - 1.0)) / n;
    let mut pressed = None;
    for (j, b) in row.iter().enumerate() {
        let br = Rect::from_min_size(pos2(r.left() + j as f32 * (w + 6.0), r.top()), vec2(w, r.height()));
        let resp = ui.interact(br, id.with(j), Sense::click());
        let (fill, color) = match b.style {
            ButtonStyle::Plain => (glass::veil(if resp.hovered() { 34 } else { 20 }), ink()),
            ButtonStyle::Primary => (rgba(ACCENT, if resp.hovered() { 255 } else { 220 }), glass::ON_DARK),
            ButtonStyle::Danger => (rgba(glass::DANGER, if resp.hovered() { 255 } else { 220 }), glass::ON_DARK),
            ButtonStyle::Success => (rgba(glass::SUCCESS, if resp.hovered() { 255 } else { 220 }), glass::ON_DARK),
        };
        let p = ui.painter();
        p.rect_filled(br, 10.0, fill);
        let link = matches!(b.action, ButtonAction::Url(_));
        let label = if link { format!("{} ↗", b.text) } else { b.text.clone() };
        let mut job = LayoutJob::single_section(label, egui::TextFormat::simple(FontId::proportional(14.0), color));
        job.wrap = TextWrapping::truncate_at_width(br.width() - 12.0);
        let g = p.layout_job(job);
        p.galley(br.center() - g.size() / 2.0, g, color);
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let resp = match &b.action {
            ButtonAction::Url(url) => resp.on_hover_text(url),
            _ => resp,
        };
        if resp.clicked() {
            pressed = Some(b.clone());
        }
    }
    pressed
}
