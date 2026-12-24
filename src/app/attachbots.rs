//! Bots in the attachment menu: they are listed in the 📎 right-click menu for the chat types
//! they allow and open their mini app for the chat. `t.me/<bot>?startattach` adds one after a
//! confirmation; a right-click on a bot in the menu removes it. As in Telegram Desktop.

use super::*;
use crate::backend::{AttachBot, AttachPeer, WebAppKind};

/// Parsed `t.me/<bot>?startattach[=<param>][&choose=<types>]` link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct StartAttach {
    pub bot: String,
    pub param: String,
    pub choose: Vec<AttachPeer>,
}

/// A question about the menu, waiting for the user.
pub(super) enum AttachAsk {
    /// Add the bot of a `startattach` link, then open it in `peer` (or pick a chat when `choose` is set); `write`: the checkbox.
    Add { peer: PeerId, bot: AttachBot, start_param: String, choose: Vec<AttachPeer>, write: bool },
    /// Chat picker requested by `startattach&choose=`.
    Choose { bot: AttachBot, start_param: String, allowed: Vec<AttachPeer>, filter: String },
    Remove(AttachBot),
}

#[derive(Default)]
pub(super) struct AttachMenu {
    /// The list from the server and its hash, so a repeated load costs nothing.
    bots: Vec<AttachBot>,
    hash: i64,
    /// Loaded (or loading) in this session.
    requested: bool,
    ask: Option<AttachAsk>,
    /// Added from a link: opened once the server confirms.
    pending: Option<(PeerId, AttachBot, String, Vec<AttachPeer>)>,
}

fn parse_choose(raw: &str) -> Vec<AttachPeer> {
    let mut out = Vec::new();
    for tok in raw.replace("%20", "+").split(['+', ',', ' ']) {
        let p = match tok.trim().to_ascii_lowercase().as_str() {
            "users" => Some(AttachPeer::User),
            "bots" => Some(AttachPeer::Bot),
            "groups" => Some(AttachPeer::Group),
            "channels" => Some(AttachPeer::Channel),
            _ => None,
        };
        if let Some(p) = p
            && !out.contains(&p)
        {
            out.push(p);
        }
    }
    out
}

/// Parsed `t.me/<bot>?startattach[=<param>][&choose=…]`.
pub(super) fn tme_start_attach(url: &str) -> Option<StartAttach> {
    let rest = url.trim_start_matches("https://").trim_start_matches("http://");
    let rest = rest.strip_prefix("t.me/").or_else(|| rest.strip_prefix("telegram.me/"))?;
    let (bot, query) = rest.split_once('?')?;
    let bot = bot.trim_end_matches('/');
    let mut param = None;
    let mut choose = Vec::new();
    for kv in query.split('&') {
        match kv.split_once('=') {
            Some(("startattach", v)) => param = Some(v.to_owned()),
            Some(("choose", v)) => choose = parse_choose(v),
            None if kv == "startattach" => param = Some(String::new()),
            _ => {}
        }
    }
    let param = param?;
    // The same limits as for `start`: up to 64 characters of A–Z, a–z, 0–9, _ and -.
    let ok = bot.len() >= 4 && bot.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && param.len() <= 64 && param.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    ok.then(|| StartAttach { bot: bot.to_owned(), param, choose })
}

/// Whether the bot works in this chat.
fn allows(bot: &AttachBot, peer: PeerId, kind: ChatKind) -> bool {
    bot.peer_types.iter().any(|t| match t {
        AttachPeer::SameBot => peer == bot.bot,
        AttachPeer::Bot => matches!(kind, ChatKind::Bot) && peer != bot.bot,
        // Saved Messages is a private chat with ourselves.
        AttachPeer::User => matches!(kind, ChatKind::User | ChatKind::Saved),
        AttachPeer::Group => matches!(kind, ChatKind::Group),
        AttachPeer::Channel => matches!(kind, ChatKind::Channel),
    })
}

