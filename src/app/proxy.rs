//! Settings → Advanced → "Proxy", as in Telegram Desktop: saved SOCKS5 and MTProto proxies with
//! their ping, one click switches to another (or to none) without a restart, a pasted link or a
//! `t.me/proxy` link from a message adds one. The connection itself is `backend/proxy.rs`.

use super::*;
use crate::backend::proxy::Proxy;
use crate::backend::PromoChat;

#[derive(Default)]
pub(super) struct Proxies {
    /// The link being typed or pasted.
    add: String,
    /// Each proxy's last check: `None` while it runs.
    status: HashMap<String, Option<Result<u32, String>>>,
    /// Proxy-sponsored channel returned by `help.getPromoData`.
    promo: Option<PromoChat>,
}

impl App {
    pub(super) fn proxy_section(&mut self, ui: &mut Ui) {
        section_title(ui, l!("Проксі", "Proxy"));
        // Checked once per settings visit, as Telegram Desktop pings its list when opened.
        for link in self.settings.proxies.clone() {
            if !self.proxies.status.contains_key(&link) {
                self.proxies.status.insert(link.clone(), None);
                self.send(Cmd::CheckProxy(link));
            }
        }
        let none = self.settings.proxy.is_empty();
        let r = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover()).0;
        let resp = glass::button(ui, r, "proxy-none", l!("Без проксі", "No proxy"), none, true);
        if a11y::picked(resp, none, l!("Без проксі", "No proxy")).clicked() && !none {
            self.use_proxy(String::new());
        }
        let mut remove = None;
        for (k, link) in self.settings.proxies.clone().into_iter().enumerate() {
            let on = self.settings.proxy == link;
            let row = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover()).0;
            let pick = Rect::from_min_max(row.min, pos2(row.right() - 40.0, row.bottom()));
            let (title, kind) = match Proxy::parse(&link) {
                Ok(p) => (p.address(), p.kind()),
                Err(_) => (link.clone(), "?"),
            };
            let (state, color) = match self.proxies.status.get(&link) {
                Some(Some(Ok(ms))) => (lf!("{kind} · доступний, пінг {ms} мс", "{kind} · available, ping {ms} ms"), ACCENT),
                Some(Some(Err(_))) => (lf!("{kind} · недоступний", "{kind} · unavailable"), glass::DANGER),
                _ => (lf!("{kind} · перевірка…", "{kind} · checking…"), ink_dim()),
            };
            let resp = glass::button(ui, pick, ("proxy", k), "", on, true);
            if a11y::picked(resp, on, &format!("{title}, {state}")).clicked() && !on {
                self.use_proxy(link.clone());
            }
            let fg = if on { Color32::WHITE } else { ink() };
            let p = ui.painter();
            p.text(pos2(pick.left() + 14.0, pick.top() + 13.0), Align2::LEFT_CENTER, &title, FontId::proportional(14.0), fg);
            p.text(pos2(pick.left() + 14.0, pick.top() + 31.0), Align2::LEFT_CENTER, &state, FontId::proportional(12.0), if on { Color32::WHITE } else { color });
            let del = Rect::from_center_size(pos2(row.right() - 18.0, row.center().y), egui::Vec2::splat(32.0));
            let resp = glass::icon_button(ui, del, ("proxy-del", k), Icon::Trash, false, true);
            if a11y::named(resp, &lf!("Видалити: {title}", "Delete: {title}")).on_hover_text(l!("Видалити", "Delete")).clicked() {
                remove = Some(link);
            }
        }
        if let Some(link) = remove {
            self.settings.proxies.retain(|l| *l != link);
            self.proxies.status.remove(&link);
            if self.settings.proxy == link {
                self.use_proxy(String::new());
            }
        }
        ui.add_space(4.0);
        let w = ui.available_width();
        let (field, add) = {
            let row = ui.allocate_exact_size(vec2(w, 36.0), Sense::hover()).0;
            (Rect::from_min_max(row.min, pos2(row.right() - 112.0, row.bottom())), Rect::from_min_max(pos2(row.right() - 104.0, row.top()), row.max))
        };
        glass::text_field(ui, field, &mut self.proxies.add, "t.me/proxy?… · socks5://host:port", false);
        let link = self.proxies.add.trim().to_owned();
        let error = (!link.is_empty()).then(|| Proxy::parse(&link).err()).flatten();
        if glass::button(ui, add, "proxy-add", l!("Додати", "Add"), true, !link.is_empty() && error.is_none()).clicked() {
            self.add_proxy(link);
            self.proxies.add.clear();
        }
        let note = match error {
            Some(e) => egui::RichText::new(e).color(glass::DANGER),
            None => egui::RichText::new(l!("Через проксі йдуть усі з'єднання з Telegram. Власник проксі бачить, що ви користуєтеся Telegram, але не бачить повідомлень.", "Every connection to Telegram goes through the proxy. Its owner can see that you use Telegram, but not your messages.")).color(ink_dim()),
        };
        ui.label(note.size(12.5));
    }

    /// Saves a proxy (if new) and switches to it.
    pub(super) fn add_proxy(&mut self, link: String) {
        if !self.settings.proxies.contains(&link) {
            self.settings.proxies.push(link.clone());
        }
        self.use_proxy(link);
        self.settings.save();
    }

    fn use_proxy(&mut self, link: String) {
        self.settings.proxy = link.clone();
        self.send(Cmd::SetProxy(link));
    }

    pub(super) fn on_proxy_checked(&mut self, link: String, result: Result<u32, String>) {
        if self.settings.proxies.contains(&link) {
            self.proxies.status.insert(link, Some(result));
        }
    }

    pub(super) fn on_promo_chat(&mut self, promo: Option<PromoChat>) {
        self.proxies.promo = promo;
    }

    /// Proxy-sponsored channel pinned above the main chat list, when the active proxy provides one.
    pub(super) fn promo_banner(&self, ui: &mut Ui) -> Option<ChatInfo> {
        let now = jiff::Timestamp::now().as_second();
        let promo = self.proxies.promo.as_ref().filter(|p| p.expires == 0 || p.expires > now)?;
        let (chat, msg) = (promo.chat.clone(), promo.psa_message.clone());
        let w = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(vec2(w, 58.0), Sense::click());
        let hover = ui.ctx().animate_bool(resp.id, resp.hovered());
        let p = ui.painter();
        p.rect_filled(rect, 16.0, glass::veil((if hover > 0.0 { 26.0 } else { 14.0 } + hover * 10.0) as u8));
        let tex = self.textures.get(&ImgKey::Avatar(chat.id));
        glass::avatar(p, pos2(rect.left() + 30.0, rect.center().y), 20.0, &chat.title, chat.id.bot_api_dialog_id_unchecked(), None, tex);
        let badge = l!("Спонсор проксі", "Proxy sponsor");
        let bg = p.layout_no_wrap(badge.to_owned(), FontId::proportional(11.0), ACCENT);
        let bx = rect.right() - bg.size().x - 16.0;
        let chip = Rect::from_min_size(pos2(bx - 6.0, rect.top() + 8.0), bg.size() + vec2(12.0, 4.0));
        p.rect_filled(chip, 8.0, rgba(ACCENT, 28));
        p.galley(pos2(bx, rect.top() + 10.0), bg, ACCENT);
        let text_x = rect.left() + 60.0;
        p.galley(pos2(text_x, rect.top() + 10.0), elided(ui, &chat.title, 14.0, ink(), (chip.left() - text_x - 8.0).max(20.0)), ink());
        let sub = if msg.is_empty() { chat.last_text.as_str() } else { msg.as_str() };
        p.galley(pos2(text_x, rect.top() + 31.0), elided(ui, sub, 12.5, ink_dim(), (rect.right() - text_x - 12.0).max(20.0)), ink_dim());
        let resp = if msg.is_empty() { resp } else { resp.on_hover_text(&msg) };
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        resp.clicked().then_some(chat)
    }

    /// Settings closed: the next visit checks the list again.
    pub(super) fn forget_proxy_checks(&mut self) {
        self.proxies.status.clear();
    }
}
