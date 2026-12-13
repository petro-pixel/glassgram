//! Name colour, profile colour and emoji status, as in Telegram Desktop: authors' names and reply
//! stripes in their own colour, an emoji status after the name, and the pickers in My Account.

use super::*;
use crate::backend::{ChatDetails, ColorOption, Profile, ProfileCover, StatusLook};
use eframe::egui::{Painter, Pos2, Vec2};

/// Side of an emoji status after a name.
pub(super) const STATUS_PT: f32 = 18.0;
const SWATCH: f32 = 34.0;
/// Rings of pattern emoji around the avatar: (radius, count, side, opacity), fading outwards.
const COVER_RINGS: [(f32, usize, f32, u8); 3] = [(64.0, 8, 18.0, 70), (96.0, 12, 15.0, 46), (130.0, 16, 12.0, 28)];
/// Terms a status can be set for, as Telegram offers them; `None` keeps it until changed.
const STATUS_TERMS: [Option<i64>; 5] = [None, Some(3600), Some(2 * 3600), Some(8 * 3600), Some(2 * 86400)];

/// (colour, background pattern), as a profile keeps them.
type Look = (Option<i32>, Option<i64>);

/// The pickers of My Account.
#[derive(Default)]
pub(super) struct NameColors {
    /// Emoji statuses to pick from; `None` until they come.
    statuses: Option<Vec<i64>>,
    /// Emoji to pick a background pattern from; `None` until they come.
    patterns: Option<Vec<i64>>,
    /// Name colour and pattern picked and not saved yet.
    name: Option<Look>,
    /// The same for the profile cover.
    profile: Option<Look>,
    /// The term, in seconds, for the next status; `None`: until changed.
    term: Option<i64>,
}

impl App {
    pub(super) fn on_peer_colors(&mut self, names: Vec<ColorOption>, profiles: Vec<ColorOption>) {
        let plain = |l: Vec<ColorOption>| l.into_iter().map(|o| (o.id, o.light, o.dark)).collect();
        glass::set_peer_colors(plain(names), plain(profiles));
    }

    pub(super) fn on_emoji_statuses(&mut self, ids: Vec<i64>) {
        self.name_colors.statuses = Some(ids);
    }

    pub(super) fn on_background_emojis(&mut self, ids: Vec<i64>) {
        self.name_colors.patterns = Some(ids);
    }

    /// A status changed live: the chat row, our own profile and an open info panel follow it.
    pub(super) fn on_user_status(&mut self, peer: PeerId, look: StatusLook) {
        // Saved Messages shares our id and never wears a status.
        if let Some(c) = self.chat_mut(peer).filter(|c| c.kind != ChatKind::Saved) {
            c.emoji_status = look.id;
            c.emoji_until = look.until;
        }
        if self.profile.id == Some(peer) {
            self.profile.emoji_status = look.id;
            self.profile.emoji_until = look.until;
            self.profile.status_gift = look.cover.is_some();
        }
        if let Some(d) = self.info.as_mut().filter(|i| i.peer == peer).and_then(|i| i.details.as_mut()) {
            d.status_cover = look.cover;
        }
    }

    /// The pattern in quotes of a message's author; ours for our own messages.
    pub(super) fn author_pattern(&self, m: &Msg) -> Option<i64> {
        if m.out { self.profile.color.1 } else { m.sender_pattern }
    }

    /// The name colour of a message's author; ours for our own messages.
    pub(super) fn author_color(&self, m: &Msg) -> Option<i32> {
        if m.out { self.profile.color.0.or(self.profile.id.map(crate::backend::default_color)) } else { m.sender_color }
    }

    /// My Account opened: pickers start from the saved values.
    pub(super) fn open_name_colors(&mut self) {
        self.name_colors.name = None;
        self.name_colors.profile = None;
        self.name_colors.term = None;
        if self.name_colors.statuses.is_none() {
            self.send(Cmd::LoadEmojiStatuses);
        }
        if self.name_colors.patterns.is_none() {
            self.send(Cmd::LoadBackgroundEmojis);
        }
    }
}

/// The colour of a message author's name. Messages cached before colours were kept fall back
/// to a colour picked from the name.
pub(super) fn sender_color(m: &Msg) -> Color32 {
    match m.sender_color {
        Some(c) => glass::peer_color(c),
        None => glass::name_color(m.sender.len() as i64 * 31 + m.sender.chars().next().map_or(0, |c| c as i64)),
    }
}

