//! The AI editor of the message field, as in Telegram Desktop: from the send button's menu, a
//! window with the draft and its rewrite — proofread, with emoji, translated or in a tone — with
//! an optional diff view, rich Markdown mode, custom tone creation/editing, and "Apply".

use super::*;
use crate::backend::{AiComposeOut, AiDiffKind, AiDiffPart, AiMode, AiTone, AiToneKey};
use eframe::egui::{TextFormat, text::LayoutJob};

#[derive(Default)]
pub(super) struct AiCompose {
    /// The open window; `None` when closed.
    open: Option<Editing>,
    /// The tones from `aicompose.getTones`, asked once per run.
    tones: Vec<AiTone>,
    tones_asked: bool,
    /// Inline form for creating or editing a custom tone.
    tone_draft: Option<ToneDraft>,
}

struct ToneDraft {
    editing: Option<AiToneKey>,
    title: String,
    prompt: String,
}

struct Editing {
    peer: PeerId,
    /// The draft as it was when the window opened (markup).
    source: String,
    mode: AiMode,
    rich: bool,
    show_diff: bool,
    /// `None` — waiting for the server.
    result: Option<Result<AiComposeOut, String>>,
}

fn diff_layout(parts: &[AiDiffPart], size: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let font = FontId::proportional(size);
    for p in parts {
        match &p.kind {
            AiDiffKind::Same => job.append(&p.text, 0.0, TextFormat::simple(font.clone(), ink())),
            AiDiffKind::Insert => {
                let c = glass::tag_color(3);
                job.append(&p.text, 0.0, TextFormat { font_id: font.clone(), color: c, background: glass::rgba(c, 32), ..Default::default() });
            }
            AiDiffKind::Delete => {
                let c = glass::danger();
                job.append(&p.text, 0.0, TextFormat { font_id: font.clone(), color: c, strikethrough: egui::Stroke::new(1.5, c), ..Default::default() });
            }
            AiDiffKind::Replace { old } => {
                let red = glass::danger();
                let green = glass::tag_color(3);
                job.append(old, 0.0, TextFormat { font_id: font.clone(), color: red, strikethrough: egui::Stroke::new(1.5, red), ..Default::default() });
                job.append(" ", 0.0, TextFormat::simple(font.clone(), ink_dim()));
                job.append(&p.text, 0.0, TextFormat { font_id: font.clone(), color: green, background: glass::rgba(green, 32), ..Default::default() });
            }
        }
    }
    job
}

impl App {
    /// The tones are asked once per run, by the editor or by a summary's menu.
    pub(super) fn want_ai_tones(&mut self) {
        if !self.ai_compose.tones_asked {
            self.ai_compose.tones_asked = true;
            self.send(Cmd::LoadAiTones);
        }
    }

    pub(super) fn open_ai_compose(&mut self, peer: PeerId) {
        let source = self.draft.trim().to_owned();
        if source.is_empty() {
            return;
        }
        self.ai_compose.tone_draft = None;
        self.ai_compose.open = Some(Editing { peer, source, mode: AiMode::Proofread, rich: false, show_diff: false, result: None });
        self.want_ai_tones();
        self.ai_compose_ask(AiMode::Proofread, false);
    }

    fn ai_compose_ask(&mut self, mode: AiMode, rich: bool) {
        let Some(e) = &mut self.ai_compose.open else { return };
        e.mode = mode.clone();
        e.rich = rich;
        e.result = None;
        let draft = e.source.clone();
        self.send(Cmd::AiCompose { draft, mode, rich });
    }

    pub(super) fn on_ai_composed(&mut self, draft: String, mode: AiMode, rich: bool, result: Result<AiComposeOut, String>) {
        // Only the answer to the latest question for this draft.
        if let Some(e) = self.ai_compose.open.as_mut().filter(|e| e.source == draft && e.mode == mode && e.rich == rich) {
            if let Ok(out) = &result
                && out.diff.is_empty()
            {
                e.show_diff = false;
            }
            e.result = Some(result);
        }
    }

    pub(super) fn on_ai_tones(&mut self, tones: Vec<AiTone>) {
        self.ai_text_tones(&tones);
        self.ai_compose.tones = tones;
    }

    pub(super) fn on_ai_tone_saved(&mut self, tone: AiTone) {
        if let Some(slot) = self.ai_compose.tones.iter_mut().find(|t| t.key == tone.key) {
            *slot = tone;
        } else {
            self.ai_compose.tones.push(tone);
        }
        self.ai_compose.tone_draft = None;
    }

    pub(super) fn on_ai_tone_removed(&mut self, key: AiToneKey) {
        self.ai_compose.tones.retain(|t| t.key != key);
        let rich = self.ai_compose.open.as_ref().filter(|e| e.mode == AiMode::Tone(key)).map(|e| e.rich);
        if let Some(rich) = rich {
            self.ai_compose_ask(AiMode::Proofread, rich);
        }
    }

