//! Premium gift codes, as in Telegram Desktop: `t.me/giftcode/<slug>` shows who gave the code
//! (`payments.checkGiftCode`) and "Use link" activates it (`payments.applyGiftCode`); the
//! `messageActionGiftCode` service message is drawn as a card. Buying and giving codes isn't here.

use grammers_client::message::Message;
use grammers_client::tl;
use serde::{Deserialize, Serialize};

use super::{CardKind, Cmd, Ev, WebPageInfo, Worker};
use crate::i18n::{l, lf, lp};

/// What `payments.checkGiftCode` says about a code.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GiftCodeInfo {
    /// The channel that ran the giveaway, or the person who gave the code.
    pub from: Option<String>,
    pub via_giveaway: bool,
    /// The recipient's name when we know them.
    pub to: Option<String>,
    pub days: i32,
    /// When the code was made.
    pub date: i64,
    /// When somebody used it; `None` — still free.
    pub used: Option<i64>,
}

/// "Telegram Premium for 3 months", as the card and the box title it.
pub fn premium_for(days: i32) -> String {
    let n = ((days + 15) / 30).max(1);
    if n >= 12 && n % 12 == 0 {
        let y = n / 12;
        return lp!(y, ["Telegram Premium на {n} рік", "Telegram Premium на {n} роки", "Telegram Premium на {n} років"], ["Telegram Premium for {n} year", "Telegram Premium for {n} years"]);
    }
    lp!(n, ["Telegram Premium на {n} місяць", "Telegram Premium на {n} місяці", "Telegram Premium на {n} місяців"], ["Telegram Premium for {n} month", "Telegram Premium for {n} months"])
}

/// The code's slug is in `url`; a click opens the box.
pub(super) fn card(m: &Message) -> Option<WebPageInfo> {
    let tl::enums::Message::Service(x) = &m.raw else { return None };
    let tl::enums::MessageAction::GiftCode(g) = &x.action else { return None };
    let mut lines = Vec::new();
    if g.unclaimed {
        lines.push(l!("Приз розіграшу, який не отримано", "An unclaimed giveaway prize").to_owned());
    } else if g.via_giveaway {
        lines.push(l!("Ви виграли розіграш", "You won a giveaway").to_owned());
    } else if x.out {
        lines.push(l!("Ви подарували Telegram Premium", "You gave Telegram Premium").to_owned());
    } else {
        lines.push(l!("Вам подарували Telegram Premium", "You were given Telegram Premium").to_owned());
    }
    if let Some(tl::enums::TextWithEntities::Entities(t)) = &g.message {
        if !t.text.is_empty() {
            lines.push(t.text.clone());
        }
    }
    Some(WebPageInfo { id: x.id as i64, url: g.slug.clone(), site: l!("Подарунковий код", "Gift code").to_owned(), title: premium_for(g.days), description: lines.join("\n"), photo: false, iv: false, card: CardKind::GiftCode })
}

/// Chat list preview and reply text of the service message.
pub(super) fn action_text(m: &Message) -> Option<String> {
    let tl::enums::MessageAction::GiftCode(g) = m.action()? else { return None };
    Some(format!("🎁 {}", premium_for(g.days)))
}

fn chat_title(c: &tl::enums::Chat) -> Option<String> {
    match c {
        tl::enums::Chat::Chat(c) => Some(c.title.clone()),
        tl::enums::Chat::Channel(c) => Some(c.title.clone()),
        _ => None,
    }
}

fn user_title(u: &tl::enums::User) -> Option<String> {
    match u {
        tl::enums::User::User(u) => Some([u.first_name.as_deref(), u.last_name.as_deref()].into_iter().flatten().collect::<Vec<_>>().join(" ")),
        _ => None,
    }
}

fn info(c: tl::types::payments::CheckedGiftCode) -> GiftCodeInfo {
    let from = c.from_id.as_ref().and_then(|p| match p {
        tl::enums::Peer::Channel(x) => c.chats.iter().find(|ch| ch.id() == x.channel_id).and_then(chat_title),
        tl::enums::Peer::Chat(x) => c.chats.iter().find(|ch| ch.id() == x.chat_id).and_then(chat_title),
        tl::enums::Peer::User(x) => c.users.iter().find(|u| u.id() == x.user_id).and_then(user_title),
    });
    let to = c.to_id.and_then(|id| c.users.iter().find(|u| u.id() == id)).and_then(user_title);
    GiftCodeInfo { from, via_giveaway: c.via_giveaway, to, days: c.days, date: c.date as i64, used: c.used_date.map(|d| d as i64) }
}

/// The server's refusals in words; everything else keeps its text.
fn explain(e: &str) -> String {
    if e.contains("GIFTCODE_NOT_ALLOWED") || e.contains("GIFTCODE_INVALID") {
        l!("Цього коду не існує або він недійсний.", "This code doesn't exist or is not valid.").to_owned()
    } else if e.contains("PREMIUM_SUB_ACTIVE_UNTIL") {
        l!("У вас уже є активна підписка Premium. Код можна використати, коли вона закінчиться.", "You already have an active Premium subscription. You can use the code once it ends.").to_owned()
    } else if e.contains("GIFTCODE_USED") {
        l!("Цей код уже використано.", "This code has already been used.").to_owned()
    } else {
        lf!("Подарунковий код: {e}", "Gift code: {e}")
    }
}

impl Worker {
    pub(super) async fn giftcodes_cmd(&mut self, cmd: Cmd) -> Result<(), String> {
        let client = self.client()?;
        let out = self.out.clone();
        match cmd {
            Cmd::GiftCodeCheck(slug) => {
                tokio::spawn(async move {
                    let result = match client.invoke(&tl::functions::payments::CheckGiftCode { slug: slug.clone() }).await {
                        Ok(tl::enums::payments::CheckedGiftCode::Code(c)) => Ok(info(c)),
                        Err(e) => Err(explain(&e.to_string())),
                    };
                    out.send(Ev::GiftCode { slug, result });
                });
            }
            // Only ever sent from the box's button: it spends the code and starts Premium.
            Cmd::GiftCodeApply(slug) => {
                tokio::spawn(async move {
                    let result = client.invoke(&tl::functions::payments::ApplyGiftCode { slug: slug.clone() }).await.map(|_| ()).map_err(|e| explain(&e.to_string()));
                    out.send(Ev::GiftCodeApplied { slug, result });
                });
            }
            _ => {}
        }
        Ok(())
    }
}