/// Draws an emoji status at the left middle of `at`; returns the width it took (0 without one).
pub(super) fn status_after(p: &Painter, at: Pos2, status: Option<i64>, side: f32) -> f32 {
    let Some(id) = status else { return 0.0 };
    custom_emoji::paint_id(p, id, Rect::from_min_size(pos2(at.x + 4.0, at.y - side / 2.0), Vec2::splat(side)));
    side + 4.0
}

/// A chat's emoji status while it lasts; the frame is asked for when it runs out, since no update
/// announces that.
pub(super) fn live_status(ctx: &egui::Context, chat: &ChatInfo) -> Option<i64> {
    let id = chat.emoji_status?;
    let Some(until) = chat.emoji_until else { return Some(id) };
    let left = until as i64 - jiff::Timestamp::now().as_second();
    if left <= 0 {
        return None;
    }
    ctx.request_repaint_after(std::time::Duration::from_secs(left as u64));
    Some(id)
}

/// The cover to show: a worn collectible's goes over the profile colour.
pub(super) fn shown_cover(d: &ChatDetails, status: Option<i64>) -> Option<&ProfileCover> {
    let worn = d.status_cover.as_ref().filter(|_| status.is_some());
    worn.or(Some(&d.cover)).filter(|c| c.color.is_some() || c.pattern.is_some())
}

/// A profile cover: its gradient, the pattern in rings around the avatar, the gift's name.
pub(super) fn paint_cover(ui: &Ui, r: Rect, c: &ProfileCover, center: Pos2) {
    let p = ui.painter();
    match c.color.map(glass::profile_tones) {
        Some(t) => glass::gradient_rect(p, r, 18.0, t[0], t.get(1).copied().unwrap_or(t[0])),
        None => {
            p.rect_filled(r, 18.0, glass::veil(10));
        }
    }
    let tint = if c.color.is_some() { glass::ON_DARK } else { ink() };
    if let Some(id) = c.pattern {
        // The name and the status line stay clear of it.
        let text = Rect::from_center_size(pos2(center.x, center.y + 69.0), vec2(r.width().min(240.0), 56.0));
        for (radius, count, side, alpha) in COVER_RINGS {
            for k in 0..count {
                // Every other ring is turned half a step, so the emoji don't line up in rays.
                let turn = if count % 8 == 0 { 0.5 } else { 0.0 };
                let at = center + Vec2::angled((k as f32 + turn) / count as f32 * std::f32::consts::TAU) * radius;
                let cell = Rect::from_center_size(at, Vec2::splat(side));
                if r.shrink(2.0).contains_rect(cell) && !text.intersects(cell) {
                    custom_emoji::paint_tinted(p, id, cell, glass::rgba(tint, alpha));
                }
            }
        }
    }
    if !c.gift.is_empty() {
        p.galley(r.min + vec2(12.0, 8.0), elided(ui, &c.gift, 11.0, tint, r.width() - 24.0), tint);
    }
}

/// The author's pattern at the right end of a quote, faint behind the text.
pub(super) fn quote_pattern(p: &Painter, r: Rect, pattern: Option<i64>, tone: Color32) {
    let Some(id) = pattern else { return };
    for (dx, dy, side, alpha) in [(16.0, -6.0, 16.0, 60), (36.0, 8.0, 13.0, 40), (56.0, -7.0, 11.0, 26)] {
        let cell = Rect::from_center_size(pos2(r.right() - dx, r.center().y + dy), Vec2::splat(side));
        if r.contains_rect(cell) {
            custom_emoji::paint_tinted(p, id, cell, glass::rgba(tone, alpha));
        }
    }
}

