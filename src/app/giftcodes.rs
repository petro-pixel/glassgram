//! The Premium gift code box, as in Telegram Desktop: who gave the code, for how long, from which
//! giveaway, whether it is used, and "Use link" that activates Premium for us. Opened from
//! `t.me/giftcode/<slug>`, `tg://giftcode?slug=<slug>` and the gift code service message.

use super::*;
use crate::backend::{premium_for, GiftCodeInfo};

#[derive(Default)]
pub(super) struct GiftCodes {
    open: Option<GiftBox>,
}

struct GiftBox {
    slug: String,
    /// `None` — waiting for the server.
    info: Option<Result<GiftCodeInfo, String>>,
    /// "Use link" was pressed and the server hasn't answered.
    applying: bool,
    /// The code is ours now.
    done: bool,
    /// Why applying failed.
    error: Option<String>,
}

/// The slug of `t.me/giftcode/<slug>` or `tg://giftcode?slug=<slug>`; strict, as it ends up in a request.
pub(super) fn tme_giftcode(url: &str) -> Option<String> {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let slug = if let Some(r) = rest.strip_prefix("t.me/giftcode/").or_else(|| rest.strip_prefix("telegram.me/giftcode/")) {
        r.split(['/', '?', '#']).next()?.to_owned()
    } else {
        let q = url.strip_prefix("tg://giftcode?").or_else(|| url.strip_prefix("tg:giftcode?"))?;
        q.split('#').next()?.split('&').find_map(|kv| kv.strip_prefix("slug="))?.to_owned()
    };
    let ok = (4..=64).contains(&slug.len()) && slug.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    ok.then_some(slug)
}

fn date(t: i64) -> String {
    jiff::Timestamp::from_second(t).map(|t| t.to_zoned(jiff::tz::TimeZone::system()).strftime("%d.%m.%Y").to_string()).unwrap_or_default()
}

impl App {
    pub(super) fn open_gift_code(&mut self, slug: String) {
        // Before sending: the demo answers inside `send`.
        self.gift_codes.open = Some(GiftBox { slug: slug.clone(), info: None, applying: false, done: false, error: None });
        self.send(Cmd::GiftCodeCheck(slug));
    }

    pub(super) fn on_gift_code(&mut self, slug: String, result: Result<GiftCodeInfo, String>) {
        if let Some(b) = self.gift_codes.open.as_mut().filter(|b| b.slug == slug) {
            b.info = Some(result);
        }
    }

    pub(super) fn on_gift_code_applied(&mut self, slug: String, result: Result<(), String>) {
        let Some(b) = self.gift_codes.open.as_mut().filter(|b| b.slug == slug) else { return };
        b.applying = false;
        match result {
            Ok(()) => {
                b.done = true;
                if let Some(Ok(i)) = &mut b.info {
                    i.used = Some(jiff::Timestamp::now().as_second());
                }
            }
            Err(e) => b.error = Some(e),
        }
    }

