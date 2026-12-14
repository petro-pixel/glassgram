//! Asking before something from a stranger leaves the app: a link whose text hides its real
//! address, a received file that the system would run as a program, or a proxy link that would
//! send every connection through someone's server. As in Telegram Desktop.

use super::*;

/// What waits for the user's answer.
pub(super) enum Opening {
    Link(String),
    /// A web link an HTML widget asked to open: a page can ask without a tap, so we ask the user.
    WidgetLink(String),
    Program(PathBuf),
    /// A `t.me/proxy` link: connect through it?
    Proxy(String),
}

impl App {
    /// A file we received or downloaded: documents open, programs and scripts ask first.
    pub(super) fn open_received(&mut self, path: &std::path::Path) {
        if crate::platform::runnable(path) {
            self.opening = Some(Opening::Program(path.to_owned()));
        } else {
            crate::platform::open_file(path);
        }
    }

    pub(super) fn opening_view(&mut self, ui: &mut Ui) {
        let Some(what) = &self.opening else { return };
        let (title, body, target, go) = match what {
            Opening::Link(url) => (l!("Відкрити посилання?", "Open this link?"), l!("Текст посилання відрізняється від адреси, куди воно веде:", "The link's text differs from where it leads:").to_owned(), url.clone(), l!("Відкрити", "Open")),
            Opening::WidgetLink(url) => (l!("Відкрити посилання?", "Open this link?"), l!("Віджет бота хоче відкрити цю адресу в браузері:", "The bot's widget wants to open this address in the browser:").to_owned(), url.clone(), l!("Відкрити", "Open")),
            Opening::Program(path) => {
                let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
                let body = lf!(
                    "Файл з розширенням .{ext} може бути програмою і запуститься на вашому комп'ютері. Відкривайте лише файли від тих, кому довіряєте.",
                    "A .{ext} file may be a program and will run on your computer. Only open files from people you trust."
                );
                (l!("Запустити файл?", "Run this file?"), body, path.display().to_string(), l!("Запустити", "Run"))
            }
            Opening::Proxy(link) => {
                let target = crate::backend::proxy::Proxy::parse(link).map(|p| format!("{} · {}", p.kind(), p.address())).unwrap_or_else(|_| link.clone());
                let body = l!(
                    "Усі з'єднання з Telegram підуть через цей сервер. Його власник бачитиме, що ви користуєтеся Telegram, але не ваші повідомлення. Вимкнути проксі можна в Налаштуваннях → Додатково.",
                    "Every connection to Telegram will go through this server. Its owner will see that you use Telegram, but not your messages. You can turn the proxy off in Settings → Advanced."
                );
                (l!("Під'єднатися через проксі?", "Connect through a proxy?"), body.to_owned(), target, l!("Під'єднатися", "Connect"))
            }
        };
        let screen = ui.max_rect();
        ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(90));
        ui.interact(screen, ui.scope_id().with("opening-bg"), Sense::CLICK);
        let w = 400.0;
        let text_w = w - 36.0;
        let body_g = ui.painter().layout(body, FontId::proportional(14.0), ink_dim(), text_w);
        let target_g = ui.painter().layout(target, FontId::monospace(12.5), ink(), text_w - 20.0);
        let h = 18.0 + 26.0 + body_g.size().y + 12.0 + target_g.size().y + 20.0 + 12.0 + 34.0 + 18.0;
        let rect = Rect::from_center_size(screen.center(), vec2(w, h));
        glass::glass(ui.painter(), rect, Glass::panel(24.0).with_shadow());
        let inner = rect.shrink(18.0);
        let p = ui.painter();
        p.text(inner.left_top(), Align2::LEFT_TOP, title, FontId::proportional(17.0), ink());
        let mut y = inner.top() + 30.0;
        let body_h = body_g.size().y;
        p.galley(pos2(inner.left(), y), body_g, ink_dim());
        y += body_h + 12.0;
        // The address itself on a plain chip, so it can't be mistaken for part of the text.
        let chip = Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), target_g.size().y + 20.0));
        p.rect_filled(chip, 12.0, glass::veil(22));
        let chip_h = chip.height();
        p.galley(chip.min + vec2(10.0, 10.0), target_g, ink());
        y += chip_h + 12.0;
        let half = (inner.width() - 8.0) / 2.0;
        let (cancel_label, cancel_is_reveal) = match what {
            Opening::Program(_) => (l!("Показати в теці", "Show in folder"), true),
            Opening::Link(_) | Opening::WidgetLink(_) | Opening::Proxy(_) => (l!("Скасувати", "Cancel"), false),
        };
        // For a program the highlighted button is the safe one.
        let cancel = glass::button(ui, Rect::from_min_size(pos2(inner.left(), y), vec2(half, 34.0)), "opening-cancel", cancel_label, cancel_is_reveal, true).clicked();
        let ok = glass::button(ui, Rect::from_min_size(pos2(inner.right() - half, y), vec2(half, 34.0)), "opening-ok", go, !cancel_is_reveal, true).clicked();
        let esc = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        if !(cancel || ok || esc) {
            return;
        }
        match self.opening.take() {
            Some(Opening::Link(url) | Opening::WidgetLink(url)) if ok => {
                crate::platform::open_url(&url);
            }
            Some(Opening::Program(path)) if ok => crate::platform::run_file(&path),
            Some(Opening::Proxy(link)) if ok => self.add_proxy(link),
            Some(Opening::Program(path)) if cancel && cancel_is_reveal => crate::platform::reveal(&path),
            _ => {}
        }
    }
}

