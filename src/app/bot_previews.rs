//! A bot's preview media in its profile (Telegram Desktop 7.4.6): a "Preview" tab with the
//! screenshots and clips its owner put up, opened full-size on a click. The owner of the bot also
//! sees them per language and can add, move and remove them.

use super::*;
use crate::backend::BotPreview;

/// Extensions the "Add" picker offers.
const PICK_EXTS: [&str; 8] = ["jpg", "jpeg", "png", "webp", "mp4", "mov", "m4v", "webm"];

#[derive(Default)]
pub(super) struct Previews {
    pub(super) list: Vec<BotPreview>,
    /// Languages with a set of their own (the owner's view).
    langs: Vec<String>,
    /// The language shown; empty: the default set.
    lang: String,
    /// The bot is ours: previews can be changed.
    pub(super) own: bool,
    /// The preview open full-size.
    viewer: Option<usize>,
    /// Clips downloaded for playing, by id.
    videos: HashMap<i64, PathBuf>,
    asked: HashSet<i64>,
    /// The clip on screen, with the preview it plays.
    clip: Option<(i64, Clip)>,
    /// The code typed for a new language.
    new_lang: String,
}

impl App {
    pub(super) fn on_bot_previews(&mut self, peer: PeerId, previews: Vec<BotPreview>, langs: Vec<String>, lang: String, own: bool) {
        let Some(p) = self.info.as_mut().filter(|i| i.peer == peer).map(|i| &mut i.previews) else { return };
        // An answer for a language we've already left.
        if lang != p.lang {
            return;
        }
        p.list = previews;
        p.langs = langs;
        p.own = own;
        if p.viewer.is_some_and(|k| k >= p.list.len()) {
            p.viewer = None;
        }
    }

    pub(super) fn on_bot_preview_video(&mut self, id: i64, path: PathBuf) {
        if let Some(i) = &mut self.info {
            i.previews.videos.insert(id, path);
        }
    }

    /// Upright tiles, three in a row, as the bot's mini app looks on a phone; the owner also gets
    /// the language row and "Add".
    pub(super) fn bot_preview_grid(&mut self, ui: &mut Ui, peer: PeerId, p: &mut Previews) {
        if p.own {
            self.preview_langs(ui, peer, p);
        }
        const COLS: usize = 3;
        const GAP: f32 = 4.0;
        let w = ui.available_width();
        let side = ((w - GAP * (COLS as f32 - 1.0)) / COLS as f32).floor();
        let h = (side * 16.0 / 9.0).round();
        for (r, row) in p.list.chunks(COLS).enumerate() {
            let (rect, _) = ui.allocate_exact_size(vec2(w, h + GAP), Sense::hover());
            for (i, b) in row.iter().enumerate() {
                let cell = Rect::from_min_size(pos2(rect.left() + i as f32 * (side + GAP), rect.top()), vec2(side, h));
                let resp = ui.interact(cell, ui.scope_id().with(("bp", b.id)), Sense::click());
                let painter = ui.painter();
                match self.textures.get(&ImgKey::Page(b.id)) {
                    Some(t) => glass::image_rounded(painter, cell, 10.0, t.id(), t.size_vec2()),
                    None => {
                        painter.rect_filled(cell, 10.0, glass::veil(22));
                        icons::draw(painter, Rect::from_center_size(cell.center(), vec2(24.0, 24.0)), if b.video { Icon::Play } else { Icon::Image }, ink_dim());
                    }
                }
                // A clip's cover gets a play mark on a dark disc, readable over any picture.
                if b.video {
                    let c = Rect::from_center_size(cell.center(), vec2(36.0, 36.0));
                    painter.circle_filled(c.center(), 18.0, Color32::from_black_alpha(130));
                    icons::draw(painter, c.shrink(9.0), Icon::Play, glass::ON_DARK);
                }
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if resp.clicked() {
                    p.viewer = Some(r * COLS + i);
                }
            }
        }
        if p.own {
            ui.add_space(8.0);
            let (rect, _) = ui.allocate_exact_size(vec2(w, 36.0), Sense::hover());
            let add = Rect::from_center_size(rect.center(), vec2(160.0, 36.0));
            if glass::button_with(ui, add, "bp-add", glass::Label::Text(l!("Додати", "Add")), false, true).clicked()
                && let Some(path) = rfd::FileDialog::new().set_title(l!("Додати прев'ю", "Add a preview")).add_filter(l!("Фото й відео", "Photos and videos"), &PICK_EXTS).pick_file()
            {
                self.send(Cmd::BotPreviewAdd { peer, lang: p.lang.clone(), path });
            }
        }
    }

