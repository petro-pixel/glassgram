//! Glass modal for importing chat history from another messenger (`.txt` export):
//! choose file → inspect `checkHistoryImport` result → pick target chat → show server
//! confirmation from `checkHistoryImportPeer` → run `initHistoryImport` + `startHistoryImport`.

use super::*;
use crate::backend::{ChatKind, Cmd, ImportParsed};

enum Stage {
    PickFile,
    CheckingFile,
    ChoosePeer,
    Importing,
    Done,
    Failed(String),
}

#[derive(Default)]
pub(super) struct HistoryImport {
    open: bool,
    stage: Option<Stage>,
    parsed: Option<ImportParsed>,
    selected_peer: Option<PeerId>,
    selected_title: String,
    confirm_text: Option<String>,
    checking_peer: bool,
    peer_error: Option<String>,
    search: String,
}

impl HistoryImport {
    pub(super) fn reset(&mut self) {
        self.stage = Some(Stage::PickFile);
        self.parsed = None;
        self.selected_peer = None;
        self.selected_title.clear();
        self.confirm_text = None;
        self.checking_peer = false;
        self.peer_error = None;
        self.search.clear();
    }
}

impl App {
    pub(super) fn open_history_import(&mut self) {
        self.history_import.open = true;
        if !matches!(self.history_import.stage, Some(Stage::CheckingFile | Stage::Importing)) {
            self.history_import.reset();
        }
    }

    pub(super) fn on_history_import_checked(&mut self, result: Result<ImportParsed, String>) {
        let h = &mut self.history_import;
        match result {
            Ok(parsed) => {
                h.parsed = Some(parsed);
                h.selected_peer = None;
                h.selected_title.clear();
                h.confirm_text = None;
                h.peer_error = None;
                h.checking_peer = false;
                h.stage = Some(Stage::ChoosePeer);
            }
            Err(e) => h.stage = Some(Stage::Failed(e)),
        }
    }

    pub(super) fn on_history_import_peer_checked(&mut self, peer: PeerId, result: Result<String, String>) {
        let h = &mut self.history_import;
        if h.selected_peer != Some(peer) {
            return;
        }
        h.checking_peer = false;
        match result {
            Ok(text) => {
                h.confirm_text = Some(text);
                h.peer_error = None;
            }
            Err(e) => {
                h.confirm_text = None;
                h.peer_error = Some(e);
            }
        }
    }

    pub(super) fn on_history_import_done(&mut self, result: Result<(), String>) {
        let h = &mut self.history_import;
        match result {
            Ok(()) => {
                if !h.open {
                    self.toast = Some((l!("Історію чату імпортовано", "Chat history imported").into(), 0.0, false));
                }
                h.stage = Some(Stage::Done);
            }
            Err(e) => h.stage = Some(Stage::Failed(e)),
        }
    }

