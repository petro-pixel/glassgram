//! Voice transcription and AI summaries of long posts, as in Telegram Desktop. The "→A" button by
//! a voice message's waveform (or beside a round video) asks for the text and shows it under the
//! media, a second click folds it; long posts carry a "Summary" capsule that puts the AI summary
//! in place of the text, and its header goes back to the original.
//!
//! A finished transcription has thumbs under it (`messages.rateTranscribedAudio`) and stays with the
//! message in the cache. A shown summary has a menu to ask for it in another language or tone.
//!
//! Bubbles are free functions, so they read this state through the egui context, like effects do.

use std::sync::{Arc, Mutex};

use super::*;
use crate::backend::{AiTone, AiToneKey, Transcript};
use eframe::egui::{Galley, Painter};

/// Height of the "Summary" capsule and of the summary block's header.
const CAPSULE_H: f32 = 24.0;
const HEADER_H: f32 = 26.0;
/// The row of thumbs under a finished transcription.
const RATE_H: f32 = 26.0;
/// The demo has no live updates: a pending transcription asks again after this long.
const REASK_SECS: f64 = 1.2;
/// A live transcription still pending after this long may have missed its update: a click asks
/// again (the server just answers with where it is).
const STALE_SECS: f64 = 10.0;

#[derive(Default)]
pub(super) struct AiText {
    shelf: Shelf,
}

#[derive(Clone, Default)]
struct Shelf(Arc<Mutex<Board>>);

#[derive(Default)]
struct Board {
    heard: HashMap<(PeerId, i32), Heard>,
    briefs: HashMap<(PeerId, i32), Summary>,
    /// Demo: pending transcriptions ask again instead of waiting for `updateTranscribedAudio`.
    reask: bool,
    /// The built-in tones a summary can be asked in: (name for the server, title).
    tones: Vec<(String, String)>,
}

/// The transcription of one voice or round video message.
struct Heard {
    pending: bool,
    text: String,
    /// Unfolded under the media; a second click on "→A" folds it.
    shown: bool,
    /// When it was asked for or last answered.
    since: f64,
    /// The server's id of it, for rating; 0 while unknown.
    id: i64,
    /// Our thumb under it.
    rated: Option<bool>,
}

/// A language and a tone a summary is asked in; `None`: the post's own language, the default tone.
type Flavour = (Option<String>, Option<String>);

enum Summary {
    Loading,
    Ready {
        text: String,
        spans: Vec<format::Span>,
        shown: bool,
        /// What this summary is in.
        flavour: Flavour,
        /// Asked again in another flavour: the old text stays until the answer.
        next: Option<Flavour>,
    },
}

fn slot() -> egui::Id {
    egui::Id::unique("aitext-shelf")
}

fn with_board<R>(ctx: &egui::Context, f: impl FnOnce(&Board) -> R) -> Option<R> {
    let shelf = ctx.data(|d| d.get_temp::<Shelf>(slot()))?;
    let b = shelf.0.lock().ok()?;
    Some(f(&b))
}

/// Voice and round video messages from the server can be transcribed.
fn can_transcribe(m: &Msg) -> bool {
    m.id > 0 && m.media.as_ref().is_some_and(|i| matches!(i.kind, MediaKind::Voice | MediaKind::Round))
}

/// Room a voice message's card keeps for "→A" right of the waveform.
pub(super) fn button_w(m: &Msg) -> f32 {
    if can_transcribe(m) && m.media.as_ref().is_some_and(|i| i.kind == MediaKind::Voice) { 34.0 } else { 0.0 }
}

