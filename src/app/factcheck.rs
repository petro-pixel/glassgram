//! Fact checks under messages, as in Telegram Desktop: a "Fact check" block under the text with
//! the checkers' clarification and their country; a long one folds to a few lines. Messages the
//! server marks `need_check` ask `messages.getFactCheck` once they are on screen, in batches per
//! chat, and the answer is kept per message for the session (and in the cache). Checkers (the app
//! config's `can_edit_factcheck`) add, change and remove them from a channel post's menu.
//!
//! Bubbles are free functions, so they read this state through the egui context, like effects do.

use std::sync::{Arc, Mutex};

use super::*;
use crate::backend::{CountryCode, FACT_CHECK_BATCH, FactCheck};
use eframe::egui::{Galley, Painter};

/// A folded fact check shows this many lines.
const FOLDED_ROWS: usize = 4;
const HEADER_H: f32 = 20.0;
const PAD: f32 = 6.0;

#[derive(Default)]
pub(super) struct FactChecks {
    shelf: Shelf,
    /// The app config was asked whether we are a checker.
    rights_asked: bool,
    /// Longest fact check the server takes, in characters.
    limit: usize,
    /// The box writing a fact check.
    editor: Option<Editor>,
}

impl FactChecks {
    /// Country names for "provided by fact checkers in …": the list "Change number" uses.
    pub(super) fn countries(&self, codes: &[CountryCode]) {
        if let Ok(mut b) = self.shelf.0.lock() {
            b.countries = codes.iter().map(|c| (c.iso2.to_uppercase(), c.name.clone())).collect();
        }
    }
}

/// Names of countries by ISO code in the interface language, for "only for users from …"; the codes
/// themselves until the list arrives (it is asked for with the next fact check pass).
pub(super) fn country_names(ctx: &egui::Context, codes: &[String]) -> String {
    let Some(shelf) = shelf(ctx) else { return codes.join(", ") };
    let Ok(mut b) = shelf.0.lock() else { return codes.join(", ") };
    b.countries_wanted |= b.countries.is_empty();
    codes.iter().map(|c| b.countries.get(&c.to_uppercase()).cloned().unwrap_or_else(|| c.to_uppercase())).collect::<Vec<_>>().join(", ")
}

/// A fact check being written for a post.
struct Editor {
    peer: PeerId,
    id: i32,
    /// Markup, as in the message field.
    text: String,
    /// The post had one: an empty text removes it.
    existed: bool,
}

#[derive(Clone, Default)]
struct Shelf(Arc<Mutex<Board>>);

#[derive(Default)]
struct Board {
    /// Fresh fact checks from `messages.getFactCheck`, over what the message arrived with.
    got: HashMap<(PeerId, i32), FactCheck>,
    /// Asked once per session: the answer, even an empty one, is final.
    asked: HashSet<(PeerId, i32)>,
    /// Shown this frame and still stale.
    wanted: Vec<(PeerId, i32)>,
    /// Unfolded long fact checks.
    open: HashSet<(PeerId, i32)>,
    /// We are a fact checker.
    can_edit: bool,
    /// Country names by upper-case ISO code, in the interface language.
    countries: HashMap<String, String>,
    /// A fact check with a country was laid out: its name is wanted.
    countries_wanted: bool,
    countries_asked: bool,
}

impl Board {
    /// What is shown for `key`: a fresh fetch over what the message arrived with.
    fn check(&self, key: (PeerId, i32), m: &Msg) -> Option<FactCheck> {
        self.got.get(&key).cloned().or_else(|| m.factcheck.clone()).filter(|c| !c.text.is_empty())
    }
}

fn slot() -> egui::Id {
    egui::Id::unique("factcheck-shelf")
}

fn shelf(ctx: &egui::Context) -> Option<Shelf> {
    ctx.data(|d| d.get_temp::<Shelf>(slot()))
}

/// The fact check laid out for a bubble.
pub(super) struct Block {
    body: Arc<Galley>,
    footer: Arc<Galley>,
    /// "Show more" / "Show less" for a long one.
    toggle: Option<&'static str>,
    pub(super) width: f32,
}

