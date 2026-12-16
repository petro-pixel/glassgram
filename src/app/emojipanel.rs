//! The emoji tab of the panel (Emoji 17.0, `emoji.rs`) with skin tones as in Telegram Desktop,
//! and messages of one to three emoji drawn large without a bubble.

use super::*;

/// Panel cell side, in points, before it stretches to fill the row.
const CELL: f32 = 40.0;

#[derive(Default)]
pub(super) struct EmojiPanel {
    /// The emoji whose tone row is open, and the cell it opened from.
    picker: Option<(String, Rect)>,
    /// The search field above the grid.
    pub(super) query: String,
    /// The custom emoji set shown instead of the standard emoji.
    pub(super) set: Option<i64>,
}

/// One cell: the emoji and whether it comes in skin tones.
type Cell<'a> = (&'a str, bool);

impl App {
    /// The skin tone of an emoji: its own pick, else the default one.
    pub(super) fn tone_of(&self, emoji: &str) -> Option<char> {
        let s = &self.settings;
        let t = s.emoji_tones.iter().find(|(e, _)| e == emoji).map_or(s.emoji_tone, |(_, t)| *t);
        usize::from(t).checked_sub(1).and_then(|i| emoji::TONES.get(i).copied())
    }

    /// Keeps a tone picked for one emoji; the default one needs no entry.
    fn remember_tone(&mut self, base: &str, tone: Option<char>) {
        let t = tone.and_then(|c| emoji::TONES.iter().position(|x| *x == c)).map_or(0, |i| i as u8 + 1);
        let s = &mut self.settings;
        s.emoji_tones.retain(|(e, _)| e != base);
        if t != s.emoji_tone {
            s.emoji_tones.push((base.to_owned(), t));
        }
        s.save();
    }

    /// Puts a picked emoji first among the recent ones.
    fn remember_emoji(&mut self, e: &str) {
        let s = &mut self.settings;
        s.recent_emoji.retain(|x| x != e);
        s.recent_emoji.insert(0, e.to_owned());
        s.recent_emoji.truncate(settings::RECENT_EMOJI);
        s.save();
    }

    /// Emoji panel: a search field, the custom emoji sets and the grid. A click adds the emoji to
    /// the input field, a right click (or a long press) on one with skin tones opens their row.
    pub(super) fn emoji_grid(&mut self, ui: &mut Ui, rect: Rect) {
        self.request_emoji_sets();
        self.request_featured_emoji();
        let field = Rect::from_min_size(rect.min, vec2(rect.width(), 34.0));
        glass::search_field(ui, field, &mut self.emoji_panel.query, l!("Пошук емодзі", "Search emoji"));
        let mut top = field.bottom() + 6.0;
        let query = self.emoji_panel.query.trim().to_lowercase();
        if query.is_empty() && !(self.emoji_sets.sets.is_empty() && self.emoji_sets.featured.is_empty()) {
            let strip = Rect::from_min_size(pos2(rect.left(), top), vec2(rect.width(), 34.0));
            self.emoji_set_strip(ui, strip);
            top = strip.bottom() + 6.0;
        }
        let body = Rect::from_min_max(pos2(rect.left(), top), rect.max);
        let mut picked = None;
        match self.emoji_panel.set.filter(|_| query.is_empty()) {
            Some(id) => picked = self.custom_emoji_grid(ui, body, id),
            None => self.standard_emoji_grid(ui, body, &query, &mut picked),
        }
        if let Some(e) = self.tone_picker(ui) {
            picked = Some(e);
        }
        if let Some(e) = picked {
            // A custom emoji is not a recent one: those are the standard emoji.
            if !e.starts_with("![") {
                self.remember_emoji(&e);
            }
            self.draft.push_str(&e);
            self.draft_edited_at = ui.input(|i| i.time);
        }
    }

