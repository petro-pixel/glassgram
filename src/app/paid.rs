//! Paid messages, as in Telegram Desktop: the bar over a chat with someone who pays us per message
//! and its "Remove fee" box (with a refund of what they paid), the same from their info; the people
//! who write to us for free and the link for free messages under the price in Privacy → Messages;
//! a group's price (or a channel's direct messages) in its Edit box; opening a free-message link.
//! Paying Stars ourselves is not here: it waits for the payments review.

use super::*;
use crate::backend::{BusinessBotBar, ExportedLink, PaidCmd, PaidEv, PaidPrice};

/// Paid messages state: who pays us, business bot bars, the boxes and the Privacy → Messages extras.
#[derive(Default)]
pub(super) struct Paid {
    /// Stars per message the people we chat with pay us (from their peer settings).
    charges: HashMap<PeerId, i64>,
    /// Connected business bots in private chats (from the same peer settings).
    business_bots: HashMap<PeerId, BusinessBotBar>,
    /// Chats whose peer settings were already asked for.
    asked: HashSet<PeerId>,
    /// The "Remove fee" box.
    remove: Option<RemoveFee>,
    /// People who write to us for free (`None` — not loaded yet), and whether they were asked for.
    exempt: Option<Vec<ChatInfo>>,
    exempt_asked: bool,
    /// The filter of the "add people" list under them, while it is open.
    pick: Option<String>,
    /// The permanent link for free messages, then a temporary one, once asked for.
    link: Option<ExportedLink>,
    temp: Option<ExportedLink>,
    /// The price in the open Edit box: (chat, edited, as loaded).
    pub(super) price: Option<(PeerId, PaidPrice, PaidPrice)>,
}

struct RemoveFee {
    peer: PeerId,
    name: String,
    /// What they paid us so far (`None` — still asked for).
    revenue: Option<i64>,
    refund: bool,
}

/// The price range, as in the own price (Telegram Desktop's slider).
const PRICE_MAX: i64 = 10_000;
const PRICE_START: i64 = 10;
const BAR_H: f32 = 40.0;

impl App {
    pub(super) fn paid_event(&mut self, ev: PaidEv) {
        match ev {
            PaidEv::Charge { peer, stars } => match stars {
                Some(n) => drop(self.paid.charges.insert(peer, n)),
                None => drop(self.paid.charges.remove(&peer)),
            },
            PaidEv::BusinessBot { peer, bot } => match bot {
                Some(b) => drop(self.paid.business_bots.insert(peer, b)),
                None => drop(self.paid.business_bots.remove(&peer)),
            },
            PaidEv::BusinessBotPaused { peer, paused } => {
                if let Some(b) = self.paid.business_bots.get_mut(&peer) {
                    b.paused = paused;
                }
            }
            PaidEv::Revenue { peer, stars } => {
                if let Some(r) = self.paid.remove.as_mut().filter(|r| r.peer == peer) {
                    r.revenue = Some(stars);
                }
            }
            PaidEv::Exempt(list) => self.paid.exempt = Some(list),
            PaidEv::Link(link) if link.expires.is_some() => self.paid.temp = Some(link),
            PaidEv::Link(link) => self.paid.link = Some(link),
            PaidEv::LinkUsed { peer, name, error } => {
                let (text, bad) = match error {
                    None => {
                        if let Some(c) = self.chat_mut(peer) {
                            c.paid_stars = None;
                        }
                        (lf!("Тепер ви можете безкоштовно писати {name}.", "You can now message {name} for free."), false)
                    }
                    Some(e) => (e, true),
                };
                self.toast = Some((text, 0.0, bad));
            }
        }
    }

    /// Room the bar takes under the header; a person's peer settings are asked once per chat.
    pub(super) fn paid_bar_h(&mut self, peer: PeerId) -> f32 {
        if !self.chats.iter().any(|c| c.id == peer && c.kind == ChatKind::User) {
            return 0.0;
        }
        if self.paid.asked.insert(peer) {
            self.send(Cmd::Paid(PaidCmd::LoadCharge(peer)));
        }
        if self.paid.charges.contains_key(&peer) { BAR_H + 8.0 } else { 0.0 }
    }