/// A round swatch; several tones share it in slices, like the multi-colour stripes.
fn swatch(ui: &mut Ui, tones: &[Color32], selected: bool, locked: bool, label: &str) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(SWATCH), Sense::click());
    a11y::radio(&resp, selected, &locked_label(label, locked));
    let p = ui.painter();
    let c = r.center();
    let rad = SWATCH / 2.0 - 4.0;
    match tones {
        [] => {}
        [one] => {
            p.circle_filled(c, rad, *one);
        }
        [a, rest @ ..] => {
            p.circle_filled(c, rad, *a);
            // The other tones fill the lower right, as Telegram Desktop shows two-tone colours.
            for (k, t) in rest.iter().enumerate() {
                let start = std::f32::consts::FRAC_PI_4 * (1.0 - 4.0 * k as f32 / rest.len() as f32) - std::f32::consts::PI;
                let span = std::f32::consts::PI / rest.len() as f32;
                let pts: Vec<Pos2> = std::iter::once(c).chain((0..=16).map(|i| c + Vec2::angled(-(start + span * i as f32 / 16.0)) * rad)).collect();
                p.add(egui::Shape::convex_polygon(pts, *t, egui::Stroke::NONE));
            }
        }
    }
    if selected {
        p.circle_stroke(c, SWATCH / 2.0 - 1.0, egui::Stroke::new(2.0, tones.first().copied().unwrap_or(ink())));
    }
    if locked {
        icons::draw(p, Rect::from_center_size(c, Vec2::splat(14.0)), Icon::Lock, glass::ON_DARK);
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// The live preview of a name colour: our name and a reply to us, as others will see them.
fn name_preview(ui: &mut Ui, name: &str, color: i32, pattern: Option<i64>) {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, 92.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, 18.0, glass::veil(10));
    let bubble = Rect::from_min_size(r.min + vec2(12.0, 10.0), vec2((w - 24.0).min(320.0), 72.0));
    glass::glass(p, bubble, Glass::tinted(16.0, glass::bubble_in().0, glass::bubble_in().1));
    let tone = glass::peer_color(color);
    let x = bubble.left() + 12.0;
    p.galley(pos2(x, bubble.top() + 6.0), elided(ui, name, 13.0, tone, bubble.width() - 24.0), tone);
    let quote = Rect::from_min_size(pos2(x, bubble.top() + 26.0), vec2(bubble.width() - 24.0, 36.0));
    p.rect_filled(quote, 6.0, glass::rgba(tone, 30));
    quote_pattern(p, quote, pattern, tone);
    glass::stripe(p, Rect::from_min_size(quote.min, vec2(3.0, quote.height())), &glass::peer_stripe(color));
    p.galley(quote.min + vec2(10.0, 3.0), elided(ui, name, 12.5, tone, quote.width() - 16.0), tone);
    let text = l!("Відповідь на ваше повідомлення", "Reply to your message");
    p.galley(quote.min + vec2(10.0, 19.0), elided(ui, text, 12.5, ink_dim(), quote.width() - 16.0), ink_dim());
}

/// The live preview of a profile cover with our name on it.
fn profile_preview(ui: &mut Ui, name: &str, look: Look) {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, 96.0), Sense::hover());
    let cover = ProfileCover { color: look.0, pattern: look.1, gift: String::new() };
    // The middle stays free for the name, as the avatar does in the real profile.
    paint_cover(ui, r, &cover, pos2(r.center().x, r.center().y - 69.0 + 32.0));
    let tone = if look.0.is_some() { glass::ON_DARK } else { ink() };
    let g = elided(ui, name, 15.0, tone, w - 32.0);
    ui.painter().galley(pos2(r.center().x - g.size().x / 2.0, r.center().y + 16.0), g, tone);
}

/// Save and reset under a picker; returns the look to save.
fn save_row(ui: &mut Ui, id: &str, picked: Look, saved: Look) -> Option<Look> {
    let mut out = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (r, _) = ui.allocate_exact_size(vec2(160.0, 34.0), Sense::hover());
        if glass::button(ui, r, (id, "save"), l!("Зберегти", "Save"), true, picked != saved).clicked() && picked != saved {
            out = Some(picked);
        }
        let (r, _) = ui.allocate_exact_size(vec2(160.0, 34.0), Sense::hover());
        if glass::button(ui, r, (id, "reset"), l!("Типовий", "Default"), false, saved != (None, None)).clicked() {
            out = Some((None, None));
        }
    });
    out
}

/// The emoji to repeat over a colour; returns a new choice.
fn pattern_row(ui: &mut Ui, picked: Option<i64>, patterns: &[i64], locked: bool) -> Option<Option<i64>> {
    let mut out = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
        let (r, resp) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::click());
        a11y::radio(&resp, picked.is_none(), l!("Без візерунка", "No pattern"));
        status_cell(ui, r, &resp, picked.is_none());
        icons::draw(ui.painter(), Rect::from_center_size(r.center(), Vec2::splat(18.0)), Icon::Close, ink_dim());
        if resp.on_hover_text(l!("Без візерунка", "No pattern")).clicked() {
            out = Some(None);
        }
        for (k, &id) in patterns.iter().enumerate() {
            let (r, resp) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::click());
            let n = k + 1;
            a11y::radio(&resp, picked == Some(id), &locked_label(&lf!("Візерунок {n}", "Pattern {n}"), locked));
            status_cell(ui, r, &resp, picked == Some(id));
            // One-colour emoji: in the text colour they read in both themes.
            custom_emoji::paint_tinted(ui.painter(), id, Rect::from_center_size(r.center(), Vec2::splat(24.0)), ink());
            if locked {
                icons::draw(ui.painter(), Rect::from_min_size(r.right_bottom() - vec2(14.0, 14.0), Vec2::splat(12.0)), Icon::Lock, ink_dim());
            }
            if premium_tip(resp, locked).clicked() {
                out = Some(Some(id));
            }
        }
    });
    out
}