impl Block {
    /// The fact check of `m` with a text, `width` wide at most.
    pub(super) fn layout(p: &Painter, m: &Msg, width: f32) -> Option<Self> {
        let key = (m.peer, m.id);
        let shelf = shelf(p.ctx());
        let (check, open, country) = match shelf.as_ref().and_then(|s| s.0.lock().ok()) {
            Some(mut b) => {
                let check = b.check(key, m);
                let code = check.as_ref().map(|c| c.country.to_uppercase()).unwrap_or_default();
                b.countries_wanted |= !code.is_empty() && b.countries.is_empty();
                let country = b.countries.get(&code).cloned().unwrap_or(code);
                (check, b.open.contains(&key), country)
            }
            None => (m.factcheck.clone().filter(|c| !c.text.is_empty()), false, String::new()),
        };
        let check = check?;
        let inner = width - 14.0;
        let font = glass::msg_font() - 1.0;
        let job = |rows: usize| {
            let mut job = format::layout(&check.text, &check.spans, font, ink(), glass::link(m.out), inner, true);
            job.wrap.max_rows = rows;
            p.layout_job(job)
        };
        let full = job(usize::MAX);
        let long = full.rows.len() > FOLDED_ROWS + 1;
        let body = if long && !open { job(FOLDED_ROWS) } else { full };
        let toggle = long.then(|| if open { l!("Згорнути", "Show less") } else { l!("Показати більше", "Show more") });
        let note = if country.is_empty() {
            l!("Це роз'яснення надали фактчекери.", "This clarification was provided by fact checkers.").to_owned()
        } else {
            lf!("Це роз'яснення надали фактчекери ({country}).", "This clarification was provided by fact checkers in {country}.")
        };
        let footer = p.layout(note, FontId::proportional(11.5), rgba(ink(), 150), inner);
        let natural = body.size().x.max(footer.size().x).max(150.0) + 14.0;
        Some(Self { body, footer, toggle, width: natural.min(width) })
    }

    pub(super) fn height(&self) -> f32 {
        PAD + HEADER_H + self.body.size().y + 4.0 + self.footer.size().y + PAD
    }

    /// The block at `at`, `width` wide: a quote-like frame with the header, text and the country.
    pub(super) fn draw(self, ui: &Ui, m: &Msg, at: egui::Pos2, width: f32) {
        let p = ui.painter();
        let accent = if m.out { ink() } else { ACCENT };
        let frame = Rect::from_min_size(at, vec2(width, self.height()));
        // A light veil and a stripe, like a quote: no glass on the bubble's glass.
        p.rect_filled(frame, 8.0, rgba(accent, 22));
        glass::stripe(p, Rect::from_min_size(frame.min, vec2(3.0, frame.height())), &[accent]);
        let x = at.x + 10.0;
        let head = pos2(x, at.y + PAD + HEADER_H / 2.0);
        p.text(head, Align2::LEFT_CENTER, l!("Перевірка фактів", "Fact check"), FontId::new(13.0, egui::FontFamily::Name(format::BOLD.into())), accent);
        let body_at = pos2(x, at.y + PAD + HEADER_H);
        let body_h = self.body.size().y;
        p.galley(body_at, self.body, ink());
        p.galley(pos2(x, body_at.y + body_h + 4.0), self.footer, rgba(ink(), 150));
        let Some(label) = self.toggle else { return };
        let r = p.text(pos2(frame.right() - 8.0, head.y), Align2::RIGHT_CENTER, label, FontId::proportional(12.0), glass::link(m.out));
        let resp = ui.interact(r.expand(4.0), ui.scope_id().with(("factcheck", m.id)), Sense::click());
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked()
            && let Some(s) = shelf(ui.ctx())
            && let Ok(mut b) = s.0.lock()
        {
            let key = (m.peer, m.id);
            if !b.open.remove(&key) {
                b.open.insert(key);
            }
        }
    }
}

/// "Add fact check" / "Edit fact check" in a channel post's menu, for checkers only. As in
/// Telegram Desktop, round videos and stickers can't have one.
pub(super) fn menu(ui: &mut Ui, m: &Msg, chat: Option<&ChatInfo>, action: &mut Option<Action>) {
    if m.id <= 0 || !chat.is_some_and(|c| c.kind == ChatKind::Channel) || m.sticker.is_some() || m.media.as_ref().is_some_and(|i| i.kind == MediaKind::Round) {
        return;
    }
    let Some(has) = shelf(ui.ctx()).as_ref().and_then(|s| s.0.lock().ok()).filter(|b| b.can_edit).map(|b| b.check((m.peer, m.id), m).is_some()) else { return };
    let label = if has { l!("Змінити перевірку фактів", "Edit fact check") } else { l!("Додати перевірку фактів", "Add fact check") };
    if glass::menu_button(ui, Icon::Info, label).clicked() {
        *action = Some(Action::FactCheck(m.id));
    }
}

/// A drawn bubble: a stale fact check on screen asks for its text after this frame.
pub(super) fn want(ui: &Ui, m: &Msg, rect: Rect) {
    if m.id <= 0 || !m.factcheck.as_ref().is_some_and(|c| c.need_check) || !ui.is_rect_visible(rect) {
        return;
    }
    if let Some(s) = shelf(ui.ctx())
        && let Ok(mut b) = s.0.lock()
        && !b.asked.contains(&(m.peer, m.id))
    {
        b.wanted.push((m.peer, m.id));
    }
}