    /// The owner's languages: one chip each, the default first, and a field for a new one.
    fn preview_langs(&mut self, ui: &mut Ui, peer: PeerId, p: &mut Previews) {
        let mut pick = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            if super::info::chip(ui, l!("За замовчуванням", "Default"), p.lang.is_empty()).clicked() {
                pick = Some(String::new());
            }
            let mut codes = p.langs.clone();
            if !p.lang.is_empty() && !codes.contains(&p.lang) {
                codes.push(p.lang.clone());
            }
            for c in codes.iter().filter(|c| !c.is_empty()) {
                if super::info::chip(ui, &c.to_uppercase(), p.lang == *c).clicked() {
                    pick = Some(c.clone());
                }
            }
        });
        ui.horizontal(|ui| {
            let field = ui.add(egui::TextEdit::singleline(&mut p.new_lang).hint_text(l!("Мова (uk, en…)", "Language (uk, en…)")).desired_width(130.0));
            let code = p.new_lang.trim().to_lowercase();
            let ok = (2..=8).contains(&code.len()) && code.chars().all(|c| c.is_ascii_alphabetic() || c == '-');
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let (r, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
            if (glass::icon_button(ui, r, "bp-lang", Icon::Plus, false, ok).on_hover_text(l!("Додати мову", "Add a language")).clicked() || enter) && ok {
                pick = Some(code);
                p.new_lang.clear();
            }
        });
        ui.add_space(6.0);
        if let Some(lang) = pick.filter(|l| *l != p.lang) {
            p.lang = lang.clone();
            p.list.clear();
            p.viewer = None;
            p.clip = None;
            self.send(Cmd::LoadBotPreviews { peer, lang });
        }
    }

    /// A preview full-size over the window: a picture, or a clip that loops without sound.
    pub(super) fn bot_preview_viewer(&mut self, ui: &mut Ui) {
        if self.info.as_ref().is_none_or(|i| i.previews.viewer.is_none()) {
            return;
        }
        let Some(mut info) = self.info.take() else { return };
        let peer = info.peer;
        self.preview_viewer_inner(ui, peer, &mut info.previews);
        self.info = Some(info);
    }

    fn preview_viewer_inner(&mut self, ui: &mut Ui, peer: PeerId, p: &mut Previews) {
        let Some(k) = p.viewer else { return };
        let Some(item) = p.list.get(k).cloned() else {
            p.viewer = None;
            return;
        };
        let now = ui.input(|i| i.time);
        let screen = ui.max_rect();
        let painter = ui.painter().clone();
        painter.rect_filled(screen, 0.0, Color32::from_black_alpha(235));
        let bg = ui.interact(screen, ui.scope_id().with("bp-bg"), Sense::click());
        let mut go: Option<usize> = None;
        let mut close = false;
        let cover = self.textures.get(&ImgKey::Page(item.id)).cloned();
        // Fit the picture into the window, leaving room for the buttons.
        let room = Rect::from_min_max(screen.min + vec2(90.0, 70.0), screen.max - vec2(90.0, 90.0));
        let (tw, th) = cover.as_ref().map_or((9.0, 16.0), |t| (t.size_vec2().x, t.size_vec2().y));
        let scale = (room.width() / tw).min(room.height() / th);
        let shown = Rect::from_center_size(room.center(), vec2(tw * scale, th * scale));
        if item.video {
            self.preview_clip(ui, peer, p, &item, shown, now);
        }
        let frame = p.clip.as_ref().filter(|(id, _)| *id == item.id).and_then(|(_, c)| c.tex.clone());
        match frame.or(cover) {
            Some(t) => glass::image_rounded(&painter, shown, 14.0, t.id(), t.size_vec2()),
            None => {
                ui.put(Rect::from_center_size(screen.center(), vec2(28.0, 28.0)), egui::Spinner::new().size(28.0).color(glass::ON_DARK));
            }
        }
        if item.video && p.clip.as_ref().is_none_or(|(id, c)| *id != item.id || c.tex.is_none()) {
            ui.put(Rect::from_center_size(shown.center(), vec2(28.0, 28.0)), egui::Spinner::new().size(28.0).color(glass::ON_DARK));
        }
        painter.text(pos2(screen.center().x, screen.top() + 36.0), Align2::CENTER_CENTER, format!("{} / {}", k + 1, p.list.len()), FontId::proportional(14.0), glass::ON_DARK);
        let x = Rect::from_min_size(pos2(screen.right() - 58.0, screen.top() + 16.0), vec2(42.0, 42.0));
        if glass::icon_button(ui, x, "bp-close", Icon::Close, false, true).on_hover_text(l!("Закрити (Esc)", "Close (Esc)")).clicked() {
            close = true;
        }
        let side = |left: bool| Rect::from_center_size(pos2(if left { screen.left() + 40.0 } else { screen.right() - 40.0 }, screen.center().y), vec2(46.0, 46.0));
        if k > 0 && glass::icon_button(ui, side(true), "bp-prev", Icon::ChevronLeft, false, true).clicked() {
            go = Some(k - 1);
        }
        if k + 1 < p.list.len() && glass::icon_button(ui, side(false), "bp-next", Icon::ChevronRight, false, true).clicked() {
            go = Some(k + 1);
        }
        if p.own {
            let bar = Rect::from_center_size(pos2(screen.center().x, screen.bottom() - 44.0), vec2(176.0, 40.0));
            let slot = |i: f32| Rect::from_center_size(pos2(bar.left() + 20.0 + i * 68.0, bar.center().y), vec2(40.0, 40.0));
            if glass::icon_button(ui, slot(0.0), "bp-earlier", Icon::ChevronUp, false, k > 0).on_hover_text(l!("Раніше", "Move earlier")).clicked() {
                self.send(Cmd::BotPreviewMove { peer, lang: p.lang.clone(), id: item.id, to: k - 1 });
                p.list.swap(k, k - 1);
                go = Some(k - 1);
            }
            if glass::icon_button(ui, slot(1.0), "bp-later", Icon::ChevronDown, false, k + 1 < p.list.len()).on_hover_text(l!("Пізніше", "Move later")).clicked() {
                self.send(Cmd::BotPreviewMove { peer, lang: p.lang.clone(), id: item.id, to: k + 1 });
                p.list.swap(k, k + 1);
                go = Some(k + 1);
            }
            if glass::icon_button(ui, slot(2.0), "bp-delete", Icon::Trash, false, true).on_hover_text(l!("Видалити", "Delete")).clicked() {
                self.send(Cmd::BotPreviewDelete { peer, lang: p.lang.clone(), id: item.id });
                p.list.remove(k);
                close = true;
            }
        }
        ui.input_mut(|i| {
            if i.consume_key(egui::Modifiers::NONE, Key::Escape) {
                close = true;
            } else if i.consume_key(egui::Modifiers::NONE, Key::ArrowLeft) && k > 0 {
                go = Some(k - 1);
            } else if i.consume_key(egui::Modifiers::NONE, Key::ArrowRight) && k + 1 < p.list.len() {
                go = Some(k + 1);
            }
        });
        // A click beside the picture closes it, as in the media viewer.
        if bg.clicked() && ui.input(|i| i.pointer.interact_pos()).is_some_and(|at| !shown.contains(at)) {
            close = true;
        }
        if close {
            p.viewer = None;
            p.clip = None;
        } else if let Some(to) = go {
            p.viewer = Some(to);
            p.clip = None;
        }
    }

    /// A clip loops silently in the viewer once it's downloaded.
    fn preview_clip(&mut self, ui: &mut Ui, peer: PeerId, p: &mut Previews, item: &BotPreview, shown: Rect, now: f64) {
        let Some(path) = p.videos.get(&item.id).cloned() else {
            if p.asked.insert(item.id) {
                self.send(Cmd::BotPreviewVideo { peer, lang: p.lang.clone(), id: item.id });
            }
            return;
        };
        if p.clip.as_ref().is_none_or(|(id, _)| *id != item.id) {
            let even = |x: f32| ((x / 2.0).round() as usize * 2).max(2);
            let ppp = ui.ctx().pixels_per_point();
            let spec = Spec { path, size: [even(shown.width() * ppp), even(shown.height() * ppp)], from: 0.0, speed: 1.0, looped: true, contain: false };
            p.clip = Some((item.id, Clip::start(spec, 0, now)));
        }
        if let Some((_, c)) = &mut p.clip {
            c.advance(ui.ctx(), &format!("bp{}", item.id), now);
        }
        ui.ctx().request_repaint();
    }
}