    /// "<name> pays ⭐ N for each message to you" and "Remove fee".
    pub(super) fn paid_bar(&mut self, ui: &mut Ui, peer: PeerId, rect: Rect) {
        let Some(&stars) = self.paid.charges.get(&peer) else { return };
        let name = self.chats.iter().find(|c| c.id == peer).map(|c| c.title.clone()).unwrap_or_default();
        let p = ui.painter().clone();
        glass::glass(&p, rect, Glass::tinted(rect.height() / 2.0, glass::chrome(), 110).with_shadow().frosted(0.96));
        let label = l!("Зняти плату", "Remove fee");
        let bw = ui.fonts_mut(|f| f.layout_no_wrap(label.to_owned(), FontId::proportional(13.5), ink()).size().x) + 32.0;
        // Lined up with the header's round buttons above it.
        let button = Rect::from_center_size(pos2(rect.right() - 16.0 - bw / 2.0, rect.center().y), vec2(bw, 30.0));
        let text = lf!("{name} платить ⭐ {stars} за кожне повідомлення вам", "{name} pays ⭐ {stars} for each message to you");
        let g = elided(ui, &text, 13.5, ink(), button.left() - rect.left() - 28.0);
        p.galley(pos2(rect.left() + 18.0, rect.center().y - g.size().y / 2.0), g, ink());
        if glass::button(ui, button, ("paid-bar-remove", peer), label, false, true).clicked() {
            self.open_remove_fee(peer, name);
        }
    }

    /// Room the connected business bot bar takes under the header.
    pub(super) fn business_bot_bar_h(&mut self, peer: PeerId) -> f32 {
        if !self.chats.iter().any(|c| c.id == peer && c.kind == ChatKind::User) {
            return 0.0;
        }
        if self.paid.asked.insert(peer) {
            self.send(Cmd::Paid(PaidCmd::LoadCharge(peer)));
        }
        if self.paid.business_bots.contains_key(&peer) { BAR_H + 8.0 } else { 0.0 }
    }

    /// "<bot> is replying here" / "<bot> paused" with Pause/Resume, Remove, and optional Manage button.
    pub(super) fn business_bot_bar(&mut self, ui: &mut Ui, peer: PeerId, rect: Rect) {
        let Some(bot) = self.paid.business_bots.get(&peer).cloned() else { return };
        let p = ui.painter().clone();
        glass::glass(&p, rect, Glass::tinted(rect.height() / 2.0, glass::chrome(), 110).with_shadow().frosted(0.96));
        let remove_label = l!("Вимкнути", "Remove");
        let rw = ui.fonts_mut(|f| f.layout_no_wrap(remove_label.to_owned(), FontId::proportional(13.5), ink()).size().x) + 26.0;
        let remove_r = Rect::from_center_size(pos2(rect.right() - 16.0 - rw / 2.0, rect.center().y), vec2(rw, 30.0));
        let toggle_label = if bot.paused { l!("Відновити", "Resume") } else { l!("Призупинити", "Pause") };
        let tw = ui.fonts_mut(|f| f.layout_no_wrap(toggle_label.to_owned(), FontId::proportional(13.5), ink()).size().x) + 28.0;
        let toggle_r = Rect::from_center_size(pos2(remove_r.left() - 6.0 - tw / 2.0, rect.center().y), vec2(tw, 30.0));
        let mut right_edge = toggle_r.left() - 6.0;
        let mut open_manage = false;
        if !bot.manage_url.is_empty() {
            let ml = l!("Керувати", "Manage");
            let mw = ui.fonts_mut(|f| f.layout_no_wrap(ml.to_owned(), FontId::proportional(13.5), ink()).size().x) + 26.0;
            let mr = Rect::from_center_size(pos2(right_edge - mw / 2.0, rect.center().y), vec2(mw, 30.0));
            if glass::button(ui, mr, ("biz-bot-manage", peer), ml, false, true).clicked() {
                open_manage = true;
            }
            right_edge = mr.left() - 8.0;
        }
        let name = &bot.bot_name;
        let text = if bot.paused { lf!("{name} призупинено", "{name} paused") } else { lf!("{name} відповідає в цьому чаті", "{name} is replying here") };
        let g = elided(ui, &text, 13.5, ink(), (right_edge - rect.left() - 24.0).max(40.0));
        p.galley(pos2(rect.left() + 18.0, rect.center().y - g.size().y / 2.0), g, ink());
        if glass::button(ui, toggle_r, ("biz-bot-toggle", peer), toggle_label, false, true).clicked() {
            self.send(Cmd::Paid(PaidCmd::ToggleBusinessBotPaused { peer, paused: !bot.paused }));
        }
        if glass::tone_button(ui, remove_r, ("biz-bot-disable", peer), remove_label, glass::danger()).clicked() {
            self.send(Cmd::Business(crate::backend::BusinessCmd::DisableChatBot(peer)));
        }
        if open_manage {
            self.open_link(&bot.manage_url);
        }
    }