    fn standard_emoji_grid(&mut self, ui: &mut Ui, rect: Rect, query: &str, picked: &mut Option<String>) {
        let base_hits: Vec<String> = if query.is_empty() { Vec::new() } else { self.emoji_search(query).into_iter().map(|(e, _)| e).collect() };
        let found: Vec<String> = base_hits.iter().map(|e| emoji::with_tone(e, self.tone_of(e))).collect();
        let recent = if query.is_empty() { self.settings.recent_emoji.clone() } else { Vec::new() };
        // Custom emoji whose fallback emoji matches the query, from the installed sets (loaded on
        // start, the same pictures the text and reactions draw); ignoring the VS16 selector.
        let custom_found: Vec<(i64, String)> = if query.is_empty() {
            Vec::new()
        } else {
            let bare = |s: &str| s.chars().filter(|c| *c != '\u{FE0F}').collect::<String>();
            let hits: std::collections::HashSet<String> = base_hits.iter().map(|e| bare(e)).collect();
            let mut seen = std::collections::HashSet::new();
            self.emoji_sets.sets.iter().flat_map(|s| s.stickers.iter()).filter(|(_, fb)| hits.contains(&bare(fb))).filter(|(id, _)| seen.insert(*id)).cloned().collect()
        };
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
        child.set_clip_rect(rect);
        egui::ScrollArea::vertical().id_salt("emoji-grid").auto_shrink(false).show(&mut child, |ui| {
            let cols = ((rect.width() / CELL).floor() as usize).max(1);
            let cell = rect.width() / cols as f32 - 1.0;
            if !query.is_empty() {
                if found.is_empty() && custom_found.is_empty() {
                    ui.add_space(20.0);
                    ui.vertical_centered(|ui| ui.label(egui::RichText::new(l!("Нічого не знайдено", "Nothing found")).size(14.0).color(ink_dim())));
                }
                if !found.is_empty() {
                    let list: Vec<Cell> = found.iter().map(|e| (e.as_str(), false)).collect();
                    self.emoji_cells(ui, &list, cols, cell, picked);
                }
                if !custom_found.is_empty() {
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(l!("Власні емодзі", "Custom emoji")).size(12.5).color(ink_dim()));
                    self.custom_search_cells(ui, &custom_found, cols, cell, picked);
                }
                return;
            }
            if !recent.is_empty() {
                ui.label(egui::RichText::new(l!("Нещодавні", "Recent")).size(12.5).color(ink_dim()));
                let list: Vec<Cell> = recent.iter().map(|e| (e.as_str(), false)).collect();
                self.emoji_cells(ui, &list, cols, cell, picked);
                ui.add_space(6.0);
            }
            for cat in emoji::categories() {
                ui.label(egui::RichText::new((cat.title)()).size(12.5).color(ink_dim()));
                let list: Vec<Cell> = cat.items.iter().map(|i| (i.emoji, i.toned)).collect();
                self.emoji_cells(ui, &list, cols, cell, picked);
                ui.add_space(6.0);
            }
        });
    }

    /// Rows of cells; only those on screen are drawn, each colour glyph is rendered once, on first sight.
    fn emoji_cells(&mut self, ui: &mut Ui, list: &[Cell], cols: usize, cell: f32, picked: &mut Option<String>) {
        for row in list.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 1.0;
                for (base, toned) in row {
                    let (r, resp) = ui.allocate_exact_size(vec2(cell, cell), Sense::click());
                    if !ui.is_rect_visible(r) {
                        continue;
                    }
                    if resp.hovered() {
                        ui.painter().rect_filled(r, 10.0, glass::veil(22));
                    }
                    let shown = if *toned { emoji::with_tone(base, self.tone_of(base)) } else { (*base).to_owned() };
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, &shown, FontId::proportional(cell * 0.62), ink());
                    if *toned && (resp.secondary_clicked() || resp.long_touched()) {
                        self.emoji_panel.picker = Some(((*base).to_owned(), r));
                    } else if resp.clicked() {
                        *picked = Some(shown);
                    }
                }
            });
        }
    }

    /// The row of the emoji without a tone and in the five tones, above its cell.
    fn tone_picker(&mut self, ui: &mut Ui) -> Option<String> {
        let (base, at) = self.emoji_panel.picker.clone()?;
        let side = 40.0;
        let size = vec2(side * 6.0 + 12.0, side + 12.0);
        let screen = ui.ctx().content_rect();
        let x = (at.center().x - size.x / 2.0).clamp(screen.left() + 8.0, screen.right() - size.x - 8.0);
        let pos = pos2(x, at.top() - size.y - 4.0);
        let current = self.tone_of(&base);
        let mut chosen = None;
        let area = egui::Area::new(egui::Id::unique("emoji-tones")).order(egui::Order::Foreground).fixed_pos(pos).show(ui.ctx(), |ui| {
            let (frame, _) = ui.allocate_exact_size(size, Sense::hover());
            // Dense enough to read over the glass panel under it.
            glass::glass(ui.painter(), frame, Glass::tinted(frame.height() / 2.0, glass::chrome(), 235).with_shadow());
            for (i, tone) in std::iter::once(None).chain(emoji::TONES.map(Some)).enumerate() {
                let r = Rect::from_min_size(frame.min + vec2(6.0 + side * i as f32, 6.0), vec2(side, side));
                let resp = ui.interact(r, ui.scope_id().with(("tone", i)), Sense::click());
                if resp.hovered() || current == tone {
                    ui.painter().rect_filled(r, side / 2.0, glass::veil(if resp.hovered() { 30 } else { 18 }));
                }
                ui.painter().text(r.center(), Align2::CENTER_CENTER, emoji::with_tone(&base, tone), FontId::proportional(25.0), ink());
                if resp.clicked() {
                    chosen = Some(tone);
                }
            }
        });
        let away = ui.input(|i| i.pointer.any_pressed() || i.key_pressed(egui::Key::Escape)) && !area.response.contains_pointer();
        if let Some(tone) = chosen {
            self.remember_tone(&base, tone);
            self.emoji_panel.picker = None;
            return Some(emoji::with_tone(&base, tone));
        }
        // The press that opened the row is the right click itself, so only a later one closes it.
        if away && !ui.input(|i| i.pointer.secondary_pressed()) {
            self.emoji_panel.picker = None;
        }
        None
    }

    /// The tabs of the custom emoji sets: the standard emoji first, then one cell per set.
    fn emoji_set_strip(&mut self, ui: &mut Ui, strip: Rect) {
        let mut chosen = None;
        let current = self.emoji_panel.set;
        let mut child = ui.new_child(UiBuilder::new().max_rect(strip));
        child.set_clip_rect(strip);
        egui::ScrollArea::horizontal().id_salt("emoji-set-strip").scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(&mut child, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let cell = |ui: &mut Ui, active: bool| {
                    let (r, resp) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::click());
                    if active {
                        glass::glass(ui.painter(), r, Glass::tinted(11.0, ACCENT, 120));
                    } else if resp.hovered() {
                        ui.painter().rect_filled(r, 11.0, glass::veil(18));
                    }
                    (r, resp)
                };
                let (r, resp) = cell(ui, current.is_none());
                icons::draw(ui.painter(), Rect::from_center_size(r.center(), vec2(20.0, 20.0)), Icon::Smile, ink());
                if resp.on_hover_text(l!("Емодзі", "Emoji")).clicked() {
                    chosen = Some(None);
                }
                // Installed sets, then the trending ones (marked with an accent dot).
                let installed = self.emoji_sets.sets.len();
                for (i, set) in self.emoji_sets.sets.iter().chain(self.emoji_sets.featured.iter()).enumerate() {
                    let (r, resp) = cell(ui, current == Some(set.id));
                    match set.stickers.first() {
                        Some((id, _)) => custom_emoji::paint_chip(ui.painter(), *id, Rect::from_center_size(r.center(), vec2(22.0, 22.0))),
                        None => {
                            ui.painter().text(r.center(), Align2::CENTER_CENTER, glass::initials(&set.title), FontId::proportional(13.0), ink());
                        }
                    }
                    if i >= installed {
                        ui.painter().circle_filled(r.right_top() + vec2(-5.0, 5.0), 3.0, ACCENT);
                    }
                    let hint = if i >= installed { format!("{} · {}", set.title, l!("нове", "new")) } else { set.title.clone() };
                    if resp.on_hover_text(hint).clicked() {
                        chosen = Some(Some(set.id));
                    }
                }
            });
        });
        if let Some(set) = chosen {
            self.emoji_panel.set = set;
        }
    }

    /// One custom emoji set; a click adds the emoji to the field (Premium) as `![😀](tg://emoji?id=…)`.
    fn custom_emoji_grid(&mut self, ui: &mut Ui, rect: Rect, set_id: i64) -> Option<String> {
        let Some(set) = self.emoji_sets.sets.iter().find(|s| s.id == set_id).or_else(|| self.emoji_sets.featured.iter().find(|s| s.id == set_id)) else {
            self.emoji_panel.set = None;
            return None;
        };
        let (title, items) = (set.title.clone(), set.stickers.clone());
        self.load_emoji_set(set_id);
        let mut picked = None;
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
        child.set_clip_rect(rect);
        egui::ScrollArea::vertical().id_salt(("custom-emoji-grid", set_id)).auto_shrink(false).show(&mut child, |ui| {
            ui.label(egui::RichText::new(&title).size(12.5).color(ink_dim()));
            if items.is_empty() {
                ui.add_space(20.0);
                ui.vertical_centered(|ui| ui.add(egui::Spinner::new().color(ink_dim())));
                return;
            }
            let cols = ((rect.width() / CELL).floor() as usize).max(1);
            let cell = rect.width() / cols as f32 - 1.0;
            for row in items.chunks(cols) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 1.0;
                    for (id, fallback) in row {
                        let (r, resp) = ui.allocate_exact_size(vec2(cell, cell), Sense::click());
                        if !ui.is_rect_visible(r) {
                            continue;
                        }
                        if resp.hovered() {
                            ui.painter().rect_filled(r, 10.0, glass::veil(22));
                        }
                        custom_emoji::paint_chip(ui.painter(), *id, r.shrink(cell * 0.14));
                        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            picked = Some((*id, fallback.clone()));
                        }
                    }
                });
            }
        });
        let (id, fallback) = picked?;
        self.custom_emoji_markup(id, &fallback)
    }

    /// The field markup for a picked custom emoji, or the Premium offer (and `None`) without Premium.
    fn custom_emoji_markup(&mut self, id: i64, fallback: &str) -> Option<String> {
        if !self.profile.premium {
            // Telegram Desktop offers Premium at this point; sending needs it on the server too.
            self.offer_premium(l!("Надсилання власних емодзі в повідомленнях доступне з Telegram Premium.", "Sending custom emoji in messages is available with Telegram Premium."));
            return None;
        }
        Some(format!("![{fallback}](tg://emoji?id={id})"))
    }

    /// Custom emoji whose fallback matched a search; a click inserts one (Premium) like the grid.
    fn custom_search_cells(&mut self, ui: &mut Ui, list: &[(i64, String)], cols: usize, cell: f32, picked: &mut Option<String>) {
        for row in list.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 1.0;
                for (id, fallback) in row {
                    let (r, resp) = ui.allocate_exact_size(vec2(cell, cell), Sense::click());
                    if !ui.is_rect_visible(r) {
                        continue;
                    }
                    if resp.hovered() {
                        ui.painter().rect_filled(r, 10.0, glass::veil(22));
                    }
                    custom_emoji::paint_chip(ui.painter(), *id, r.shrink(cell * 0.14));
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
                        && let Some(m) = self.custom_emoji_markup(*id, fallback)
                    {
                        *picked = Some(m);
                    }
                }
            });
        }
    }
}