impl App {
    /// After the history is drawn: asks for the fact checks its bubbles wanted.
    pub(super) fn fact_check_frame(&mut self, peer: PeerId) {
        self.ctx.data_mut(|d| d.insert_temp(slot(), self.fact_checks.shelf.clone()));
        if !self.fact_checks.rights_asked {
            self.fact_checks.rights_asked = true;
            self.send(Cmd::LoadFactCheckRights);
        }
        let (ids, countries) = {
            let Ok(mut b) = self.fact_checks.shelf.0.lock() else { return };
            let wanted = std::mem::take(&mut b.wanted);
            let mut ids: Vec<i32> = wanted.into_iter().filter(|k| k.0 == peer && b.asked.insert(*k)).map(|k| k.1).collect();
            ids.sort_unstable();
            let countries = b.countries_wanted && !b.countries_asked;
            b.countries_asked |= countries;
            (ids, countries)
        };
        // The lock is gone: the demo answers inside `send`.
        for batch in ids.chunks(FACT_CHECK_BATCH) {
            self.send(Cmd::LoadFactChecks { peer, ids: batch.to_vec() });
        }
        if countries {
            self.send(Cmd::LoadCountries(self.settings.lang.code().to_owned()));
        }
    }

    pub(super) fn on_fact_check_rights(&mut self, can_edit: bool, limit: usize) {
        self.fact_checks.limit = limit;
        if let Ok(mut b) = self.fact_checks.shelf.0.lock() {
            b.can_edit = can_edit;
        }
    }

    /// "Add fact check" / "Edit fact check": the box, with the current text as markup.
    pub(super) fn open_fact_check(&mut self, peer: PeerId, id: i32) {
        let Some(m) = self.find(peer, id) else { return };
        let current = self.fact_checks.shelf.0.lock().ok().and_then(|b| b.check((peer, id), m));
        let text = current.as_ref().map(|c| format::to_markup(&c.text, &c.spans)).unwrap_or_default();
        self.fact_checks.editor = Some(Editor { peer, id, text, existed: current.is_some() });
    }

    /// The box writing a fact check, as Telegram Desktop's: the text with what is left of its
    /// limit, Cancel and Save (Remove when the text of an existing one is cleared).
    pub(super) fn fact_check_view(&mut self, ui: &mut Ui) {
        if self.fact_checks.editor.is_none() {
            return;
        }
        let limit = if self.fact_checks.limit > 0 { self.fact_checks.limit } else { 1024 };
        let inner = super::polls::modal(ui, "factcheck-edit", 440.0, 300.0);
        let Some(e) = &mut self.fact_checks.editor else { return };
        let p = ui.painter().clone();
        p.text(inner.left_top(), Align2::LEFT_TOP, l!("Перевірка фактів", "Fact check"), FontId::proportional(17.0), ink());
        let field = Rect::from_min_max(pos2(inner.left(), inner.top() + 34.0), pos2(inner.right(), inner.bottom() - 68.0));
        // Enter breaks the line, as the text is long; Ctrl+Enter saves.
        let (resp, submitted) = glass::text_area(ui, field, &mut e.text, l!("Додайте факти або контекст", "Add facts or context"), egui::Modifiers::COMMAND);
        if !resp.has_focus() && e.text.is_empty() {
            resp.request_focus();
        }
        let left = limit as i64 - e.text.chars().count() as i64;
        let count_color = if left < 0 { glass::danger() } else { ink_dim() };
        p.text(pos2(inner.right() - 4.0, field.bottom() + 6.0), Align2::RIGHT_TOP, left.to_string(), FontId::proportional(12.5), count_color);
        let buttons = Rect::from_min_max(pos2(inner.left(), inner.bottom() - 36.0), inner.max);
        let half = (buttons.width() - 8.0) / 2.0;
        let empty = e.text.trim().is_empty();
        // Nothing to save for a post that had none.
        let ok = left >= 0 && (e.existed || !empty);
        let esc = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        let cancel = glass::button(ui, Rect::from_min_size(buttons.min, vec2(half, buttons.height())), "factcheck-cancel", l!("Скасувати", "Cancel"), false, true).clicked();
        let label = if e.existed && empty { l!("Видалити", "Remove") } else { l!("Зберегти", "Save") };
        let save = glass::button(ui, Rect::from_min_size(pos2(buttons.right() - half, buttons.top()), vec2(half, buttons.height())), "factcheck-save", label, true, ok).clicked();
        if (save || submitted) && ok {
            let cmd = Cmd::EditFactCheck { peer: e.peer, id: e.id, text: e.text.trim().to_owned() };
            self.fact_checks.editor = None;
            self.send(cmd);
        } else if cancel || esc {
            self.fact_checks.editor = None;
        }
    }

    pub(super) fn fact_check_open(&self) -> bool {
        self.fact_checks.editor.is_some()
    }

    pub(super) fn on_fact_checks(&mut self, peer: PeerId, checks: Vec<(i32, FactCheck)>) {
        if let Ok(mut b) = self.fact_checks.shelf.0.lock() {
            b.got.extend(checks.into_iter().map(|(id, c)| ((peer, id), c)));
        }
        self.ctx.request_repaint();
    }
}