    /// The row in a person's info: what they pay, a click removes the fee.
    pub(super) fn paid_info_row(&self, ui: &mut Ui, peer: PeerId) -> bool {
        let Some(&n) = self.paid.charges.get(&peer) else { return false };
        let text = lp!(n, ["Платить {n} зірку за повідомлення", "Платить {n} зірки за повідомлення", "Платить {n} зірок за повідомлення"], ["Pays {n} Star per message", "Pays {n} Stars per message"]);
        super::info::info_row(ui, Icon::Star, &text, l!("Натисніть, щоб зняти плату", "Click to remove the fee")).clicked()
    }

    pub(super) fn open_remove_fee(&mut self, peer: PeerId, name: String) {
        self.paid.remove = Some(RemoveFee { peer, name, revenue: None, refund: false });
        self.send(Cmd::Paid(PaidCmd::LoadRevenue(peer)));
    }

    /// "Remove fee": the person writes for free from now on; what they already paid can go back to them.
    pub(super) fn remove_fee_view(&mut self, ui: &mut Ui) {
        let Some(r) = &mut self.paid.remove else { return };
        let inner = super::polls::modal(ui, "remove-fee", 400.0, 200.0);
        let p = ui.painter().clone();
        p.text(inner.left_top(), Align2::LEFT_TOP, l!("Зняти плату", "Remove fee"), FontId::proportional(17.0), ink());
        let text = lf!("{} зможе писати вам безкоштовно.", "{} will be able to message you for free.", r.name);
        let g = ui.painter().layout(text, FontId::proportional(14.0), ink(), inner.width());
        let text_h = g.size().y;
        p.galley(inner.left_top() + vec2(0.0, 34.0), g, ink());
        let mut child = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_max(inner.left_top() + vec2(0.0, 44.0 + text_h), inner.max)));
        match r.revenue {
            None => drop(child.add(egui::Spinner::new().color(ink_dim()))),
            Some(0) => {}
            Some(n) => drop(child.checkbox(&mut r.refund, lf!("Повернути вже сплачені ⭐ {n}", "Refund the ⭐ {n} already paid"))),
        }
        let buttons = Rect::from_min_max(pos2(inner.left(), inner.bottom() - 36.0), inner.max);
        let half = (buttons.width() - 8.0) / 2.0;
        let esc = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        let cancel = glass::button(ui, Rect::from_min_size(buttons.min, vec2(half, 36.0)), "remove-fee-cancel", l!("Скасувати", "Cancel"), false, true).clicked();
        let ok = glass::button(ui, Rect::from_min_size(pos2(buttons.right() - half, buttons.top()), vec2(half, 36.0)), "remove-fee-ok", l!("Зняти плату", "Remove fee"), true, true).clicked();
        if ok {
            let (peer, refund, name) = (r.peer, r.refund && r.revenue.is_some_and(|n| n > 0), r.name.clone());
            self.send(Cmd::Paid(PaidCmd::SetExempt { peer, exempt: true, refund }));
            self.toast = Some((lf!("{name} тепер може писати вам безкоштовно.", "{name} can now message you for free."), 0.0, false));
        }
        if ok || cancel || esc {
            self.paid.remove = None;
        }
    }

    /// Under the own price in Privacy → Messages: who writes for free, and the link for free messages.
    pub(super) fn paid_privacy_extras(&mut self, ui: &mut Ui) {
        let note = |ui: &mut Ui, text: &str| drop(ui.label(egui::RichText::new(text).color(ink_dim()).size(12.5)));
        if !std::mem::replace(&mut self.paid.exempt_asked, true) {
            self.send(Cmd::Paid(PaidCmd::LoadExempt));
        }
        section_title(ui, l!("Без плати", "Exempt from the fee"));
        let w = ui.available_width();
        let mut charge = None;
        for c in self.paid.exempt.iter().flatten() {
            let (r, _) = ui.allocate_exact_size(vec2(w, 40.0), Sense::hover());
            let p = ui.painter();
            glass::avatar(p, pos2(r.left() + 30.0, r.center().y), 14.0, &c.title, c.id.bot_api_dialog_id_unchecked(), None, self.textures.get(&ImgKey::Avatar(c.id)));
            p.galley(pos2(r.left() + 52.0, r.center().y - 9.0), elided(ui, &c.title, 14.0, ink(), w - 110.0), ink());
            let x = Rect::from_center_size(pos2(r.right() - 18.0, r.center().y), vec2(32.0, 32.0));
            if glass::icon_button(ui, x, ("paid-exempt-remove", c.id.bot_api_dialog_id_unchecked()), Icon::Close, false, true).on_hover_text(l!("Знову брати плату", "Charge again")).clicked() {
                charge = Some(c.id);
            }
        }
        if let Some(peer) = charge {
            self.send(Cmd::Paid(PaidCmd::SetExempt { peer, exempt: false, refund: false }));
        }
        self.exempt_picker(ui, w);
        note(ui, l!("Ці люди пишуть вам безкоштовно, навіть якщо їх немає у ваших контактах.", "These people message you for free even if they aren't in your contacts."));

        section_title(ui, l!("Посилання для безкоштовних повідомлень", "Link for free messages"));
        let mut cmd = None;
        for (link, temporary) in [(&self.paid.link, false), (&self.paid.temp, true)] {
            let Some(link) = link else { continue };
            let caption = match link.expires {
                Some(t) => lf!("Тимчасове · діє до {}", "Temporary · works until {}", until(t)),
                None => l!("Постійне", "Permanent").to_owned(),
            };
            if super::info::info_row(ui, Icon::Link, &link.url, &caption).on_hover_text(l!("Копіювати", "Copy")).clicked() {
                self.ctx.copy_text(link.url.clone());
                self.toast = Some((l!("Посилання скопійовано", "Link copied").into(), 0.0, false));
            }
            let (row, _) = ui.allocate_exact_size(vec2(w, 34.0), Sense::hover());
            if glass::button(ui, Rect::from_min_size(row.min + vec2(18.0, 2.0), vec2(170.0, 30.0)), ("paid-link-revoke", temporary), l!("Відкликати", "Revoke"), false, true).clicked() {
                cmd = Some(PaidCmd::ExportLink { revoke: true, temporary });
            }
        }
        // Links are made on request: exporting one creates it on the server.
        if self.paid.link.is_none() || self.paid.temp.is_none() {
            let (row, _) = ui.allocate_exact_size(vec2(w, 34.0), Sense::hover());
            let mut x = row.left() + 18.0;
            if self.paid.link.is_none() {
                if glass::button(ui, Rect::from_min_size(pos2(x, row.top() + 2.0), vec2(170.0, 30.0)), "paid-link-show", l!("Показати посилання", "Show the link"), false, true).clicked() {
                    cmd = Some(PaidCmd::ExportLink { revoke: false, temporary: false });
                }
                x += 178.0;
            }
            if self.paid.temp.is_none() && glass::button(ui, Rect::from_min_size(pos2(x, row.top() + 2.0), vec2(190.0, 30.0)), "paid-link-temp", l!("Тимчасове посилання", "Temporary link"), false, true).clicked() {
                cmd = Some(PaidCmd::ExportLink { revoke: false, temporary: true });
            }
        }
        if let Some(c) = cmd {
            self.send(Cmd::Paid(c));
        }
        note(ui, l!("Хто відкриє це посилання, зможе писати вам безкоштовно. Відкликане посилання перестає діяти.", "Whoever opens this link can message you for free. A revoked link stops working."));
    }

    /// "Add people": a filtered list of private chats; a click exempts the person.
    fn exempt_picker(&mut self, ui: &mut Ui, w: f32) {
        let Some(query) = &mut self.paid.pick else {
            let (row, _) = ui.allocate_exact_size(vec2(w, 34.0), Sense::hover());
            if glass::button(ui, Rect::from_min_size(row.min + vec2(18.0, 2.0), vec2(170.0, 30.0)), "paid-exempt-add", l!("Додати людей", "Add people"), false, true).clicked() {
                self.paid.pick = Some(String::new());
            }
            return;
        };
        let (field, _) = ui.allocate_exact_size(vec2(w.min(360.0), 38.0), Sense::hover());
        glass::search_field(ui, field, query, l!("Пошук людей", "Search people"));
        let q = query.to_lowercase();
        let taken: Vec<PeerId> = self.paid.exempt.iter().flatten().map(|c| c.id).collect();
        let found: Vec<ChatInfo> =
            self.chats.iter().filter(|c| c.kind == ChatKind::User && !taken.contains(&c.id) && (q.is_empty() || c.title.to_lowercase().contains(&q))).take(6).cloned().collect();
        let mut chosen = None;
        for c in &found {
            let (r, resp) = ui.allocate_exact_size(vec2(w, 40.0), Sense::click());
            let p = ui.painter();
            if resp.hovered() {
                p.rect_filled(r, 12.0, glass::veil(16));
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            glass::avatar(p, pos2(r.left() + 30.0, r.center().y), 14.0, &c.title, c.id.bot_api_dialog_id_unchecked(), None, self.textures.get(&ImgKey::Avatar(c.id)));
            p.galley(pos2(r.left() + 52.0, r.center().y - 9.0), elided(ui, &c.title, 14.0, ink(), w - 70.0), ink());
            if resp.clicked() {
                chosen = Some(c.id);
            }
        }
        let (row, _) = ui.allocate_exact_size(vec2(w, 34.0), Sense::hover());
        let done = glass::button(ui, Rect::from_min_size(row.min + vec2(18.0, 2.0), vec2(170.0, 30.0)), "paid-exempt-done", l!("Готово", "Done"), false, true).clicked();
        if let Some(peer) = chosen {
            self.send(Cmd::Paid(PaidCmd::SetExempt { peer, exempt: true, refund: false }));
        }
        if done || chosen.is_some() {
            self.paid.pick = None;
        }
    }

    /// The Edit box keeps the price next to its own fields; set when it opens.
    pub(super) fn paid_price_open(&mut self, peer: PeerId, price: Option<PaidPrice>) {
        self.paid.price = price.map(|p| (peer, p, p));
    }

    /// The command for "Save" in the Edit box, if the price changed.
    pub(super) fn paid_price_save(&mut self, peer: PeerId) -> Option<Cmd> {
        let (p, now, was) = self.paid.price.take()?;
        (p == peer && now != was).then_some(Cmd::Paid(PaidCmd::SetGroupPrice { peer, price: now }))
    }
}

