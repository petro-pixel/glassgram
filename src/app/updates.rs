//! Updates of Glassgram itself, as Telegram Desktop's "Update Telegram" at the bottom of the chat
//! list: on start and once a day the latest GitHub release is checked (`selfupdate.rs`, on a thread),
//! a newer one shows a bar with "What's new", "Update" and "Skip this version". On Windows "Update"
//! downloads the installer, checks its SHA-256 and runs it as the app quits; elsewhere it opens the
//! release page. Settings → Advanced → "Updates" turns the check off.

use super::*;
use crate::selfupdate::{self, Fail, Release};

/// How often a running app asks again, in seconds.
const CHECK_EVERY: f64 = 24.0 * 3600.0;
/// After start: let the window and the connection come up first.
const FIRST_CHECK_AT: f64 = 5.0;
const BAR_H: f32 = 78.0;

enum Done {
    Checked(Result<Option<Release>, String>),
    Progress(u64, u64),
    Downloaded(Result<PathBuf, Fail>),
}

pub(super) struct Updates {
    tx: mpsc::Sender<Done>,
    rx: mpsc::Receiver<Done>,
    /// A release newer than this build.
    release: Option<Release>,
    /// UI time of the last check (`None` — not yet).
    checked_at: Option<f64>,
    checking: bool,
    /// The last check failed, with why (Settings shows it).
    error: Option<String>,
    /// Bytes received and total while the installer downloads.
    downloading: Option<(u64, u64)>,
    /// The verified installer, started when the app quits.
    ready: Option<PathBuf>,
    /// "Later": the bar is hidden until the next start.
    later: bool,
    notes_open: bool,
}

impl Default for Updates {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self { tx, rx, release: None, checked_at: None, checking: false, error: None, downloading: None, ready: None, later: false, notes_open: false }
    }
}

impl App {
    /// Each frame: takes in what the threads finished, starts a due check, shows the notes window.
    pub(super) fn updates_frame(&mut self, ui: &mut Ui) {
        self.updates_poll();
        let now = ui.input(|i| i.time);
        let due = self.updates.checked_at.map_or(now >= FIRST_CHECK_AT, |t| now - t >= CHECK_EVERY);
        if due && self.settings.update_check && !self.updates.checking {
            self.check_updates(now);
        }
        if self.updates.notes_open {
            self.release_notes_view(ui);
        }
    }