/// The "→A" button. `glassy`: it floats over the wallpaper (round videos), not inside a bubble.
pub(super) fn voice_button(ui: &Ui, m: &Msg, r: Rect, glassy: bool) -> Option<Action> {
    if !can_transcribe(m) {
        return None;
    }
    let now = ui.input(|i| i.time);
    let (pending, shown, reask) = with_board(ui.ctx(), |b| match b.heard.get(&(m.peer, m.id)) {
        Some(h) => (h.pending, h.shown, h.pending && b.reask && now - h.since > REASK_SECS),
        None => (false, false, false),
    })
    .unwrap_or_default();
    let p = ui.painter();
    let resp = ui.interact(r, ui.scope_id().with(("transcribe", m.id)), Sense::click());
    if glassy {
        glass::glass(p, r, Glass::tinted(r.height() / 2.0, glass::chrome(), if resp.hovered() { 170 } else { 120 }).frosted(1.0));
    } else {
        p.rect_filled(r, r.height() / 2.0, glass::veil(if resp.hovered() { 45 } else { 25 }));
    }
    if pending {
        bubbles::spinner(p, r.center(), 6.0);
        ui.ctx().request_repaint();
    } else if shown {
        icons::draw(p, Rect::from_center_size(r.center(), vec2(14.0, 14.0)), Icon::ChevronUp, ink());
    } else {
        p.text(r.center(), Align2::CENTER_CENTER, "→A", FontId::new(12.5, egui::FontFamily::Name(format::BOLD.into())), ink());
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let tip = if shown { l!("Згорнути текст", "Hide text") } else { l!("Розшифрувати голосове", "Transcribe voice message") };
    (resp.on_hover_text(tip).clicked() || reask).then_some(Action::Transcribe(m.id))
}

/// An unfolded transcription: its text and, once finished, the thumbs.
pub(super) struct Spoken {
    galley: Arc<Galley>,
    /// Thumbs are offered; holds our rating so far.
    rate: Option<Option<bool>>,
}

impl Spoken {
    /// Size it takes, thumbs included.
    pub(super) fn size(&self) -> egui::Vec2 {
        let g = self.galley.size();
        vec2(if self.rate.is_some() { g.x.max(2.0 * RATE_H) } else { g.x }, g.y + if self.rate.is_some() { RATE_H } else { 0.0 })
    }

    /// Paints it at `at`; a click on a thumb is the action.
    pub(super) fn draw(&self, ui: &Ui, m: &Msg, at: egui::Pos2) -> Option<Action> {
        let p = ui.painter();
        p.galley(at, self.galley.clone(), ink());
        let rated = self.rate?;
        let mut action = None;
        for (k, (icon, good)) in [(Icon::ThumbsUp, true), (Icon::ThumbsDown, false)].into_iter().enumerate() {
            let r = Rect::from_min_size(at + vec2(k as f32 * RATE_H, self.galley.size().y + 2.0), vec2(RATE_H, RATE_H - 2.0));
            let resp = ui.interact(r, ui.scope_id().with(("rate-transcript", m.id, good)), Sense::click());
            let mine = rated == Some(good);
            if resp.hovered() {
                p.rect_filled(r, r.height() / 2.0, glass::veil(25));
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let color = if mine { if m.out { ink() } else { ACCENT } } else { rgba(ink(), 140) };
            icons::draw(p, Rect::from_center_size(r.center(), vec2(14.0, 14.0)), icon, color);
            let tip = if good { l!("Розшифровка точна", "Transcription is accurate") } else { l!("Розшифровка неточна", "Transcription is wrong") };
            if resp.on_hover_text(tip).clicked() && !mine {
                action = Some(Action::RateTranscript(m.id, good));
            }
        }
        action
    }
}

/// The unfolded text of a transcription, laid out `width` wide; a partial one ends with "…".
pub(super) fn transcript(p: &Painter, m: &Msg, width: f32) -> Option<Spoken> {
    if !can_transcribe(m) {
        return None;
    }
    let (text, rate) = with_board(p.ctx(), |b| {
        b.heard.get(&(m.peer, m.id)).filter(|h| h.shown && !h.text.is_empty()).map(|h| (if h.pending { format!("{}…", h.text) } else { h.text.clone() }, (!h.pending && h.id != 0).then_some(h.rated)))
    })??;
    Some(Spoken { galley: p.layout(text, FontId::proportional(glass::msg_font() - 1.0), ink(), width), rate })
}

/// Under a row of the voice list: the "→A" button's text and its thumbs.
pub(super) fn shared_note(ui: &mut Ui, m: &Msg) -> Option<Action> {
    let w = ui.available_width() - 70.0;
    let spoken = transcript(ui.painter(), m, w)?;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), spoken.size().y + 8.0), Sense::hover());
    spoken.draw(ui, m, r.min + vec2(58.0, 0.0))
}

/// What a long post shows for its summary.
pub(super) enum Brief {
    /// The "Summary" capsule above the text, spinning while it loads.
    Offer { loading: bool },
    /// The summary in place of the text, and what it is in (`true`: another one is on its way).
    Shown(String, Vec<format::Span>, Flavour, bool),
}