/// The Edit box section: a supergroup's price per message, or a channel's direct messages and their price.
pub(super) fn price_section(ui: &mut Ui, price: &mut Option<(PeerId, PaidPrice, PaidPrice)>, peer: PeerId) {
    let Some((_, p, _)) = price.as_mut().filter(|(id, _, _)| *id == peer) else { return };
    let note = |ui: &mut Ui, text: &str| drop(ui.label(egui::RichText::new(text).color(ink_dim()).size(12.5)));
    if let Some(direct) = &mut p.direct {
        section_title(ui, l!("Особисті повідомлення", "Direct messages"));
        ui.checkbox(direct, l!("Дозволити особисті повідомлення каналу", "Allow direct messages to the channel"));
        note(ui, l!("Підписники зможуть писати каналу; адміністратори відповідають від його імені.", "Subscribers will be able to message the channel; admins answer on its behalf."));
        if !*direct {
            p.stars = 0;
            return;
        }
    } else {
        section_title(ui, l!("Платні повідомлення", "Paid messages"));
    }
    let mut on = p.stars > 0;
    if ui.checkbox(&mut on, l!("Брати зірки за повідомлення", "Charge Stars for messages")).changed() {
        p.stars = if on { PRICE_START } else { 0 };
    }
    if on {
        ui.spacing_mut().slider_width = 220.0;
        ui.add(egui::Slider::new(&mut p.stars, 1..=PRICE_MAX).logarithmic(true).text("⭐"));
        note(ui, l!("Кожне повідомлення коштуватиме стільки зірок; адміністратори пишуть безкоштовно.", "Each message will cost this many Stars; admins write for free."));
    }
}

/// "12.03 14:00" in local time.
fn until(ts: i32) -> String {
    jiff::Timestamp::from_second(ts as i64).map(|t| t.to_zoned(jiff::tz::TimeZone::system()).strftime("%d.%m %H:%M").to_string()).unwrap_or_default()
}