    pub(super) fn ai_compose_view(&mut self, ui: &mut Ui, peer: PeerId, rect: Rect) {
        let Some(e) = &mut self.ai_compose.open else { return };
        if e.peer != peer {
            self.ai_compose.open = None;
            return;
        }
        let panel_h = if self.ai_compose.tone_draft.is_some() { 540.0 } else { 490.0 };
        let panel = Rect::from_center_size(rect.center(), vec2((rect.width() - 32.0).min(480.0), (rect.height() - 40.0).min(panel_h)));
        glass::glass(ui.painter(), panel, Glass::panel(24.0).with_shadow());
        ui.interact(panel, ui.scope_id().with("ai-compose-bg"), Sense::CLICK);
        ui.painter().text(pos2(panel.left() + 18.0, panel.top() + 28.0), Align2::LEFT_CENTER, l!("Редактор ШІ", "AI editor"), FontId::proportional(17.0), ink());
        let close = Rect::from_center_size(pos2(panel.right() - 30.0, panel.top() + 28.0), vec2(34.0, 34.0));
        let esc = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        if glass::icon_button(ui, close, "ai-compose-close", Icon::Close, false, true).clicked() || esc {
            self.ai_compose.open = None;
            return;
        }
        let body = Rect::from_min_max(pos2(panel.left() + 16.0, panel.top() + 56.0), pos2(panel.right() - 16.0, panel.bottom() - 62.0));
        let mut ask: Option<(AiMode, bool)> = None;
        let mut edit_tone: Option<ToneDraft> = None;
        let mut delete_tone: Option<AiToneKey> = None;
        let mut unsave_tone: Option<AiToneKey> = None;
        let mut child = ui.new_child(UiBuilder::new().max_rect(body));
        child.spacing_mut().item_spacing = vec2(8.0, 8.0);
        child.horizontal_wrapped(|ui| {
            if info::chip(ui, l!("Виправити", "Proofread"), e.mode == AiMode::Proofread).clicked() {
                ask = Some((AiMode::Proofread, e.rich));
            }
            if info::chip(ui, l!("Додати емодзі", "Add emoji"), e.mode == AiMode::Emojify).clicked() {
                ask = Some((AiMode::Emojify, e.rich));
            }
            let to = match &e.mode {
                AiMode::Translate(to) => Some(to.as_str()),
                _ => None,
            };
            let label = to.map_or_else(|| l!("Перекласти", "Translate").to_owned(), |c| {
                let up = c.to_uppercase();
                lf!("Переклад: {up}", "Translate: {up}")
            });
            let tr = info::chip(ui, &label, to.is_some());
            egui::Popup::menu(&tr).gap(6.0).width(200.0).show(|ui| {
                for (code, name) in translate::LANGS {
                    if glass::menu_button(ui, if Some(code) == to { Icon::Check } else { Icon::Globe }, name).clicked() {
                        ask = Some((AiMode::Translate(code.to_owned()), e.rich));
                    }
                }
            });
            for t in &self.ai_compose.tones {
                let resp = info::chip(ui, &t.title, e.mode == AiMode::Tone(t.key.clone()));
                if resp.clicked() {
                    ask = Some((AiMode::Tone(t.key.clone()), e.rich));
                }
                if matches!(t.key, AiToneKey::Id { .. }) {
                    resp.context_menu(|ui| {
                        if t.creator {
                            if glass::menu_button(ui, Icon::Pencil, l!("Редагувати", "Edit")).clicked() {
                                edit_tone = Some(ToneDraft { editing: Some(t.key.clone()), title: t.title.clone(), prompt: t.prompt.clone() });
                                ui.close();
                            }
                            if glass::menu_button(ui, Icon::Trash, l!("Видалити", "Delete")).clicked() {
                                delete_tone = Some(t.key.clone());
                                ui.close();
                            }
                        } else if glass::menu_button(ui, Icon::Trash, l!("Прибрати тон", "Remove tone")).clicked() {
                            unsave_tone = Some(t.key.clone());
                            ui.close();
                        }
                    });
                }
            }
            if info::chip(ui, l!("+ Тон", "+ Tone"), self.ai_compose.tone_draft.is_some()).clicked() {
                edit_tone = Some(ToneDraft { editing: None, title: String::new(), prompt: String::new() });
            }
        });

        let mut tone_cmd: Option<Cmd> = None;
        let mut close_tone = false;
        if let Some(td) = &mut self.ai_compose.tone_draft {
            let w = body.width();
            child.label(egui::RichText::new(if td.editing.is_some() { l!("Редагувати тон", "Edit tone") } else { l!("Новий тон", "New tone") }).size(12.5).color(ink_dim()));
            let tr = child.allocate_exact_size(vec2(w, 34.0), Sense::hover()).0;
            glass::text_field(&mut child, tr, &mut td.title, l!("Назва тону", "Tone title"), false);
            if td.title.chars().count() > 32 {
                td.title = td.title.chars().take(32).collect();
            }
            let pr = child.allocate_exact_size(vec2(w, 56.0), Sense::hover()).0;
            glass::text_area(&mut child, pr, &mut td.prompt, l!("Інструкція для ШІ", "Prompt for AI"), egui::Modifiers::COMMAND);
            if td.prompt.chars().count() > 500 {
                td.prompt = td.prompt.chars().take(500).collect();
            }
            let can_save = !td.title.trim().is_empty() && !td.prompt.trim().is_empty();
            child.horizontal(|ui| {
                let b1 = ui.allocate_exact_size(vec2(100.0, 30.0), Sense::hover()).0;
                if glass::button(ui, b1, "ai-tone-cancel", l!("Скасувати", "Cancel"), false, true).clicked() {
                    close_tone = true;
                }
                let b2 = ui.allocate_exact_size(vec2(110.0, 30.0), Sense::hover()).0;
                if glass::button(ui, b2, "ai-tone-save", l!("Зберегти", "Save"), true, can_save).clicked() {
                    let (title, prompt) = (td.title.trim().to_owned(), td.prompt.trim().to_owned());
                    tone_cmd = Some(match td.editing.clone() {
                        Some(key) => Cmd::AiUpdateTone { key, title, prompt },
                        None => Cmd::AiCreateTone { title, prompt, emoji_id: 0 },
                    });
                }
            });
        }

        let wrap = body.width() - 24.0;
        let caption = |ui: &mut Ui, text: &str| {
            ui.add_space(4.0);
            ui.label(egui::RichText::new(text).size(12.5).color(ink_dim()));
        };
        caption(&mut child, l!("Оригінал", "Original"));
        egui::ScrollArea::vertical().id_salt("ai-compose-source").max_height(86.0).auto_shrink([false, true]).show(&mut child, |ui| {
            ui.label(format::markup_layout(&e.source, 14.0, ink_dim(), ink_dim(), ink_dim(), wrap));
        });
        let has_diff = matches!(&e.result, Some(Ok(out)) if !out.diff.is_empty());
        child.horizontal(|ui| {
            ui.label(egui::RichText::new(l!("Результат", "Result")).size(12.5).color(ink_dim()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if info::chip(ui, "Markdown", e.rich).clicked() {
                    ask = Some((e.mode.clone(), !e.rich));
                }
                if has_diff && info::chip(ui, l!("Зміни", "Diff"), e.show_diff).clicked() {
                    e.show_diff = !e.show_diff;
                }
            });
        });
        let left = child.available_rect_before_wrap();
        let shown = Rect::from_min_size(left.min, vec2(left.width(), left.height().max(40.0)));
        child.painter().rect_filled(shown, 14.0, glass::veil(10));
        let inner = shown.shrink(12.0);
        match &e.result {
            None => {
                child.put(Rect::from_center_size(shown.center(), vec2(22.0, 22.0)), egui::Spinner::new().size(22.0).color(ink()));
            }
            Some(Err(err)) => {
                let g = child.painter().layout(err.clone(), FontId::proportional(13.5), glass::danger(), inner.width());
                child.painter().galley(inner.min, g, glass::danger());
            }
            Some(Ok(out)) => {
                let mut res = child.new_child(UiBuilder::new().max_rect(inner));
                egui::ScrollArea::vertical().id_salt("ai-compose-result").auto_shrink(false).show(&mut res, |ui| {
                    if e.show_diff && !out.diff.is_empty() {
                        let mut job = diff_layout(&out.diff, 15.0);
                        job.wrap.max_width = inner.width() - 12.0;
                        ui.label(job);
                    } else {
                        ui.label(format::markup_layout(&out.text, 15.0, ink(), ink_dim(), glass::link(false), inner.width() - 12.0));
                    }
                });
            }
        }
        let ready = matches!(e.result, Some(Ok(_)));
        let (mode_now, rich_now) = (e.mode.clone(), e.rich);
        let half = (panel.width() - 16.0 * 2.0 - 8.0) / 2.0;
        let cancel = Rect::from_min_size(pos2(panel.left() + 16.0, panel.bottom() - 50.0), vec2(half, 36.0));
        let apply = Rect::from_min_size(pos2(cancel.right() + 8.0, cancel.top()), vec2(half, 36.0));
        if glass::button(ui, cancel, "ai-compose-cancel", l!("Скасувати", "Cancel"), false, true).clicked() {
            self.ai_compose.open = None;
            return;
        }
        if glass::button(ui, apply, "ai-compose-apply", l!("Застосувати", "Apply"), true, ready).clicked()
            && let Some(Editing { result: Some(Ok(out)), .. }) = self.ai_compose.open.take()
        {
            self.draft = out.text;
            self.draft_edited_at = ui.input(|i| i.time);
            self.focus_composer();
            return;
        }
        if close_tone {
            self.ai_compose.tone_draft = None;
        }
        if let Some(td) = edit_tone {
            self.ai_compose.tone_draft = Some(td);
        }
        if let Some(cmd) = tone_cmd {
            self.send(cmd);
        }
        if let Some(key) = delete_tone {
            self.send(Cmd::AiDeleteTone(key));
        }
        if let Some(key) = unsave_tone {
            self.send(Cmd::AiSaveTone { key, unsave: true });
        }
        if let Some((mode, rich)) = ask.filter(|(m, r)| *m != mode_now || *r != rich_now) {
            self.ai_compose_ask(mode, rich);
        }
    }
}