/// What one colour picker works on.
struct Picker<'a> {
    id: &'a str,
    saved: Look,
    /// Shown as selected while no colour is chosen.
    fallback: Option<i32>,
    ids: Vec<i32>,
    tones: fn(i32) -> Vec<Color32>,
    patterns: &'a [i64],
    locked: bool,
}

/// Colour swatches, the pattern row and Save; returns the look to save.
fn look_picker(ui: &mut Ui, slot: &mut Option<Look>, c: Picker<'_>, preview: impl FnOnce(&mut Ui, Look)) -> Option<Look> {
    let picked = *slot.get_or_insert(c.saved);
    preview(ui, picked);
    // A worn collectible stays selectable, but it can't be picked again once replaced.
    let worn = c.saved.0.filter(|x| glass::is_collectible(*x));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
        for (k, id) in worn.into_iter().chain(c.ids.iter().copied()).enumerate() {
            let lock = c.locked && Some(id) != worn;
            let label = if Some(id) == worn {
                l!("Колекційний колір", "Collectible color").to_owned()
            } else {
                let n = k + 1 - usize::from(worn.is_some());
                lf!("Колір {n}", "Color {n}")
            };
            if premium_tip(swatch(ui, &(c.tones)(id), picked.0.or(c.fallback) == Some(id), lock, &label), lock).clicked() {
                // A gift's pattern belongs to the gift and doesn't carry over to a plain colour.
                let pattern = if Some(id) == worn {
                    c.saved.1
                } else if worn.is_some() && picked.1 == c.saved.1 {
                    None
                } else {
                    picked.1
                };
                *slot = Some((Some(id), pattern));
            }
        }
    });
    let now = slot.unwrap_or(c.saved);
    if !now.0.is_some_and(glass::is_collectible)
        && let Some(pattern) = pattern_row(ui, now.1, c.patterns, c.locked)
    {
        *slot = Some((now.0, pattern));
    }
    let now = slot.unwrap_or(c.saved);
    let out = save_row(ui, c.id, now, c.saved);
    if let Some(look) = out {
        *slot = Some(look);
    }
    out
}

fn term_label(term: Option<i64>) -> String {
    match term {
        None => l!("Назавжди", "Forever").to_owned(),
        Some(s) if s < 86400 => {
            let n = s / 3600;
            lp!(n, ["{n} година", "{n} години", "{n} годин"], ["{n} hour", "{n} hours"])
        }
        Some(s) => {
            let n = s / 86400;
            lp!(n, ["{n} день", "{n} дні", "{n} днів"], ["{n} day", "{n} days"])
        }
    }
}

/// How long the status lasts. With one on, a new term applies to it at once.
fn term_row(ui: &mut Ui, s: &mut NameColors, p: &Profile, current: Option<i64>, now: i64) -> Option<Cmd> {
    let mut cmd = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for (k, term) in STATUS_TERMS.into_iter().enumerate() {
            let selected = if term.is_none() { s.term.is_none() && p.emoji_until.is_none() } else { s.term == term };
            let (r, _) = ui.allocate_exact_size(vec2(76.0, 32.0), Sense::hover());
            let resp = glass::button(ui, r, ("status-term", k), &term_label(term), selected, p.premium);
            a11y::radio(&resp, selected, &term_label(term));
            if resp.clicked() {
                s.term = term;
                if !selected && current.is_some() {
                    cmd = Some(Cmd::SetEmojiStatus { id: current, until: term.map(|t| (now + t) as i32) });
                }
            }
        }
    });
    cmd
}