    pub(super) fn history_import_view(&mut self, ui: &mut Ui) {
        if !self.history_import.open {
            return;
        }
        let screen = ui.max_rect();
        ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(90));
        ui.interact(screen, ui.scope_id().with("himport-bg"), Sense::CLICK);
        let choosing = matches!(self.history_import.stage, Some(Stage::ChoosePeer));
        let h = if choosing { (screen.height() - 60.0).min(560.0) } else { 290.0 };
        let rect = Rect::from_center_size(screen.center(), vec2(screen.width().min(440.0) - 20.0, h));
        glass::glass(ui.painter(), rect, Glass::panel(26.0).with_shadow());
        let inner = rect.shrink(18.0);
        ui.painter().galley(inner.min, elided(ui, l!("Імпорт історії чату", "Import chat history"), 17.0, ink(), inner.width()), ink());
        let body = Rect::from_min_max(inner.min + vec2(0.0, 34.0), pos2(inner.right(), inner.bottom() - 46.0));
        let mut child = ui.new_child(UiBuilder::new().max_rect(body));
        child.set_clip_rect(body);
        let mut pick_file = false;
        let mut check_peer = None;
        match self.history_import.stage.as_ref().unwrap_or(&Stage::PickFile) {
            Stage::PickFile => {
                child.add(egui::Label::new(egui::RichText::new(l!(
                    "Виберіть текстовий файл експорту (.txt) з іншого месенджера. Перевіряються перші 16 КБ файлу.",
                    "Choose a text export file (.txt) from another messenger. The first 16 KB are inspected."
                )).color(ink()).size(14.0)).wrap());
                child.add_space(12.0);
                let (r, _) = child.allocate_exact_size(vec2(200.0, 34.0), Sense::hover());
                if glass::button(&mut child, r, "himport-pick", l!("Вибрати файл…", "Choose file…"), false, true).clicked() {
                    pick_file = true;
                }
            }
            Stage::CheckingFile => {
                child.label(egui::RichText::new(l!("Перевірка файлу…", "Checking file…")).color(ink()).size(14.0));
                child.add_space(8.0);
                child.add(egui::ProgressBar::new(0.0).fill(ACCENT).desired_height(6.0).animate(true));
            }
            Stage::ChoosePeer => {
                check_peer = self.history_import_peer_body(&mut child);
            }
            Stage::Importing => {
                child.label(egui::RichText::new(l!("Імпорт історії…", "Importing history…")).color(ink()).size(14.0));
                child.add_space(8.0);
                child.add(egui::ProgressBar::new(0.0).fill(ACCENT).desired_height(6.0).animate(true));
            }
            Stage::Done => {
                child.add(egui::Label::new(egui::RichText::new(lf!(
                    "Історію успішно імпортовано в «{}».",
                    "History was successfully imported into \"{}\".",
                    self.history_import.selected_title
                )).color(ink()).size(14.0)).wrap());
            }
            Stage::Failed(e) => {
                child.add(egui::Label::new(egui::RichText::new(e).color(glass::DANGER).size(14.0)).wrap());
            }
        }
        if pick_file
            && let Some(path) = rfd::FileDialog::new()
                .set_title(l!("Виберіть файл експорту", "Choose export file"))
                .add_filter(l!("Текстовий файл", "Text file"), &["txt"])
                .pick_file()
        {
            self.history_import.stage = Some(Stage::CheckingFile);
            self.send(Cmd::CheckHistoryImport(path));
        }
        if let Some((peer, title)) = check_peer {
            let h = &mut self.history_import;
            h.selected_peer = Some(peer);
            h.selected_title = title;
            h.confirm_text = None;
            h.peer_error = None;
            h.checking_peer = true;
            self.send(Cmd::CheckHistoryImportPeer(peer));
        }
        self.history_import_buttons(ui, Rect::from_min_max(pos2(inner.left(), inner.bottom() - 36.0), inner.max));
    }

    fn history_import_peer_body(&mut self, ui: &mut Ui) -> Option<(PeerId, String)> {
        let Some(parsed) = self.history_import.parsed.clone() else { return None };
        let kind_label = match (parsed.pm, parsed.group) {
            (true, false) => l!("Особистий чат", "Personal chat"),
            (false, true) => l!("Група", "Group"),
            _ => l!("Особистий чат або група", "Personal chat or group"),
        };
        let fname = parsed.file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        ui.label(egui::RichText::new(lf!("Файл: {fname}", "File: {fname}")).color(ink_dim()).size(12.5));
        if let Some(title) = &parsed.title {
            ui.label(egui::RichText::new(lf!("Розпізнано: {title} ({kind_label})", "Detected: {title} ({kind_label})")).color(ink()).size(14.0));
        } else {
            ui.label(egui::RichText::new(lf!("Тип: {kind_label}", "Type: {kind_label}")).color(ink()).size(14.0));
        }
        ui.add_space(8.0);
        section_title(ui, l!("Виберіть чат для імпорту", "Select target chat"));
        ui.add(egui::TextEdit::singleline(&mut self.history_import.search).hint_text(l!("Пошук чату", "Search chats")).desired_width(f32::INFINITY));
        ui.add_space(6.0);
        let allow_pm = parsed.pm || !parsed.group;
        let allow_group = parsed.group || !parsed.pm;
        let q = self.history_import.search.trim().to_lowercase();
        let candidates: Vec<(PeerId, String, ChatKind)> = self
            .chats
            .iter()
            .filter(|c| match c.kind {
                ChatKind::User => allow_pm,
                ChatKind::Group => allow_group,
                _ => false,
            })
            .filter(|c| q.is_empty() || c.title.to_lowercase().contains(&q))
            .map(|c| (c.id, c.title.clone(), c.kind))
            .collect();
        let reserve = if self.history_import.confirm_text.is_some() || self.history_import.peer_error.is_some() || self.history_import.checking_peer { 96.0 } else { 0.0 };
        let list_h = (ui.available_height() - reserve).max(80.0);
        let mut clicked = None;
        egui::ScrollArea::vertical().id_salt("himport-peers").max_height(list_h).auto_shrink(false).show(ui, |ui| {
            if candidates.is_empty() {
                ui.label(egui::RichText::new(l!("Немає відповідних чатів", "No matching chats")).color(ink_dim()).size(13.5));
            }
            for (peer, title, kind) in candidates {
                let selected = self.history_import.selected_peer == Some(peer);
                let tag = if kind == ChatKind::Group { l!("Група", "Group") } else { l!("Чат", "Chat") };
                let label = format!("{title} · {tag}");
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
                let resp = glass::button(ui, r, ("himport-peer", peer.bot_api_dialog_id_unchecked()), &label, selected, true);
                if a11y::picked(resp, selected, &label).clicked() && !selected {
                    clicked = Some((peer, title));
                }
                ui.add_space(4.0);
            }
        });
        if self.history_import.checking_peer {
            ui.add_space(6.0);
            ui.label(egui::RichText::new(l!("Перевірка чату…", "Checking chat…")).color(ink_dim()).size(13.0));
        } else if let Some(text) = &self.history_import.confirm_text {
            ui.add_space(6.0);
            ui.add(egui::Label::new(egui::RichText::new(text).color(ink()).size(13.0)).wrap());
        } else if let Some(err) = &self.history_import.peer_error {
            ui.add_space(6.0);
            ui.add(egui::Label::new(egui::RichText::new(err).color(glass::DANGER).size(13.0)).wrap());
        }
        clicked
    }

    fn history_import_buttons(&mut self, ui: &mut Ui, buttons: Rect) {
        let half = (buttons.width() - 8.0) / 2.0;
        let left = Rect::from_min_size(buttons.min, vec2(half, buttons.height()));
        let right = Rect::from_min_size(pos2(buttons.right() - half, buttons.top()), vec2(half, buttons.height()));
        let esc = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        let h = &mut self.history_import;
        match &h.stage {
            Some(Stage::ChoosePeer) => {
                if glass::button(ui, left, "himport-back", l!("Інший файл", "Other file"), false, true).clicked() {
                    h.reset();
                } else if esc {
                    h.open = false;
                }
                let ready = h.selected_peer.is_some() && h.confirm_text.is_some() && !h.checking_peer;
                if glass::button(ui, right, "himport-go", l!("Імпортувати", "Import"), true, ready).clicked()
                    && ready
                    && let (Some(peer), Some(parsed)) = (h.selected_peer, h.parsed.as_ref())
                {
                    let file = parsed.file.clone();
                    h.stage = Some(Stage::Importing);
                    self.send(Cmd::StartHistoryImport { peer, file });
                }
            }
            Some(Stage::Importing) => {
                if glass::button(ui, left, "himport-hide", l!("Сховати", "Hide"), false, true).clicked() || esc {
                    h.open = false;
                }
            }
            Some(Stage::Failed(_)) => {
                if glass::button(ui, left, "himport-close", l!("Закрити", "Close"), false, true).clicked() || esc {
                    h.open = false;
                }
                if glass::button(ui, right, "himport-retry", l!("Спробувати ще раз", "Try again"), false, true).clicked() {
                    h.reset();
                }
            }
            Some(Stage::Done) => {
                if glass::button(ui, buttons, "himport-done-close", l!("Закрити", "Close"), true, true).clicked() || esc {
                    h.open = false;
                }
            }
            _ => {
                if glass::button(ui, buttons, "himport-cancel", l!("Скасувати", "Cancel"), false, true).clicked() || esc {
                    h.open = false;
                }
            }
        }
    }
}