    pub(super) fn gift_code_view(&mut self, ui: &mut Ui) {
        let Some(b) = &self.gift_codes.open else { return };
        let screen = ui.max_rect();
        ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(90));
        let bg = ui.interact(screen, ui.scope_id().with("gift-bg"), Sense::CLICK);
        let w = screen.width().min(400.0) - 20.0;
        let text_w = w - 36.0;
        let font = FontId::proportional(14.0);
        // The title, then the rows: label and value on one line each.
        let mut rows: Vec<(String, Color32)> = Vec::new();
        let mut usable = false;
        match &b.info {
            None => {}
            Some(Err(e)) => rows.push((e.clone(), glass::danger())),
            Some(Ok(i)) => {
                if let Some(from) = &i.from {
                    rows.push((if i.via_giveaway { lf!("Розіграш каналу: {from}", "Giveaway by: {from}") } else { lf!("Від: {from}", "From: {from}") }, ink()));
                } else if i.via_giveaway {
                    rows.push((l!("Приз розіграшу", "A giveaway prize").to_owned(), ink()));
                }
                if let Some(to) = &i.to {
                    rows.push((lf!("Для: {to}", "To: {to}"), ink()));
                }
                rows.push((lf!("Створено: {}", "Created: {}", date(i.date)), ink_dim()));
                match i.used {
                    Some(t) if b.done => rows.push((lf!("Активовано {}. Telegram Premium увімкнено.", "Activated on {}. Telegram Premium is on.", date(t)), ink())),
                    Some(t) => rows.push((lf!("Цей код уже використано {}.", "This code was already used on {}.", date(t)), glass::danger())),
                    None => {
                        usable = true;
                        rows.push((l!("Код ще не використано.", "This code hasn't been used yet.").to_owned(), ink()));
                    }
                }
            }
        }
        if let Some(e) = &b.error {
            rows.push((e.clone(), glass::danger()));
        }
        let title = match &b.info {
            Some(Ok(i)) => premium_for(i.days),
            _ => l!("Подарунковий код", "Gift code").to_owned(),
        };
        let galleys: Vec<_> = rows.into_iter().map(|(t, c)| (ui.painter().layout(t, font.clone(), c, text_w), c)).collect();
        let body_h: f32 = galleys.iter().map(|(g, _)| g.size().y + 6.0).sum::<f32>().max(40.0);
        let h = 56.0 + body_h + 14.0 + if usable && !b.done { 36.0 + 8.0 } else { 0.0 } + 36.0 + 18.0;
        let panel = Rect::from_center_size(screen.center(), vec2(w, h));
        glass::glass(ui.painter(), panel, Glass::panel(24.0).with_shadow());
        ui.interact(panel, ui.scope_id().with("gift-panel"), Sense::CLICK);
        ui.painter().text(pos2(panel.left() + 18.0, panel.top() + 28.0), Align2::LEFT_CENTER, title, FontId::proportional(17.0), ink());
        let mut y = panel.top() + 56.0;
        if galleys.is_empty() {
            ui.put(Rect::from_min_size(pos2(panel.left() + 18.0, y), vec2(text_w, 30.0)), egui::Spinner::new().size(22.0).color(ink()));
        }
        for (g, c) in galleys {
            let gh = g.size().y;
            ui.painter().galley(pos2(panel.left() + 18.0, y), g, c);
            y += gh + 6.0;
        }
        let (applying, done) = (b.applying, b.done);
        let slug = b.slug.clone();
        let mut apply = false;
        let mut btn_y = panel.bottom() - 18.0 - 36.0;
        let close = Rect::from_min_size(pos2(panel.left() + 18.0, btn_y), vec2(text_w, 36.0));
        if usable && !done {
            btn_y -= 44.0;
            let use_r = Rect::from_min_size(pos2(panel.left() + 18.0, btn_y), vec2(text_w, 36.0));
            let label = if applying { l!("Активація…", "Activating…") } else { l!("Використати посилання", "Use link") };
            apply = glass::button(ui, use_r, "gift-use", label, true, !applying).clicked();
        }
        let esc = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        let closed = glass::button(ui, close, "gift-close", if done { l!("Готово", "Done") } else { l!("Закрити", "Close") }, !(usable && !done), true).clicked();
        if apply {
            // Only the click on the button spends the code.
            if let Some(b) = &mut self.gift_codes.open {
                b.applying = true;
                b.error = None;
            }
            self.send(Cmd::GiftCodeApply(slug));
        }
        if closed || esc || (bg.clicked() && !applying) {
            self.gift_codes.open = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::tme_giftcode;

    #[test]
    fn gift_code_links() {
        assert_eq!(tme_giftcode("https://t.me/giftcode/AbCd1234_x"), Some("AbCd1234_x".into()));
        assert_eq!(tme_giftcode("t.me/giftcode/AbCd1234?x=1"), Some("AbCd1234".into()));
        assert_eq!(tme_giftcode("tg://giftcode?slug=AbCd1234"), Some("AbCd1234".into()));
        assert_eq!(tme_giftcode("tg://giftcode?x=1&slug=AbCd1234"), Some("AbCd1234".into()));
        assert_eq!(tme_giftcode("https://t.me/giftcode/"), None);
        assert_eq!(tme_giftcode("https://t.me/giftcode/ab"), None);
        assert_eq!(tme_giftcode("https://t.me/giftcode/a b c d e"), None);
        assert_eq!(tme_giftcode("https://example.com/giftcode/AbCd1234"), None);
        assert_eq!(tme_giftcode("tg://giftcode?slug=../../x"), None);
    }
}