/// A long post the server can summarize.
pub(super) fn brief(ctx: &egui::Context, m: &Msg) -> Option<Brief> {
    if m.id <= 0 || m.summary_lang.is_none() || m.text.is_empty() {
        return None;
    }
    let state = with_board(ctx, |b| match b.briefs.get(&(m.peer, m.id)) {
        Some(Summary::Loading) => Brief::Offer { loading: true },
        Some(Summary::Ready { text, spans, shown: true, flavour, next }) => Brief::Shown(text.clone(), spans.clone(), flavour.clone(), next.is_some()),
        _ => Brief::Offer { loading: false },
    });
    Some(state.unwrap_or(Brief::Offer { loading: false }))
}

impl Brief {
    /// Space it takes above the text.
    pub(super) fn head_h(&self) -> f32 {
        match self {
            Brief::Offer { .. } => CAPSULE_H + 6.0,
            Brief::Shown(..) => HEADER_H,
        }
    }

    /// The summary to lay out instead of the post's text.
    pub(super) fn text(&self) -> Option<(&str, &[format::Span])> {
        match self {
            Brief::Shown(text, spans, ..) => Some((text, spans)),
            Brief::Offer { .. } => None,
        }
    }

    /// The capsule, or the summary block's frame and header over `body_h` of text, `width` wide.
    pub(super) fn draw(&self, ui: &Ui, m: &Msg, at: egui::Pos2, width: f32, body_h: f32) -> Option<Action> {
        let p = ui.painter();
        let accent = if m.out { ink() } else { ACCENT };
        let label = FontId::new(12.5, egui::FontFamily::Name(format::BOLD.into()));
        let id = ui.scope_id().with(("summary", m.id));
        match self {
            Brief::Offer { loading } => {
                let g = p.layout_no_wrap(l!("Підсумок", "Summary").to_owned(), label, accent);
                let r = Rect::from_min_size(at, vec2(g.size().x + 40.0, CAPSULE_H));
                let hovered = ui.rect_contains_pointer(r);
                p.rect_filled(r, CAPSULE_H / 2.0, rgba(accent, if hovered { 50 } else { 28 }));
                let icon = Rect::from_center_size(pos2(r.left() + 16.0, r.center().y), vec2(14.0, 14.0));
                if *loading {
                    bubbles::spinner(p, icon.center(), 5.5);
                    ui.ctx().request_repaint();
                } else {
                    icons::draw(p, icon, Icon::Sparkles, accent);
                }
                p.galley(pos2(r.left() + 28.0, r.center().y - g.size().y / 2.0), g, accent);
                let resp = ui.interact(r, id, Sense::click());
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                resp.on_hover_text(l!("Короткий підсумок від ШІ", "Short AI summary")).clicked().then_some(Action::Summary(m.id))
            }
            Brief::Shown(_, _, flavour, loading) => {
                // A quote-like block: a light veil and a stripe, not glass on the bubble's glass.
                let frame = Rect::from_min_size(at - vec2(8.0, 2.0), vec2(width + 14.0, HEADER_H + body_h + 6.0));
                p.rect_filled(frame, 10.0, rgba(accent, 22));
                glass::stripe(p, Rect::from_min_size(frame.min, vec2(3.0, frame.height())), &[accent]);
                let icon = Rect::from_min_size(at + vec2(0.0, 3.0), vec2(14.0, 14.0));
                if *loading {
                    bubbles::spinner(p, icon.center(), 5.5);
                    ui.ctx().request_repaint();
                } else {
                    icons::draw(p, icon, Icon::Sparkles, accent);
                }
                let title = p.layout_no_wrap(l!("Підсумок від ШІ", "AI summary").to_owned(), label, accent);
                let tw = title.size().x;
                p.galley(pos2(at.x + 20.0, at.y + 10.0 - title.size().y / 2.0), title, accent);
                // The title and its arrow open the language and tone menu.
                let arrow = Rect::from_center_size(pos2(at.x + 20.0 + tw + 10.0, at.y + 10.0), vec2(14.0, 14.0));
                icons::draw(p, arrow, Icon::ChevronDown, accent);
                let menu = ui.interact(Rect::from_min_max(at, pos2(arrow.right() + 4.0, at.y + HEADER_H)), id.with("menu"), Sense::click());
                if menu.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                let mut action = flavour_menu(&menu, m.id, flavour);
                let back = p.text(pos2(at.x + width, at.y + 10.0), Align2::RIGHT_CENTER, l!("Показати оригінал", "Show original"), FontId::proportional(12.0), glass::link(m.out));
                let resp = ui.interact(back.expand(4.0), id, Sense::click());
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if resp.on_hover_text(l!("Повернути повний текст", "Back to the full text")).clicked() {
                    action = Some(Action::Summary(m.id));
                }
                action
            }
        }
    }
}