    fn check_updates(&mut self, now: f64) {
        let u = &mut self.updates;
        u.checked_at = Some(now);
        u.error = None;
        if self.demo {
            // No network in the demo: a made-up newer release.
            u.release = Some(demo::update_release());
            return;
        }
        u.checking = true;
        let (tx, ctx) = (u.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Done::Checked(selfupdate::check()));
            ctx.request_repaint();
        });
    }

    fn updates_poll(&mut self) {
        while let Ok(done) = self.updates.rx.try_recv() {
            let u = &mut self.updates;
            match done {
                Done::Checked(res) => {
                    u.checking = false;
                    match res {
                        Ok(r) => u.release = r,
                        Err(e) => {
                            crate::errlog::record(&format!("update check: {e}"));
                            u.error = Some(e);
                        }
                    }
                }
                Done::Progress(got, total) => u.downloading = Some((got, total)),
                Done::Downloaded(res) => {
                    u.downloading = None;
                    match res {
                        Ok(path) => u.ready = Some(path),
                        Err(Fail::NoChecksum) => {
                            // Without a checksum nothing is run: the user downloads it from the page.
                            self.open_release_page();
                            self.toast = Some((l!("У релізу немає контрольної суми — відкрито сторінку релізу", "The release has no checksum, so its page was opened instead").into(), 0.0, true));
                        }
                        Err(Fail::Other(e)) => {
                            crate::errlog::record(&format!("update download: {e}"));
                            self.toast = Some((l!("Не вдалося завантажити оновлення", "Couldn't download the update").into(), 0.0, true));
                        }
                    }
                }
            }
        }
    }

    /// The release offered in the bar: newer, not skipped, not put off.
    fn offered(&self) -> Option<&Release> {
        let r = self.updates.release.as_ref()?;
        (self.settings.update_check && !self.updates.later && r.version != self.settings.skip_version).then_some(r)
    }

    fn open_release_page(&mut self) {
        let page = self.updates.release.as_ref().map_or(crate::RELEASES_URL, |r| r.page.as_str()).to_owned();
        crate::platform::open_url(&page);
    }

    /// "Update": install it ourselves where we can, otherwise the release page.
    fn start_update(&mut self) {
        let Some(rel) = self.updates.release.clone() else { return };
        if self.updates.ready.is_some() {
            // Installed by `updates_on_exit`; `quitting` keeps the tray from catching the close.
            self.quitting = true;
            self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if self.demo || !crate::platform::SELF_INSTALL || rel.installer.is_none() {
            self.open_release_page();
            return;
        }
        if self.updates.downloading.is_some() {
            return;
        }
        self.updates.downloading = Some((0, 0));
        let (tx, ctx) = (self.updates.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let mut shown = 0u64;
            let res = selfupdate::download(&rel, |got, total| {
                if got - shown >= 512 << 10 {
                    shown = got;
                    let _ = tx.send(Done::Progress(got, total));
                    ctx.request_repaint();
                }
            });
            let _ = tx.send(Done::Downloaded(res));
            ctx.request_repaint();
        });
    }

    /// While quitting: hands the verified installer over to Windows.
    pub(super) fn updates_on_exit(&mut self) {
        if let Some(path) = self.updates.ready.take() {
            crate::platform::run_installer(&path);
        }
    }

    /// The bar at the bottom of the chat list; returns what is left of `inner` above it.
    pub(super) fn update_bar(&mut self, ui: &mut Ui, inner: Rect) -> Rect {
        let Some(rel) = self.offered() else { return inner };
        let version = rel.version.clone();
        let rect = Rect::from_min_max(pos2(inner.left(), inner.bottom() - BAR_H), inner.max);
        // A plain tint on the panel: no glass on glass.
        let p = ui.painter();
        p.rect_filled(rect, 18.0, glass::veil(20));
        let pad = 12.0;
        let title = p.text(rect.left_top() + vec2(pad, pad), Align2::LEFT_TOP, lf!("Вийшла версія {version}", "Version {version} is out"), FontId::proportional(14.5), ink());
        a11y::title(ui, title, "update-bar", &lf!("Вийшла версія {version}", "Version {version} is out"));
        let close = Rect::from_min_size(pos2(rect.right() - 34.0, rect.top() + 4.0), vec2(30.0, 30.0));
        if glass::icon_button(ui, close, "update-later", Icon::Close, false, true).on_hover_text(l!("Пізніше", "Later")).clicked() {
            self.updates.later = true;
        }
        let row = rect.top() + 40.0;
        // Three equal capsules, the main action last.
        let w = (rect.width() - 2.0 * (pad - 4.0) - 12.0) / 3.0;
        let notes = Rect::from_min_size(pos2(rect.left() + pad - 4.0, row), vec2(w, 30.0));
        if glass::button(ui, notes, "update-notes", l!("Що нового", "What's new"), false, true).clicked() {
            self.updates.notes_open = true;
        }
        let skip = Rect::from_min_size(pos2(notes.right() + 6.0, row), vec2(w, 30.0));
        let busy = self.updates.downloading.is_some();
        if glass::button(ui, skip, "update-skip", l!("Пропустити", "Skip"), false, !busy).on_hover_text(l!("Пропустити цю версію", "Skip this version")).clicked() {
            self.settings.skip_version = version;
            self.settings.save();
        }
        let go = Rect::from_min_max(pos2(skip.right() + 6.0, row), pos2(rect.right() - pad + 4.0, row + 30.0));
        let label = match (self.updates.downloading, self.updates.ready.is_some()) {
            (Some((got, total)), _) if total > 0 => format!("{}%", got * 100 / total),
            (Some(_), _) => l!("Завантаження…", "Downloading…").to_owned(),
            (None, true) => l!("Перезапустити", "Restart").to_owned(),
            (None, false) => l!("Оновити", "Update").to_owned(),
        };
        if glass::button(ui, go, "update-go", &label, true, !busy).clicked() {
            self.start_update();
        }
        Rect::from_min_max(inner.min, pos2(inner.right(), rect.top() - 8.0))
    }

    /// "What's new": the release notes in a glass window.
    fn release_notes_view(&mut self, ui: &mut Ui) {
        let Some(rel) = self.updates.release.clone() else {
            self.updates.notes_open = false;
            return;
        };
        let screen = ui.max_rect();
        ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(90));
        ui.interact(screen, ui.scope_id().with("update-notes-bg"), Sense::CLICK);
        let rect = Rect::from_center_size(screen.center(), vec2(screen.width().min(480.0) - 20.0, (screen.height() - 80.0).min(520.0)));
        glass::glass(ui.painter(), rect, Glass::panel(26.0).with_shadow());
        let inner = rect.shrink(18.0);
        let title = lf!("Що нового у версії {}", "What's new in version {}", rel.version);
        let t = ui.painter().text(inner.left_top() + vec2(0.0, 12.0), Align2::LEFT_CENTER, &title, FontId::proportional(17.0), ink());
        a11y::title(ui, t, "update-notes", &title);
        let close = Rect::from_min_size(pos2(inner.right() - 32.0, inner.top() - 4.0), vec2(32.0, 32.0));
        let mut shut = glass::icon_button(ui, close, "update-notes-close", Icon::Close, false, true).clicked();
        let body = Rect::from_min_max(pos2(inner.left(), inner.top() + 36.0), pos2(inner.right(), inner.bottom() - 46.0));
        let mut child = ui.new_child(UiBuilder::new().max_rect(body));
        child.set_clip_rect(body);
        egui::ScrollArea::vertical().id_salt("update-notes").auto_shrink(false).show(&mut child, |ui| {
            if rel.notes.trim().is_empty() {
                settings_pages::hint(ui, l!("Опису цього релізу немає.", "This release has no notes."));
            }
            for (line, heading) in notes_lines(&rel.notes) {
                let (size, color) = if heading { (15.0, ink()) } else { (14.0, ink_dim()) };
                ui.label(egui::RichText::new(line).size(size).color(color));
            }
        });
        let bw = (inner.width() - 8.0) / 2.0;
        let y = inner.bottom() - 34.0;
        let page = glass::button(ui, Rect::from_min_size(pos2(inner.left(), y), vec2(bw, 34.0)), "update-notes-page", l!("Сторінка релізу", "Release page"), false, true).clicked();
        let go = glass::button(ui, Rect::from_min_size(pos2(inner.right() - bw, y), vec2(bw, 34.0)), "update-notes-go", l!("Оновити", "Update"), true, self.updates.downloading.is_none()).clicked();
        shut |= ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        if page {
            self.open_release_page();
        }
        if go {
            self.start_update();
        }
        if shut || go || page {
            self.updates.notes_open = false;
        }
    }

    /// Settings → Advanced → "Updates".
    pub(super) fn updates_section(&mut self, ui: &mut Ui) {
        section_title(ui, l!("Оновлення", "Updates"));
        ui.checkbox(&mut self.settings.update_check, l!("Перевіряти оновлення", "Check for updates"));
        settings_pages::hint(ui, l!(
            "Раз на день Glassgram питає GitHub про новий реліз; GitHub бачить вашу IP-адресу, більше нічого не надсилається.",
            "Once a day Glassgram asks GitHub for a new release; GitHub sees your IP address, nothing else is sent."
        ));
        let status = match (&self.updates.release, &self.updates.error) {
            _ if self.updates.checking => l!("Перевірка…", "Checking…").to_owned(),
            (Some(r), _) => lf!("Доступна версія {}", "Version {} is available", r.version),
            (None, Some(_)) => l!("Не вдалося перевірити оновлення", "Couldn't check for updates").to_owned(),
            (None, None) if self.updates.checked_at.is_some() => l!("У вас остання версія", "You have the latest version").to_owned(),
            (None, None) => String::new(),
        };
        settings_pages::hint(ui, &lf!("Версія {}", "Version {}", selfupdate::current()));
        if !status.is_empty() {
            settings_pages::hint(ui, &status);
        }
        let r = ui.allocate_exact_size(vec2(ui.available_width().min(260.0), 32.0), Sense::hover()).0;
        let now = ui.input(|i| i.time);
        if glass::button(ui, r, "update-check-now", l!("Перевірити зараз", "Check now"), false, !self.updates.checking).clicked() {
            // A skipped version is offered again when asked for by hand.
            self.settings.skip_version.clear();
            self.updates.later = false;
            self.check_updates(now);
        }
    }
}

/// Release notes (Markdown) as plain lines: headings flagged, bullets as "•", emphasis marks dropped.
fn notes_lines(notes: &str) -> Vec<(String, bool)> {
    notes
        .lines()
        .map(|l| l.trim_end())
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let t = l.trim_start();
            let heading = t.starts_with('#');
            let t = t.trim_start_matches('#').trim_start();
            let t = match t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
                Some(rest) => format!("•  {rest}"),
                None => t.to_owned(),
            };
            (t.replace("**", "").replace("__", "").replace('`', ""), heading)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn notes() {
        let lines = super::notes_lines("## New\n\n- **Bold** item\n* `code`\nplain");
        assert_eq!(lines, vec![("New".to_owned(), true), ("•  Bold item".to_owned(), false), ("•  code".to_owned(), false), ("plain".to_owned(), false)]);
    }
}