/// A centred question box with an optional checkbox; returns the pressed button's index.
/// The last button is the main one; Esc answers with the first (the cancel one).
pub(super) fn ask_box(ui: &mut Ui, id: &str, title: &str, body: &str, check: Option<(&str, &mut bool)>, buttons: &[&str]) -> Option<usize> {
    let screen = ui.max_rect();
    ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(90));
    ui.interact(screen, ui.scope_id().with((id, "bg")), Sense::CLICK);
    let w = 420.0;
    let text_w = w - 36.0;
    let title_g = ui.painter().layout(title.to_owned(), FontId::proportional(17.0), ink(), text_w);
    let body_g = ui.painter().layout(body.to_owned(), FontId::proportional(14.0), ink_dim(), text_w);
    let check_h = if check.is_some() { 36.0 } else { 0.0 };
    let (title_h, body_h) = (title_g.size().y, body_g.size().y);
    let rect = Rect::from_center_size(screen.center(), vec2(w, 18.0 + title_h + 10.0 + body_h + 16.0 + check_h + 34.0 + 18.0));
    glass::glass(ui.painter(), rect, Glass::panel(24.0).with_shadow());
    let inner = rect.shrink(18.0);
    a11y::title(ui, Rect::from_min_size(inner.left_top(), title_g.size()), id, title);
    ui.painter().galley(inner.left_top(), title_g, ink());
    let mut y = inner.top() + title_h + 10.0;
    ui.painter().galley(pos2(inner.left(), y), body_g, ink_dim());
    y += body_h + 16.0;
    if let Some((label, on)) = check {
        let row = Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), 24.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(row), |ui| ui.checkbox(on, label));
        y += check_h;
    }
    let n = buttons.len().max(1) as f32;
    let bw = (inner.width() - 8.0 * (n - 1.0)) / n;
    let mut pressed = None;
    for (i, label) in buttons.iter().enumerate() {
        let r = Rect::from_min_size(pos2(inner.left() + i as f32 * (bw + 8.0), y), vec2(bw, 34.0));
        if glass::button(ui, r, (id, i), label, i + 1 == buttons.len(), true).clicked() {
            pressed = Some(i);
        }
    }
    let esc = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
    pressed.or(esc.then_some(0))
}