/// The menu of a shown summary: the language to ask it in, then the tone.
fn flavour_menu(opener: &egui::Response, id: i32, now: &Flavour) -> Option<Action> {
    let tones = with_board(&opener.ctx, |b| b.tones.clone()).unwrap_or_default();
    let mut picked: Option<Flavour> = None;
    egui::Popup::menu(opener).gap(6.0).width(220.0).show(|ui| {
        ui.label(egui::RichText::new(l!("Мова підсумку", "Summary language")).size(12.5).color(ink_dim()));
        if glass::menu_button(ui, if now.0.is_none() { Icon::Check } else { Icon::Globe }, l!("Мова допису", "Language of the post")).clicked() {
            picked = Some((None, now.1.clone()));
        }
        for (code, name) in super::translate::LANGS {
            if glass::menu_button(ui, if now.0.as_deref() == Some(code) { Icon::Check } else { Icon::Globe }, name).clicked() {
                picked = Some((Some(code.to_owned()), now.1.clone()));
            }
        }
        if !tones.is_empty() {
            ui.separator();
            ui.label(egui::RichText::new(l!("Тон", "Tone")).size(12.5).color(ink_dim()));
            if glass::menu_button(ui, if now.1.is_none() { Icon::Check } else { Icon::Sparkles }, l!("Звичайний", "Default")).clicked() {
                picked = Some((now.0.clone(), None));
            }
            for (key, title) in &tones {
                if glass::menu_button(ui, if now.1.as_deref() == Some(key) { Icon::Check } else { Icon::Sparkles }, title).clicked() {
                    picked = Some((now.0.clone(), Some(key.clone())));
                }
            }
        }
    });
    picked.filter(|f| f != now).map(|(lang, tone)| Action::SummaryAs(id, lang, tone))
}