/// Name colour, profile colour and emoji status in My Account.
pub(super) fn appearance_section(ui: &mut Ui, s: &mut NameColors, p: &Profile, name: &str) -> Option<Cmd> {
    let mut cmd = None;
    let locked = !p.premium;
    let own = p.id.map_or(0, crate::backend::default_color);
    let patterns = s.patterns.clone().unwrap_or_default();

    section_title(ui, l!("Колір імені", "Name color"));
    let picker = Picker { id: "name-color", saved: p.color, fallback: Some(own), ids: glass::name_color_ids(), tones: glass::peer_stripe, patterns: &patterns, locked };
    if let Some((color, emoji)) = look_picker(ui, &mut s.name, picker, |ui, look| name_preview(ui, name, look.0.unwrap_or(own), look.1)) {
        cmd = Some(Cmd::SetNameColor { profile: false, color, emoji });
    }
    super::settings_pages::hint(ui, l!(
        "Цим кольором ваше ім'я та цитати з ваших повідомлень показуються в групах і відповідях.",
        "Your name and quotes of your messages are shown in this color in groups and replies."
    ));

    section_title(ui, l!("Колір профілю", "Profile color"));
    let picker = Picker { id: "profile-color", saved: p.profile_color, fallback: None, ids: glass::profile_color_ids(), tones: glass::profile_tones, patterns: &patterns, locked };
    if let Some((color, emoji)) = look_picker(ui, &mut s.profile, picker, |ui, look| profile_preview(ui, name, look)) {
        cmd = Some(Cmd::SetNameColor { profile: true, color, emoji });
    }

    section_title(ui, l!("Емодзі-статус", "Emoji status"));
    let now = jiff::Timestamp::now().as_second();
    let current = p.emoji_status.filter(|_| p.emoji_until.is_none_or(|u| u as i64 > now));
    let until = |term: Option<i64>| term.map(|t| (now + t) as i32);
    match s.statuses.clone() {
        None => super::settings_pages::hint(ui, l!("Завантаження…", "Loading…")),
        Some(ids) => {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
                // "None" first, then the statuses: one click sets it, like in Telegram.
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::click());
                a11y::radio(&resp, current.is_none(), l!("Без статусу", "No status"));
                status_cell(ui, r, &resp, current.is_none());
                icons::draw(ui.painter(), Rect::from_center_size(r.center(), Vec2::splat(18.0)), Icon::Close, ink_dim());
                if resp.on_hover_text(l!("Без статусу", "No status")).clicked() && current.is_some() {
                    cmd = Some(Cmd::SetEmojiStatus { id: None, until: None });
                }
                for (k, &id) in ids.iter().enumerate() {
                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::click());
                    let n = k + 1;
                    a11y::radio(&resp, current == Some(id), &locked_label(&lf!("Статус {n}", "Status {n}"), locked));
                    status_cell(ui, r, &resp, current == Some(id));
                    custom_emoji::paint_id(ui.painter(), id, Rect::from_center_size(r.center(), Vec2::splat(26.0)));
                    if locked {
                        icons::draw(ui.painter(), Rect::from_min_size(r.right_bottom() - vec2(14.0, 14.0), Vec2::splat(12.0)), Icon::Lock, ink_dim());
                    }
                    if premium_tip(resp, locked).clicked() && current != Some(id) {
                        cmd = Some(Cmd::SetEmojiStatus { id: Some(id), until: until(s.term) });
                    }
                }
            });
        }
    }
    if p.status_gift && current.is_some() {
        super::settings_pages::hint(ui, l!("Колекційний статус зберігає власний термін.", "A collectible status keeps its own term."));
    } else if let Some(c) = term_row(ui, s, p, current, now) {
        cmd = Some(c);
    }
    if let Some(u) = p.emoji_until.filter(|_| current.is_some())
        && let Ok(t) = jiff::Timestamp::from_second(u as i64)
    {
        let when = t.to_zoned(jiff::tz::TimeZone::system()).strftime("%d.%m %H:%M").to_string();
        super::settings_pages::hint(ui, &lf!("Статус діє до {when}", "Status lasts until {when}"));
    }
    super::settings_pages::hint(ui, l!("Емодзі-статус стоїть після вашого імені у списку чатів і профілі.", "Your emoji status is shown after your name in chat lists and your profile."));
    if locked {
        ui.label(egui::RichText::new(l!(
            "Кольори та емодзі-статус доступні з Telegram Premium.",
            "Name colors and emoji status are available with Telegram Premium."
        )).color(ACCENT).size(12.5));
    }
    cmd
}

/// A locked choice says why to a screen reader too.
fn locked_label(label: &str, locked: bool) -> String {
    if locked { lf!("{label}, потрібен Telegram Premium", "{label}, needs Telegram Premium") } else { label.to_owned() }
}

/// Locked choices say why on hover.
fn premium_tip(resp: egui::Response, locked: bool) -> egui::Response {
    if locked { resp.on_hover_text(l!("Потрібен Telegram Premium", "Needs Telegram Premium")) } else { resp }
}

fn status_cell(ui: &Ui, r: Rect, resp: &egui::Response, selected: bool) {
    if selected {
        ui.painter().rect_filled(r, 12.0, glass::rgba(ACCENT, 60));
    } else if resp.hovered() {
        ui.painter().rect_filled(r, 12.0, glass::veil(16));
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
}