impl App {
    /// The list is loaded once a chat is open; later loads only send the hash.
    pub(super) fn attach_bots_load(&mut self) {
        if !self.attach.requested {
            self.attach.requested = true;
            self.send(Cmd::LoadAttachBots { hash: self.attach.hash });
        }
    }

    /// For the demo: the menu as it is now.
    pub fn demo_attach_bots(&self) -> Vec<AttachBot> {
        self.attach.bots.clone()
    }

    pub(super) fn attach_bots_event(&mut self, ev: Ev) {
        match ev {
            Ev::AttachBots { hash, bots } => {
                self.attach.hash = hash;
                self.attach.bots = bots;
            }
            Ev::AttachBotsChanged => {
                self.attach.requested = false;
                self.attach_bots_load();
            }
            Ev::AttachBotFound { peer, bot, start_param, choose } => {
                if bot.inactive {
                    let write = bot.write_access;
                    self.attach.ask = Some(AttachAsk::Add { peer, bot, start_param, choose, write });
                } else if !choose.is_empty() {
                    self.attach.ask = Some(AttachAsk::Choose { bot, start_param, allowed: choose, filter: String::new() });
                } else {
                    self.open_attach_bot(peer, &bot, start_param);
                }
            }
            Ev::AttachBotToggled { bot, enabled } => {
                let pending = self.attach.pending.take_if(|(_, b, _, _)| b.bot == bot);
                match pending {
                    Some((_, b, start_param, choose)) if enabled && !choose.is_empty() => {
                        self.attach.ask = Some(AttachAsk::Choose { bot: b, start_param, allowed: choose, filter: String::new() });
                    }
                    Some((peer, b, start_param, _)) if enabled => self.open_attach_bot(peer, &b, start_param),
                    _ if !enabled => self.toast = Some((l!("Бота прибрано з меню вкладень", "Bot removed from the attachment menu").into(), 0.0, false)),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    /// The link's chat if the bot works there, otherwise the bot's own chat.
    fn open_attach_bot(&mut self, peer: PeerId, bot: &AttachBot, start_param: String) {
        let kind_of = |p: PeerId| self.chats.iter().find(|c| c.id == p).map(|c| c.kind);
        let target = [peer, bot.bot].into_iter().find(|p| allows(bot, *p, kind_of(*p).unwrap_or(ChatKind::Bot)));
        match target {
            Some(p) => self.open_web_app(p, bot.bot, WebAppKind::Attach { start_param }, String::new()),
            None => {
                let bot = &bot.name;
                self.toast = Some((lf!("{bot} не працює в цьому чаті", "{bot} doesn't work in this chat"), 0.0, true));
            }
        }
    }

    /// Bots listed in the side / new-chat menu.
    pub(super) fn side_menu_bots(&self) -> Vec<AttachBot> {
        self.attach.bots.iter().filter(|b| b.in_side_menu && !b.inactive).cloned().collect()
    }

    /// Asks to remove a bot from the attachment / side menu.
    pub(super) fn ask_remove_attach_bot(&mut self, bot: AttachBot) {
        self.attach.ask = Some(AttachAsk::Remove(bot));
    }

    /// The bot's own SVG icon (tinted with `ink()`), falling back to its avatar.
    pub(super) fn bot_menu_icon(&self, b: &AttachBot) -> egui::Atom<'static> {
        if let Some(svg) = self.textures.get(&ImgKey::AttachIcon(b.bot)).cloned() {
            return egui::Atom::paint(egui::Vec2::splat(18.0), move |ui, args| {
                ui.painter().image(svg.id(), args.rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), ink());
            });
        }
        let tex = self.textures.get(&ImgKey::Avatar(b.bot)).cloned();
        let (name, seed) = (b.name.clone(), b.bot.bare_id_unchecked());
        egui::Atom::paint(egui::Vec2::splat(18.0), move |ui, args| glass::avatar(ui.painter(), args.rect.center(), 9.0, &name, seed, None, tex.as_ref()))
    }

    /// Bots of the 📎 right-click menu for this chat: a click opens, a right-click asks to remove.
    pub(super) fn attach_menu_items(&mut self, ui: &mut Ui, peer: PeerId) {
        let Some(kind) = self.chats.iter().find(|c| c.id == peer).map(|c| c.kind) else { return };
        let bots: Vec<AttachBot> = self.attach.bots.iter().filter(|b| b.in_menu && !b.inactive && allows(b, peer, kind)).cloned().collect();
        if bots.is_empty() {
            return;
        }
        ui.separator();
        for b in bots {
            let icon = self.bot_menu_icon(&b);
            let r = ui.add(egui::Button::new((icon, b.name.as_str()))).on_hover_text(l!("Правий клік — прибрати з меню", "Right-click to remove from the menu"));
            if r.secondary_clicked() {
                self.attach.ask = Some(AttachAsk::Remove(b));
                ui.close();
            } else if r.clicked() {
                self.open_web_app(peer, b.bot, WebAppKind::Attach { start_param: String::new() }, String::new());
            }
        }
    }

    /// The add / remove confirmation and the `startattach&choose=` chat picker.
    pub(super) fn attach_ask_view(&mut self, ui: &mut Ui) {
        if matches!(self.attach.ask, Some(AttachAsk::Choose { .. })) {
            self.attach_choose_view(ui);
            return;
        }
        let Some(ask) = &mut self.attach.ask else { return };
        let answer = match ask {
            AttachAsk::Add { bot: b, write, .. } => {
                let bot = &b.name;
                let title = lf!("Додати {bot} до меню вкладень?", "Add {bot} to the attachment menu?");
                let body = l!("Бот з'явиться в меню скріпки і зможе відкривати свій міні-застосунок у ваших чатах.", "The bot will appear in the 📎 menu and can open its mini app in your chats.");
                let label = lf!("Дозволити {bot} надсилати мені повідомлення", "Allow {bot} to send me messages");
                let check = b.write_access.then_some((label.as_str(), write));
                confirm::ask_box(ui, "attach-add", &title, body, check, &[l!("Скасувати", "Cancel"), l!("Додати", "Add")])
            }
            AttachAsk::Remove(b) => {
                let bot = &b.name;
                let title = lf!("Прибрати {bot} з меню вкладень?", "Remove {bot} from the attachment menu?");
                let body = l!("Його можна буде додати знову за посиланням від бота.", "It can be added again from the bot's link.");
                confirm::ask_box(ui, "attach-remove", &title, body, None, &[l!("Скасувати", "Cancel"), l!("Прибрати", "Remove")])
            }
            AttachAsk::Choose { .. } => return,
        };
        let Some(i) = answer else { return };
        match self.attach.ask.take() {
            Some(AttachAsk::Add { peer, bot, start_param, choose, write }) if i == 1 => {
                self.send(Cmd::ToggleAttachBot { bot: bot.bot, enabled: true, write_allowed: bot.write_access && write });
                self.attach.pending = Some((peer, bot, start_param, choose));
            }
            Some(AttachAsk::Remove(bot)) if i == 1 => self.send(Cmd::ToggleAttachBot { bot: bot.bot, enabled: false, write_allowed: false }),
            _ => {}
        }
    }

    /// Chat picker modal for `t.me/<bot>?startattach&choose=…`.
    fn attach_choose_view(&mut self, ui: &mut Ui) {
        let Some(AttachAsk::Choose { bot, start_param, allowed, filter }) = &mut self.attach.ask else { return };
        let bot_name = bot.name.clone();
        let bot_clone = bot.clone();
        let param_clone = start_param.clone();
        let allowed_clone = allowed.clone();
        let inner = super::polls::modal(ui, "attach-choose", 380.0, 420.0);
        let title = lf!("Обрати чат для {bot_name}", "Choose a chat for {bot_name}");
        ui.painter().text(inner.left_top(), Align2::LEFT_TOP, title, FontId::proportional(16.5), ink());
        let search_r = Rect::from_min_size(pos2(inner.left(), inner.top() + 34.0), vec2(inner.width(), 36.0));
        glass::search_field(ui, search_r, filter, l!("Пошук чату", "Search chats"));
        let q = filter.trim().to_lowercase();
        let list_r = Rect::from_min_max(pos2(inner.left(), search_r.bottom() + 8.0), pos2(inner.right(), inner.bottom() - 46.0));
        let mut child = ui.new_child(UiBuilder::new().max_rect(list_r));
        child.set_clip_rect(list_r);
        let mut picked = None;
        egui::ScrollArea::vertical().id_salt("attach-choose-list").auto_shrink(false).show(&mut child, |ui| {
            let matching: Vec<&ChatInfo> = self
                .chats
                .iter()
                .filter(|c| {
                    let kind_ok = allowed_clone.iter().any(|a| match a {
                        AttachPeer::User => matches!(c.kind, ChatKind::User | ChatKind::Saved),
                        AttachPeer::Bot => matches!(c.kind, ChatKind::Bot),
                        AttachPeer::Group => matches!(c.kind, ChatKind::Group),
                        AttachPeer::Channel => matches!(c.kind, ChatKind::Channel),
                        AttachPeer::SameBot => c.id == bot_clone.bot,
                    });
                    kind_ok && allows(&bot_clone, c.id, c.kind) && (q.is_empty() || c.title.to_lowercase().contains(&q))
                })
                .collect();
            if matching.is_empty() {
                ui.label(egui::RichText::new(l!("Немає відповідних чатів", "No matching chats")).color(ink_dim()).size(13.0));
                return;
            }
            for c in matching {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(r, 12.0, glass::veil(16));
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                glass::avatar(ui.painter(), pos2(r.left() + 24.0, r.center().y), 16.0, &c.title, c.id.bot_api_dialog_id_unchecked(), kind_icon(c.kind), self.textures.get(&ImgKey::Avatar(c.id)));
                ui.painter().galley(pos2(r.left() + 48.0, r.center().y - 9.0), elided(ui, &c.title, 14.0, ink(), r.width() - 56.0), ink());
                if resp.clicked() {
                    picked = Some(c.id);
                }
            }
        });
        let cancel_r = Rect::from_min_size(pos2(inner.left(), inner.bottom() - 36.0), vec2(inner.width(), 36.0));
        let esc = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        if glass::button(ui, cancel_r, "attach-choose-cancel", l!("Скасувати", "Cancel"), false, true).clicked() || esc {
            self.attach.ask = None;
        } else if let Some(target) = picked {
            self.attach.ask = None;
            self.open_web_app(target, bot_clone.bot, WebAppKind::Attach { start_param: param_clone }, String::new());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{AttachPeer, StartAttach, tme_start_attach};

    #[test]
    fn start_attach_links() {
        assert_eq!(tme_start_attach("https://t.me/SomeBot?startattach"), Some(StartAttach { bot: "SomeBot".into(), param: String::new(), choose: vec![] }));
        assert_eq!(
            tme_start_attach("t.me/some_bot?startattach=ref-1&choose=users+groups"),
            Some(StartAttach { bot: "some_bot".into(), param: "ref-1".into(), choose: vec![AttachPeer::User, AttachPeer::Group] })
        );
        assert_eq!(
            tme_start_attach("https://t.me/some_bot?startattach&choose=channels,bots,unknown"),
            Some(StartAttach { bot: "some_bot".into(), param: String::new(), choose: vec![AttachPeer::Channel, AttachPeer::Bot] })
        );
        assert_eq!(tme_start_attach("t.me/SomeBot?start=x"), None);
        assert_eq!(tme_start_attach("t.me/SomeBot?startapp"), None);
        assert_eq!(tme_start_attach("t.me/SomeBot?startattach=bad%20param"), None);
        assert_eq!(tme_start_attach("t.me/SomeBot"), None);
    }
}