impl App {
    fn ai_board(&self) -> Option<std::sync::MutexGuard<'_, Board>> {
        self.ctx.data_mut(|d| d.insert_temp(slot(), self.ai_text.shelf.clone()));
        self.ai_text.shelf.0.lock().ok()
    }

    /// "→A": asks for the text, then folds and unfolds it.
    pub(super) fn transcribe(&mut self, peer: PeerId, id: i32) {
        let now = self.ctx.input(|i| i.time);
        let demo = self.demo;
        let ask = {
            let Some(mut b) = self.ai_board() else { return };
            b.reask = demo;
            match b.heard.get_mut(&(peer, id)) {
                // The live update normally finishes it; a click asks again only if it seems lost.
                Some(h) if h.pending => {
                    let again = demo || now - h.since > STALE_SECS;
                    if again {
                        h.since = now;
                    }
                    again
                }
                Some(h) => {
                    h.shown = !h.shown;
                    false
                }
                None => {
                    b.heard.insert((peer, id), Heard { pending: true, text: String::new(), shown: true, since: now, id: 0, rated: None });
                    true
                }
            }
        };
        // The lock is gone: the demo answers inside `send`.
        if ask {
            self.send(Cmd::Transcribe { peer, id });
        }
    }

    pub(super) fn on_transcribed(&mut self, peer: PeerId, id: i32, result: Result<Transcript, String>) {
        let now = self.ctx.input(|i| i.time);
        let t = match result {
            Ok(t) => t,
            Err(e) => {
                if let Some(mut b) = self.ai_board() {
                    b.heard.remove(&(peer, id));
                }
                self.toast = Some((e, 0.0, true));
                return;
            }
        };
        if let Some(mut b) = self.ai_board()
            // Updates for messages we never asked about (another device did) are not shown.
            && let Some(h) = b.heard.get_mut(&(peer, id))
        {
            h.pending = t.pending;
            if !t.text.is_empty() || !t.pending {
                h.text = t.text;
            }
            // A new transcription of the message is a new thing to rate.
            if t.id != 0 && t.id != h.id {
                h.id = t.id;
                h.rated = None;
            }
            h.since = now;
        }
        if let Some((left, until)) = t.trial {
            self.toast = Some((trial_note(left, until), 0.0, false));
        }
    }

    /// Cached transcriptions come with the history: a click on "→A" shows them without asking.
    pub(super) fn remember_transcripts(&self, msgs: &[Msg]) {
        let Some(mut b) = self.ai_board() else { return };
        for m in msgs {
            if let Some(t) = &m.transcript {
                b.heard.entry((m.peer, m.id)).or_insert(Heard { pending: false, text: t.text.clone(), shown: false, since: 0.0, id: t.id, rated: t.rated });
            }
        }
    }

    /// A thumb under a finished transcription.
    pub(super) fn rate_transcript(&mut self, peer: PeerId, id: i32, good: bool) {
        let transcription = {
            let Some(mut b) = self.ai_board() else { return };
            let Some(h) = b.heard.get_mut(&(peer, id)).filter(|h| !h.pending && h.id != 0) else { return };
            h.rated = Some(good);
            h.id
        };
        self.send(Cmd::RateTranscript { peer, id, transcription, good });
    }

    /// The built-in tones the summary menu offers (the editor's own ones can't be named here).
    pub(super) fn ai_text_tones(&self, tones: &[AiTone]) {
        if let Some(mut b) = self.ai_board() {
            b.tones = tones.iter().filter_map(|t| matches!(&t.key, AiToneKey::Default(_)).then(|| (if let AiToneKey::Default(k) = &t.key { k.clone() } else { String::new() }, t.title.clone()))).collect();
        }
    }

    /// "Summary" asks for it once, then switches between it and the original.
    pub(super) fn summary(&mut self, peer: PeerId, id: i32) {
        let ask = {
            let Some(mut b) = self.ai_board() else { return };
            match b.briefs.get_mut(&(peer, id)) {
                Some(Summary::Loading) => false,
                Some(Summary::Ready { shown, .. }) => {
                    *shown = !*shown;
                    false
                }
                None => {
                    b.briefs.insert((peer, id), Summary::Loading);
                    true
                }
            }
        };
        if ask {
            self.want_ai_tones();
            self.send(Cmd::Summarize { peer, id, to_lang: None, tone: None });
        }
    }

    /// The summary again in another language or tone, from its menu.
    pub(super) fn summary_as(&mut self, peer: PeerId, id: i32, to_lang: Option<String>, tone: Option<String>) {
        {
            let Some(mut b) = self.ai_board() else { return };
            match b.briefs.get_mut(&(peer, id)) {
                Some(Summary::Ready { next, flavour, .. }) if next.is_none() && *flavour != (to_lang.clone(), tone.clone()) => *next = Some((to_lang.clone(), tone.clone())),
                _ => return,
            }
        }
        self.send(Cmd::Summarize { peer, id, to_lang, tone });
    }

    pub(super) fn on_summarized(&mut self, peer: PeerId, id: i32, result: Result<(String, Vec<format::Span>), String>) {
        let Some(mut b) = self.ai_board() else { return };
        let asked = match b.briefs.get_mut(&(peer, id)) {
            Some(Summary::Ready { next, .. }) => next.take(),
            _ => None,
        };
        match result {
            Ok((text, spans)) => {
                b.briefs.insert((peer, id), Summary::Ready { text, spans, shown: true, flavour: asked.unwrap_or_default(), next: None });
            }
            Err(e) => {
                // A failed second ask leaves the summary we have.
                if asked.is_none() {
                    b.briefs.remove(&(peer, id));
                }
                drop(b);
                self.toast = Some((e, 0.0, true));
            }
        }
    }

    /// Demo: the partial text came, so the next ask gets the whole one.
    pub fn demo_transcribing(&self, peer: PeerId, id: i32) -> bool {
        self.ai_text.shelf.0.lock().is_ok_and(|b| b.heard.get(&(peer, id)).is_some_and(|h| h.pending && !h.text.is_empty()))
    }
}

/// Without Premium the server counts free transcriptions: how many are left, or when more come.
pub(super) fn trial_note(left: i32, until: i64) -> String {
    if left > 0 || until <= 0 {
        return lp!(
            left,
            ["Залишилася {n} безкоштовна розшифровка", "Залишилося {n} безкоштовні розшифровки", "Залишилося {n} безкоштовних розшифровок"],
            ["{n} free transcription left", "{n} free transcriptions left"]
        );
    }
    let when = jiff::Timestamp::from_second(until).map(|t| t.to_zoned(jiff::tz::TimeZone::system()).strftime("%d.%m %H:%M").to_string()).unwrap_or_default();
    lf!("Безкоштовні розшифровки скінчилися до {when}", "No free transcriptions left until {when}")
}
