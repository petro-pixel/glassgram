//! Rich messages (autumn 2026) in the bubble, as in Telegram Desktop: the layout that comes with the
//! message is drawn as content (no glass on the text): headings, paragraphs, lists, quotes, code,
//! pictures, files, music and button rows. Music plays as a playlist of the message's tracks
//! through the music bar; files are saved to Downloads; buttons show their link in a tooltip and
//! open it with `App::open_link`. The full layout still opens in the Instant View reader.

use std::borrow::Cow;
use std::sync::Arc;

use super::*;
use crate::backend::{ButtonStyle, IvAlign, IvBlock, IvButton, IvPage, IvTableCell, IvText, MediaInfo};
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
    /// Track document ids already saved to our profile music.
    saved: HashSet<i64>,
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

fn push_text_pics(t: &IvText, out: &mut Vec<i64>) {
    out.extend(t.images.iter().map(|im| im.doc_id));
}

fn pictures(blocks: &[IvBlock], out: &mut Vec<i64>) {
    for b in blocks {
        match b {
            IvBlock::Title(t)
            | IvBlock::Subtitle(t)
            | IvBlock::Kicker(t)
            | IvBlock::AuthorDate { author: t, .. }
            | IvBlock::Header(t)
            | IvBlock::Subheader(t)
            | IvBlock::Paragraph(t)
            | IvBlock::Footer(t) => push_text_pics(t, out),
            IvBlock::Blockquote { text, caption } | IvBlock::Pullquote { text, caption } => {
                push_text_pics(text, out);
                push_text_pics(caption, out);
            }
            IvBlock::Media { id, caption, credit, .. } => {
                out.push(*id);
                push_text_pics(caption, out);
                push_text_pics(credit, out);
            }
            IvBlock::Embed { caption, .. }
            | IvBlock::Document { caption, .. }
            | IvBlock::Audio { caption, .. }
            | IvBlock::Map { caption, .. } => push_text_pics(caption, out),
            IvBlock::List(items) => items.iter().for_each(|(_, b)| pictures(b, out)),
            IvBlock::Table { title, rows, .. } => {
                push_text_pics(title, out);
                for row in rows {
                    for cell in row {
                        push_text_pics(&cell.text, out);
                    }
                }
            }
            IvBlock::Related { title, articles } => {
                push_text_pics(title, out);
                out.extend(articles.iter().filter_map(|a| a.photo));
            }
            IvBlock::Preformatted(_) | IvBlock::Divider | IvBlock::Buttons(_) | IvBlock::Channel { .. } => {}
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
        let mut list = Vec::new();
        tracks(&page.blocks, &mut list);
        let saved: HashSet<i64> = list.into_iter().map(|i| i.doc).filter(|d| *d != 0 && self.music.mine.contains(d)).collect();
        let track = self.rich_reader_track(peer, Some(m.id));
        ui.ctx().data_mut(|d| d.insert_temp(shown_id(m), Shown { track, pictures: pics, saved }));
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

    /// Resolves `(msg_id, doc_id)` for a rich playlist track id.
    pub(super) fn rich_track_ref(&self, peer: PeerId, id: i32) -> Option<(i32, i64)> {
        let (_, msg) = self.rich_messages.playlist.filter(|(p, _)| *p == peer)?;
        let doc = self.rich_queue(peer)?.into_iter().find(|(t, _)| *t == id)?.1.doc;
        Some((msg, doc))
    }

    /// The request that fetches playlist track `id`.
    pub(super) fn rich_track_cmd(&self, peer: PeerId, id: i32) -> Option<Cmd> {
        let (msg, doc) = self.rich_track_ref(peer, id)?;
        Some(Cmd::RichFile { peer, id: msg, doc, track: Some(id) })
    }

    pub(super) fn rich_action(&mut self, peer: PeerId, a: Action) {
        match a {
            Action::RichFile(msg, doc) => self.rich_file(peer, msg, doc),
            Action::RichTrack(msg, doc) => self.rich_play(peer, msg, doc),
            Action::RichButton(msg, b) => self.rich_button(peer, Some(msg), b),
            Action::RichLink(url, true) => self.opening = Some(confirm::Opening::Link(url)),
            Action::RichLink(url, false) => self.open_link(&url),
            Action::RichChannel(id, username) => self.rich_channel(id, username),
            Action::RichSaveMusic(msg, doc) => self.rich_save_music(peer, msg, doc),
            _ => {}
        }
    }

    /// Opens a channel card from a rich message or Instant View.
    pub(super) fn rich_channel(&mut self, id: i64, username: Option<String>) {
        let target = PeerId::channel_unchecked(id);
        if self.chats.iter().any(|c| c.id == target) {
            self.open_chat(target);
        } else if let Some(u) = username {
            if !self.demo {
                self.send(Cmd::ResolveUsername(u));
            } else {
                self.open_link(&format!("https://t.me/{u}"));
            }
        } else {
            self.toast = Some((l!("Цей чат недоступний", "This chat is unavailable").into(), 0.0, false));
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
    Table(TableLay<'a>),
    Map { lat: f64, lon: f64, zoom: i32 },
    Channel { id: i64, title: &'a str, username: Option<&'a str>, participants: Option<i32> },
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
        let g = layout_iv_text(&self.p, &t, size * self.k, color, glass::link(self.out), (self.w - x).max(20.0), extra, self.revealed);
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
                let link = IvText { text: url.clone(), spans: vec![Span { start: 0, end: url.len(), style: Style::Link, target: Some(url.clone()) }], images: Vec::new() };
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
            IvBlock::Table { title, rows, bordered, striped, compact } => {
                self.gap(8.0);
                if !title.is_empty() {
                    self.text(t(title), x, 14.0, ink(), bold);
                    self.y += 4.0 * self.k;
                }
                let lay = TableLay::build(&self.p, rows, *bordered, *striped, *compact, (self.w - x).max(60.0), self.k, self.out, self.revealed);
                let size = lay.size;
                self.push(x, size, Kind::Table(lay));
            }
            IvBlock::Map { lat, lon, zoom, caption } => {
                self.gap(8.0);
                let w = self.w - x;
                self.push(x, vec2(w, MAP_H * self.k), Kind::Map { lat: *lat, lon: *lon, zoom: *zoom });
                self.caption(caption, x);
            }
            IvBlock::Channel { id, title, username, participants } => {
                self.gap(8.0);
                self.push(x, vec2(self.w - x, CHANNEL_H * self.k), Kind::Channel { id: *id, title, username: username.as_deref(), participants: *participants });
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

/// Draws the layout into `rect` and answers clicks on links, files, tracks, tables, maps, channels and buttons.
pub(super) fn draw_card(ui: &mut Ui, m: &Msg, page: &IvPage, rect: Rect, revealed: bool) -> Option<Action> {
    let mut lay = Lay::new(ui, m.out, revealed, rect.width());
    lay.blocks(&page.blocks, 0.0, 0);
    let shown: Shown = ui.ctx().data(|d| d.get_temp(shown_id(m))).unwrap_or_default();
    let p = ui.painter().clone();
    let lookup = |doc: i64| shown.pictures.iter().find(|(k, _)| *k == doc).map(|(_, t)| t.id());
    let mut action = None;
    for (i, it) in lay.items.iter().enumerate() {
        let r = Rect::from_min_size(rect.min + it.at, it.size);
        let id = ui.scope_id().with(("rich", m.id, i));
        let a = match &it.kind {
            Kind::Text(g, t) => {
                p.galley(r.min, g.clone(), ink());
                paint_iv_text_overlays(&p, g, r.min, t, &lookup, revealed);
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
                let resp = track_row_resp(ui, id, r, m.out, info, state.map(|t| (t.1, t.2, t.3)));
                let mut picked = resp.clicked().then_some(Action::RichTrack(m.id, info.doc));
                if info.doc != 0 && m.id > 0 {
                    let saved = shown.saved.contains(&info.doc);
                    resp.context_menu(|ui| {
                        let (icon, label) = if saved { (Icon::Trash, l!("Прибрати з профілю", "Remove from profile")) } else { (Icon::Music, l!("Додати до профілю", "Add to profile")) };
                        if glass::menu_button(ui, icon, label).clicked() {
                            picked = Some(Action::RichSaveMusic(m.id, info.doc));
                        }
                    });
                }
                picked
            }
            Kind::Buttons(row) => button_row(ui, id, r, row).map(|b| Action::RichButton(m.id, b)),
            Kind::Table(tbl) => tbl.draw(ui, m.id, id, r.min, &lookup, revealed),
            Kind::Map { lat, lon, zoom } => map_card(ui, id, r, *lat, *lon, *zoom).map(|url| Action::RichLink(url, false)),
            Kind::Channel { id: cid, title, username, participants } => channel_card(ui, id, r, *cid, title, *username, *participants).then(|| Action::RichChannel(*cid, username.map(str::to_owned))),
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

/// A track row returning its `Response` so callers can attach a context menu.
pub(super) fn track_row_resp(ui: &mut Ui, id: egui::Id, r: Rect, out: bool, info: &MediaInfo, state: Option<(bool, bool, f32)>) -> egui::Response {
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
    resp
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

pub(super) const MAP_H: f32 = 128.0;
pub(super) const CHANNEL_H: f32 = 58.0;
const MAX_TABLE_COLS: usize = 64;

/// Hides `\u{FFFC}` placeholders of inline images so no fallback glyph shows behind the texture.
fn hide_inline_images(job: &mut LayoutJob, t: &IvText) {
    if t.images.is_empty() {
        return;
    }
    let ranges: Vec<(usize, usize)> = t.images.iter().map(|im| (im.start, im.end)).collect();
    let mut out = Vec::with_capacity(job.sections.len() + ranges.len() * 2);
    for sec in std::mem::take(&mut job.sections) {
        let (a, b) = (sec.byte_range.start.0, sec.byte_range.end.0);
        let mut cuts: Vec<usize> = ranges.iter().flat_map(|h| [h.0, h.1]).filter(|c| *c > a && *c < b).collect();
        cuts.extend([a, b]);
        cuts.sort_unstable();
        cuts.dedup();
        for (i, w) in cuts.windows(2).enumerate() {
            let mut piece = sec.clone();
            piece.byte_range = egui::text::ByteIndex(w[0])..egui::text::ByteIndex(w[1]);
            if i > 0 {
                piece.leading_space = 0.0;
            }
            if ranges.iter().any(|h| h.0 <= w[0] && w[1] <= h.1) {
                piece.format.color = Color32::TRANSPARENT;
            }
            out.push(piece);
        }
    }
    job.sections = out;
}

/// Lays out rich text hiding loaded custom emoji fallbacks and inline image placeholders.
#[allow(clippy::too_many_arguments)]
pub(super) fn layout_iv_text(
    p: &egui::Painter,
    t: &IvText,
    size: f32,
    color: Color32,
    link: Color32,
    wrap: f32,
    extra: Option<Style>,
    revealed: bool,
) -> Arc<egui::Galley> {
    let mut spans = t.spans.clone();
    if let Some(style) = extra {
        spans.push(Span { start: 0, end: t.text.len(), style, target: None });
    }
    let mut job = format::layout(&t.text, &spans, size, color, link, wrap, revealed);
    hide_inline_images(&mut job, t);
    custom_emoji::galley(p, job, &spans, revealed)
}

/// Draws custom emoji and inline image textures over an `IvText` galley painted at `origin`.
pub(super) fn paint_iv_text_overlays(
    p: &egui::Painter,
    g: &egui::Galley,
    origin: egui::Pos2,
    t: &IvText,
    pics: &dyn Fn(i64) -> Option<egui::TextureId>,
    revealed: bool,
) {
    custom_emoji::paint(p, g, origin, &t.text, &t.spans, revealed);
    for im in &t.images {
        let hidden = !revealed && t.spans.iter().any(|o| o.style == Style::Spoiler && o.start < im.end && im.start < o.end);
        if hidden {
            continue;
        }
        let (Some(head), Some(tail)) = (t.text.get(..im.start), t.text.get(..im.end)) else { continue };
        let a = g.pos_from_cursor(egui::text::CCursor::new(head.chars().count()));
        let b = g.pos_from_cursor(egui::text::CCursor::new(tail.chars().count()));
        let slot_w = if (a.min.y - b.min.y).abs() < 1.0 { (b.min.x - a.min.x).max(a.height()) } else { a.height() };
        let h = a.height().max(12.0);
        let ratio = if im.w > 0 && im.h > 0 { (im.w as f32 / im.h as f32).clamp(0.4, 2.2) } else { 1.0 };
        let draw_w = (h * ratio).min(slot_w * 1.4);
        let draw_h = (draw_w / ratio).min(h * 1.1);
        let rect = Rect::from_center_size(origin + vec2(a.min.x + slot_w / 2.0, a.center().y), vec2(draw_w, draw_h));
        if !p.clip_rect().intersects(rect) {
            continue;
        }
        match pics(im.doc_id) {
            Some(tex) => p.image(tex, rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE),
            None => p.rect_filled(rect, 3.0, glass::veil(26)),
        };
    }
}

struct PlacedCell<'a> {
    r: usize,
    c: usize,
    rspan: usize,
    cspan: usize,
    cell: &'a IvTableCell,
}

/// Resolves `colspan`/`rowspan` into concrete grid coordinates, capping columns at `MAX_TABLE_COLS`.
fn place_table_cells(rows: &[Vec<IvTableCell>]) -> (usize, usize, Vec<PlacedCell<'_>>) {
    let mut occupied: HashSet<(usize, usize)> = HashSet::new();
    let mut placed = Vec::new();
    let mut max_r = rows.len();
    let mut max_c = 0usize;
    for (r, row) in rows.iter().enumerate() {
        let mut c = 0usize;
        for cell in row {
            while occupied.contains(&(r, c)) && c < MAX_TABLE_COLS {
                c += 1;
            }
            if c >= MAX_TABLE_COLS {
                break;
            }
            let cspan = (cell.colspan.max(1) as usize).min(MAX_TABLE_COLS - c);
            let rspan = (cell.rowspan.max(1) as usize).min(64);
            for dr in 0..rspan {
                for dc in 0..cspan {
                    occupied.insert((r + dr, c + dc));
                }
            }
            max_r = max_r.max(r + rspan);
            max_c = max_c.max(c + cspan);
            placed.push(PlacedCell { r, c, rspan, cspan, cell });
            c += cspan;
        }
    }
    (max_r, max_c, placed)
}

pub(super) struct TableLay<'a> {
    size: egui::Vec2,
    bordered: bool,
    striped: bool,
    row_y: Vec<f32>,
    cells: Vec<(Rect, Arc<egui::Galley>, &'a IvTableCell)>,
}

impl<'a> TableLay<'a> {
    pub(super) fn size(&self) -> egui::Vec2 {
        self.size
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn build(
        p: &egui::Painter,
        rows: &'a [Vec<IvTableCell>],
        bordered: bool,
        striped: bool,
        compact: bool,
        avail_w: f32,
        k: f32,
        out: bool,
        revealed: bool,
    ) -> Self {
        let (nrows, ncols, placed) = place_table_cells(rows);
        if nrows == 0 || ncols == 0 {
            return Self { size: egui::Vec2::ZERO, bordered, striped, row_y: Vec::new(), cells: Vec::new() };
        }
        let (pad_x, pad_y) = if compact { (6.0 * k, 4.0 * k) } else { (10.0 * k, 7.0 * k) };
        let font_sz = (if compact { 12.5 } else { 13.5 }) * k;
        let mut col_w = vec![44.0 * k; ncols];
        for pc in &placed {
            if pc.cspan == 1 {
                let extra = if pc.cell.header { Some(Style::Bold) } else { None };
                let g = layout_iv_text(p, &pc.cell.text, font_sz, ink(), glass::link(out), f32::INFINITY, extra, revealed);
                col_w[pc.c] = col_w[pc.c].max((g.size().x + pad_x * 2.0).min(240.0 * k));
            }
        }
        let total: f32 = col_w.iter().sum();
        if total > 0.0 {
            let scale = avail_w / total;
            for w in &mut col_w {
                *w = (*w * scale).max(24.0);
            }
        }
        let mut col_x = Vec::with_capacity(ncols + 1);
        let mut cx = 0.0;
        for w in &col_w {
            col_x.push(cx);
            cx += *w;
        }
        col_x.push(cx);

        let mut row_h = vec![font_sz + pad_y * 2.0; nrows];
        let mut galleys = Vec::with_capacity(placed.len());
        for pc in &placed {
            let w = (col_x[pc.c + pc.cspan] - col_x[pc.c] - pad_x * 2.0).max(16.0);
            let extra = if pc.cell.header { Some(Style::Bold) } else { None };
            let g = layout_iv_text(p, &pc.cell.text, font_sz, ink(), glass::link(out), w, extra, revealed);
            if pc.rspan == 1 {
                row_h[pc.r] = row_h[pc.r].max(g.size().y + pad_y * 2.0);
            }
            galleys.push((pc, g));
        }
        for (pc, g) in &galleys {
            if pc.rspan > 1 {
                let need = g.size().y + pad_y * 2.0;
                let cur: f32 = row_h[pc.r..pc.r + pc.rspan].iter().sum();
                if need > cur {
                    row_h[pc.r + pc.rspan - 1] += need - cur;
                }
            }
        }
        let mut row_y = Vec::with_capacity(nrows + 1);
        let mut ry = 0.0;
        for h in &row_h {
            row_y.push(ry);
            ry += *h;
        }
        row_y.push(ry);

        let cells = galleys
            .into_iter()
            .map(|(pc, g)| {
                let r = Rect::from_min_max(pos2(col_x[pc.c], row_y[pc.r]), pos2(col_x[pc.c + pc.cspan], row_y[pc.r + pc.rspan]));
                (r, g, pc.cell)
            })
            .collect();
        Self { size: vec2(cx, ry), bordered, striped, row_y, cells }
    }

    pub(super) fn draw(
        &self,
        ui: &mut Ui,
        msg: i32,
        id: egui::Id,
        origin: egui::Pos2,
        pics: &dyn Fn(i64) -> Option<egui::TextureId>,
        revealed: bool,
    ) -> Option<Action> {
        if self.cells.is_empty() {
            return None;
        }
        let p = ui.painter().clone();
        let outer = Rect::from_min_size(origin, self.size);
        p.rect_filled(outer, 10.0, glass::veil(8));
        if self.striped {
            for (r, w) in self.row_y.windows(2).enumerate() {
                if r % 2 == 1 {
                    let band = Rect::from_min_max(pos2(outer.left(), origin.y + w[0]), pos2(outer.right(), origin.y + w[1]));
                    p.rect_filled(band, 0.0, glass::veil(10));
                }
            }
        }
        let mut action = None;
        for (i, (rel, g, cell)) in self.cells.iter().enumerate() {
            let cr = Rect::from_min_max(origin + rel.min.to_vec2(), origin + rel.max.to_vec2());
            if cell.header {
                p.rect_filled(cr, 0.0, glass::veil(20));
            }
            let inner = cr.shrink2(vec2(6.0, 3.0));
            let gx = match cell.align {
                IvAlign::Left => inner.left(),
                IvAlign::Center => inner.center().x - g.size().x / 2.0,
                IvAlign::Right => inner.right() - g.size().x,
            }
            .max(inner.left());
            let pos = pos2(gx, inner.center().y - g.size().y / 2.0);
            p.galley(pos, g.clone(), ink());
            paint_iv_text_overlays(&p, g, pos, &cell.text, pics, revealed);
            let click_rect = Rect::from_min_size(pos, g.size());
            action = text_click(ui, msg, id.with(("cell", i)), click_rect, g, &cell.text, revealed).or(action);
            if self.bordered {
                p.rect_stroke(cr, 0.0, egui::Stroke::new(1.0, glass::veil(34)), egui::StrokeKind::Inside);
            }
        }
        if !self.bordered {
            for y in &self.row_y[1..self.row_y.len().saturating_sub(1)] {
                p.hline(outer.x_range(), origin.y + *y, egui::Stroke::new(1.0, glass::veil(22)));
            }
        }
        if self.bordered {
            p.rect_stroke(outer, 10.0, egui::Stroke::new(1.0, glass::veil(38)), egui::StrokeKind::Inside);
        }
        action
    }
}

/// Stylized theme-aware map card; clicking returns the Google Maps URL to open.
pub(super) fn map_card(ui: &mut Ui, id: egui::Id, r: Rect, lat: f64, lon: f64, zoom: i32) -> Option<String> {
    let resp = ui.interact(r, id, Sense::click());
    let p = ui.painter();
    p.rect_filled(r, 12.0, glass::veil(20));
    p.rect_filled(r, 12.0, glass::rgba(ACCENT, if resp.hovered() { 30 } else { 18 }));
    let clip = p.with_clip_rect(r.shrink(1.0));
    let stroke = egui::Stroke::new(1.0, glass::veil(36));
    let seed = (lat * 1000.0).fract().abs() as f32 * 36.0;
    for k in 0..10 {
        let t = k as f32 * 26.0 + seed;
        clip.line_segment([pos2(r.left() + t, r.top()), pos2(r.left() + t - 36.0, r.bottom())], stroke);
        clip.line_segment([pos2(r.left(), r.top() + t * 0.55), pos2(r.right(), r.top() + t * 0.55 + 14.0)], stroke);
    }
    let pin = Rect::from_center_size(r.center() - vec2(0.0, 8.0), vec2(30.0, 30.0));
    icons::draw(p, pin, Icon::Location, glass::danger());
    let coords = format!("{lat:.4}, {lon:.4}");
    let g = p.layout_no_wrap(coords, FontId::proportional(11.5), glass::ON_DARK);
    let chip = Rect::from_center_size(pos2(r.center().x, r.bottom() - 18.0), g.size() + vec2(16.0, 8.0));
    p.rect_filled(chip, chip.height() / 2.0, Color32::from_black_alpha(130));
    p.galley(chip.center() - g.size() / 2.0, g, glass::ON_DARK);
    let url = format!("https://maps.google.com/?q={lat},{lon}&z={}", zoom.clamp(1, 20));
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.on_hover_text(&url).clicked().then_some(url)
}

/// Clickable channel card inside rich messages and Instant View.
pub(super) fn channel_card(ui: &mut Ui, id: egui::Id, r: Rect, cid: i64, title: &str, username: Option<&str>, participants: Option<i32>) -> bool {
    let resp = ui.interact(r, id, Sense::click());
    let p = ui.painter();
    p.rect_filled(r, 14.0, glass::veil(if resp.hovered() { 26 } else { 14 }));
    glass::avatar(p, pos2(r.left() + 28.0, r.center().y), 19.0, title, cid, None, None);
    let tx = r.left() + 56.0;
    let tw = (r.right() - 34.0 - tx).max(20.0);
    let bold = FontId::new(14.5, egui::FontFamily::Name(format::BOLD.into()));
    let mut job = LayoutJob::single_section(title.to_owned(), egui::TextFormat::simple(bold, ink()));
    job.wrap = TextWrapping::truncate_at_width(tw);
    p.galley(pos2(tx, r.top() + 10.0), p.layout_job(job), ink());
    let sub = match (username, participants) {
        (Some(u), Some(n)) => format!("@{u} · {}", lp!(n, ["{n} підписник", "{n} підписники", "{n} підписників"], ["{n} subscriber", "{n} subscribers"])),
        (Some(u), None) => format!("@{u}"),
        (None, Some(n)) => lp!(n, ["{n} підписник", "{n} підписники", "{n} підписників"], ["{n} subscriber", "{n} subscribers"]),
        (None, None) => l!("Канал", "Channel").to_owned(),
    };
    p.galley(pos2(tx, r.bottom() - 25.0), elided(ui, &sub, 12.5, ink_dim(), tw), ink_dim());
    icons::draw(p, Rect::from_center_size(pos2(r.right() - 18.0, r.center().y), vec2(16.0, 16.0)), Icon::ChevronRight, ink_dim());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_cell_placement_handles_spans() {
        let cell = |text: &str, cspan, rspan| IvTableCell { text: IvText::plain(text), header: false, align: IvAlign::Left, colspan: cspan, rowspan: rspan };
        let rows = vec![
            vec![cell("A", 1, 2), cell("B", 2, 1)],
            vec![cell("C", 1, 1), cell("D", 1, 1)],
        ];
        let (nr, nc, placed) = place_table_cells(&rows);
        assert_eq!((nr, nc), (2, 3));
        assert_eq!(placed.iter().map(|c| (c.r, c.c, c.rspan, c.cspan)).collect::<Vec<_>>(), vec![(0, 0, 2, 1), (0, 1, 1, 2), (1, 1, 1, 1), (1, 2, 1, 1)]);
    }
}