/// How many emoji a plain text message is, when Telegram Desktop shows it large: nothing but
/// one to three emoji, without media, formatting, a reply, a forward or buttons.
pub(super) fn big_emoji(m: &Msg) -> Option<usize> {
    let plain = m.spans.is_empty()
        && m.media.is_none()
        && !m.photo
        && m.file.is_none()
        && m.webpage.is_none()
        && m.poll.is_none()
        && m.todo.is_none()
        && m.geo.is_none()
        && m.contact.is_none()
        && m.forwarded.is_none()
        && m.reply_to.is_none()
        && m.buttons.is_empty();
    plain.then(|| emoji::big_count(&m.text)).flatten()
}

/// Large emoji: no bubble, like a sticker, with the time in a small glass chip.
pub(super) fn big_emoji_bubble(ui: &mut Ui, m: &Msg, count: usize, look: Look) -> Option<Action> {
    // Telegram Desktop shrinks them as there are more.
    let font = FontId::proportional(match count {
        1 => 64.0,
        2 => 52.0,
        _ => 44.0,
    });
    let g = ui.painter().layout_no_wrap(m.text.trim().to_owned(), font, ink());
    let avail = ui.available_width();
    let (row, resp) = ui.allocate_exact_size(vec2(avail, g.size().y + 30.0), Sense::click());
    pick_mark(ui, row, look);
    if look.picking && resp.clicked() {
        return Some(Action::Pick(m.id));
    }
    let w = g.size().x.max(60.0);
    let x = if m.out { row.right() - 10.0 - w } else { row.left() + 10.0 + if look.picking { 30.0 } else { 0.0 } };
    let r = Rect::from_min_size(pos2(x, row.top() + 2.0), vec2(w, g.size().y));
    let p = ui.painter();
    p.galley(pos2(if m.out { r.right() - g.size().x } else { r.left() }, r.top()), g, ink());
    let meta_text = format!("{}{}", if m.edited { l!("ред. ", "edited ") } else { "" }, m.time);
    let meta = p.layout_no_wrap(meta_text, FontId::proportional(11.0), ink());
    let cx = if m.out { r.right() - meta.size().x - 12.0 } else { r.left() };
    let chip = Rect::from_min_size(pos2(cx, r.bottom() + 2.0), meta.size() + vec2(12.0, 6.0));
    glass::glass(p, chip, Glass::tinted(chip.height() / 2.0, glass::chrome(), 120).frosted(1.0));
    p.galley(chip.min + vec2(6.0, 3.0), meta, ink());
    let mut action = None;
    if !m.reactions.is_empty() {
        action = reaction_chips(ui, m.id, &m.reactions, r.left(), m.out, r.right());
    }
    resp.context_menu(|ui| message_menu(ui, m, look.chat, look.play.saved, &mut action));
    if resp.double_clicked() {
        action = Some(Action::Reply(m.id));
    }
    action
}
