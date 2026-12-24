//! Paid messages beyond our own price (that one is in `privacy.rs`): people we let write for free
//! (`account.toggleNoPaidMessagesException`, `privacyKeyNoPaidMessages`), the link for free messages
//! (`contacts.exportNoPaidMessagesToken` / `importNoPaidMessagesToken`), a group's or channel's price
//! (`channels.updatePaidMessagesPrice`) and the service messages about them. Nothing here pays Stars.

use grammers_client::message::Message;
use grammers_client::peer::{Peer, User};
use grammers_client::session::types::PeerId;
use grammers_client::tl;

use super::{ChatInfo, Cmd, Ev, Worker, found_chat};
use crate::i18n::{l, lf, lp};

#[derive(Debug)]
pub enum PaidCmd {
    /// Whether this user pays us per message (`messages.getPeerSettings`) → `PaidEv::Charge`.
    LoadCharge(PeerId),
    /// Stars this user has paid us so far (`account.getPaidMessagesRevenue`) → `PaidEv::Revenue`.
    LoadRevenue(PeerId),
    /// Let a user write to us for free, `refund` giving back what they paid; `exempt: false` charges them again.
    SetExempt { peer: PeerId, exempt: bool, refund: bool },
    /// People who write to us for free (`privacyKeyNoPaidMessages`) → `PaidEv::Exempt`.
    LoadExempt,
    /// The link for free messages; `revoke` replaces the old one → `PaidEv::Link`.
    ExportLink { revoke: bool, temporary: bool },
    /// A link for free messages was opened: find its owner, take the token, open the chat.
    OpenLink(FreeLink),
    /// A supergroup's price per message, or a channel's direct messages and their price.
    SetGroupPrice { peer: PeerId, price: PaidPrice },
    /// Pause or resume a connected business bot in this chat (`account.toggleConnectedBotPaused`).
    ToggleBusinessBotPaused { peer: PeerId, paused: bool },
}

/// Connected business bot bar shown under a private chat's header (`peerSettings.business_bot_*`).
#[derive(Debug, Clone, PartialEq)]
pub struct BusinessBotBar {
    pub bot_name: String,
    pub paused: bool,
    pub manage_url: String,
}

#[derive(Debug, Clone)]
pub enum PaidEv {
    /// `None` — this person writes to us for free.
    Charge { peer: PeerId, stars: Option<i64> },
    /// Business bot status read from the same `messages.getPeerSettings` answer.
    BusinessBot { peer: PeerId, bot: Option<BusinessBotBar> },
    BusinessBotPaused { peer: PeerId, paused: bool },
    Revenue { peer: PeerId, stars: i64 },
    Exempt(Vec<ChatInfo>),
    Link(ExportedLink),
    /// A link for free messages was used: whose, and the server's verdict (`None` — it worked).
    LinkUsed { peer: PeerId, name: String, error: Option<String> },
}

/// The link others use to write to us without paying.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportedLink {
    pub url: String,
    /// Unix time a temporary link stops working.
    pub expires: Option<i32>,
}

/// A group's price per message (supergroups), or a channel's direct messages; only when we may change it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PaidPrice {
    /// 0 — free.
    pub stars: i64,
    /// Channels only: direct messages to the channel are on.
    pub direct: Option<bool>,
}

/// Who a free-message link belongs to, as in the link itself.
#[derive(Debug, Clone, PartialEq)]
pub enum FreeTarget {
    Username(String),
    Phone(String),
    /// A `t.me/contact/<token>` link.
    Contact(String),
}

/// `t.me/<username>?free=<token>`, `t.me/+<phone>?free=…` or `t.me/contact/<token>?free=…`.
#[derive(Debug, Clone, PartialEq)]
pub struct FreeLink {
    pub target: FreeTarget,
    pub token: String,
}

/// Up to `max` characters of A–Z, a–z, 0–9, `_` and `-`: what tokens are made of.
fn token_ok(s: &str, max: usize) -> bool {
    !s.is_empty() && s.len() <= max && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// A link for free messages, parsed strictly: anything unexpected is not one.
pub fn free_link(url: &str) -> Option<FreeLink> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")).unwrap_or(url);
    let rest = rest.strip_prefix("www.").unwrap_or(rest);
    let rest = ["t.me/", "telegram.me/", "telegram.dog/"].iter().find_map(|h| rest.strip_prefix(h))?;
    let rest = rest.split('#').next().unwrap_or_default();
    let (path, query) = rest.split_once('?')?;
    let token = query.split('&').find_map(|kv| kv.strip_prefix("free="))?;
    if !token_ok(token, 128) {
        return None;
    }
    let path = path.trim_end_matches('/');
    let target = if let Some(phone) = path.strip_prefix('+') {
        (phone.len() >= 5 && phone.len() <= 15 && phone.chars().all(|c| c.is_ascii_digit())).then(|| FreeTarget::Phone(phone.to_owned()))?
    } else if let Some(contact) = path.strip_prefix("contact/") {
        token_ok(contact, 64).then(|| FreeTarget::Contact(contact.to_owned()))?
    } else {
        let ok = path.len() >= 4 && path.len() <= 32 && path.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        ok.then(|| FreeTarget::Username(path.to_owned()))?
    };
    Some(FreeLink { target, token: token.to_owned() })
}

/// Text of the service messages about paid messages; other actions get `None`.
pub(super) fn action_text(m: &Message) -> Option<String> {
    use tl::enums::MessageAction as A;
    Some(match m.action()? {
        A::NoPaidMessagesTokenUsed if m.outgoing() => l!("Ви скористалися посиланням для безкоштовних повідомлень", "You used a link for free messages").to_owned(),
        A::NoPaidMessagesTokenUsed => l!("Вам написали за вашим посиланням для безкоштовних повідомлень", "Messaged you with your link for free messages").to_owned(),
        A::PaidMessagesPrice(p) if p.stars > 0 => {
            let n = p.stars;
            lp!(n, ["Повідомлення тут коштують {n} зірку", "Повідомлення тут коштують {n} зірки", "Повідомлення тут коштують {n} зірок"], ["Messages here now cost {n} Star", "Messages here now cost {n} Stars"])
        }
        A::PaidMessagesPrice(p) if p.broadcast_messages_allowed => l!("Особисті повідомлення каналу тепер безкоштовні", "Direct messages to the channel are free now").to_owned(),
        A::PaidMessagesPrice(_) => l!("Повідомлення тут тепер безкоштовні", "Messages here are free now").to_owned(),
        A::PaidMessagesRefunded(r) => {
            let stars = r.stars;
            if m.outgoing() { lf!("Ви повернули ⭐ {stars} за повідомлення", "You refunded ⭐ {stars} for messages") } else { lf!("Вам повернули ⭐ {stars} за повідомлення", "Refunded you ⭐ {stars} for messages") }
        }
        _ => return None,
    })
}

/// What we may set in a supergroup or channel: supergroups need the server's leave and the right to
/// change permissions (as Telegram Desktop), channels the right to change their info.
pub(super) fn price_of(full: &tl::types::ChannelFull, c: &tl::types::Channel, chats: &[tl::enums::Chat]) -> Option<PaidPrice> {
    let rights = |f: fn(&tl::types::ChatAdminRights) -> bool| c.creator || matches!(&c.admin_rights, Some(tl::enums::ChatAdminRights::Rights(a)) if f(a));
    if c.megagroup {
        let stars = c.send_paid_messages_stars.or(full.send_paid_messages_stars).unwrap_or(0);
        (full.paid_messages_available && rights(|a| a.ban_users)).then_some(PaidPrice { stars, direct: None })
    } else if c.broadcast && rights(|a| a.change_info) {
        // The price of direct messages lives on the channel's linked chat for them.
        let linked = c.linked_monoforum_id.and_then(|id| chats.iter().find(|x| x.id() == id)).and_then(|x| match x {
            tl::enums::Chat::Channel(m) => m.send_paid_messages_stars,
            _ => None,
        });
        let stars = linked.or(full.send_paid_messages_stars).unwrap_or(0);
        Some(PaidPrice { stars, direct: Some(c.broadcast_messages_allowed) })
    } else {
        None
    }
}

fn exported(raw: tl::enums::ExportedNoPaidMessagesToken) -> ExportedLink {
    let tl::enums::ExportedNoPaidMessagesToken::Token(t) = raw;
    ExportedLink { url: t.url, expires: t.expires }
}

impl Worker {
    pub(super) async fn paid_cmd(&mut self, cmd: PaidCmd) -> Result<(), String> {
        let client = self.client()?;
        match cmd {
            PaidCmd::LoadCharge(peer) => {
                let req = tl::functions::messages::GetPeerSettings { peer: self.peer_ref(peer)?.into() };
                let tl::enums::messages::PeerSettings::Settings(res) = client.invoke(&req).await.map_err(|e| lf!("Платні повідомлення: {e}", "Paid messages: {e}"))?;
                let tl::enums::PeerSettings::Settings(s) = res.settings;
                self.out.send(Ev::Paid(PaidEv::Charge { peer, stars: s.charge_paid_message_stars.filter(|n| *n > 0) }));
                let bot = s.business_bot_id.map(|bid| {
                    let bot_name = res
                        .users
                        .iter()
                        .find_map(|u| match u {
                            tl::enums::User::User(u) if u.id == bid => Some([u.first_name.as_deref(), u.last_name.as_deref()].into_iter().flatten().collect::<Vec<_>>().join(" ")),
                            _ => None,
                        })
                        .filter(|n| !n.is_empty())
                        .unwrap_or_else(|| l!("Бізнес-бот", "Business bot").to_owned());
                    BusinessBotBar {
                        bot_name,
                        paused: s.business_bot_paused,
                        manage_url: s.business_bot_manage_url.unwrap_or_default(),
                    }
                });
                self.out.send(Ev::Paid(PaidEv::BusinessBot { peer, bot }));
            }
            PaidCmd::ToggleBusinessBotPaused { peer, paused } => {
                let req = tl::functions::account::ToggleConnectedBotPaused { peer: self.peer_ref(peer)?.into(), paused };
                client.invoke(&req).await.map_err(|e| lf!("Бізнес-бот: {e}", "Business bot: {e}"))?;
                self.out.send(Ev::Paid(PaidEv::BusinessBotPaused { peer, paused }));
            }
            PaidCmd::LoadRevenue(peer) => {
                let req = tl::functions::account::GetPaidMessagesRevenue { parent_peer: None, user_id: self.peer_ref(peer)?.into() };
                let tl::enums::account::PaidMessagesRevenue::Revenue(r) = client.invoke(&req).await.map_err(|e| lf!("Платні повідомлення: {e}", "Paid messages: {e}"))?;
                self.out.send(Ev::Paid(PaidEv::Revenue { peer, stars: r.stars_amount }));
            }
            PaidCmd::SetExempt { peer, exempt, refund } => {
                let req = tl::functions::account::ToggleNoPaidMessagesException {
                    refund_charged: exempt && refund,
                    require_payment: !exempt,
                    parent_peer: None,
                    user_id: self.peer_ref(peer)?.into(),
                };
                client.invoke(&req).await.map_err(|e| lf!("Не вдалося змінити плату: {e}", "Could not change the fee: {e}"))?;
                if exempt {
                    self.out.send(Ev::Paid(PaidEv::Charge { peer, stars: None }));
                }
                self.load_exempt(&client).await?;
            }
            PaidCmd::LoadExempt => self.load_exempt(&client).await?,
            PaidCmd::ExportLink { revoke, temporary } => {
                let req = tl::functions::contacts::ExportNoPaidMessagesToken { revoke, temporary };
                let raw = client.invoke(&req).await.map_err(|e| lf!("Посилання не створено: {e}", "Link not created: {e}"))?;
                self.out.send(Ev::Paid(PaidEv::Link(exported(raw))));
            }
            PaidCmd::OpenLink(link) => self.open_free_link(&client, link).await?,
            PaidCmd::SetGroupPrice { peer, price } => {
                let req = tl::functions::channels::UpdatePaidMessagesPrice {
                    broadcast_messages_allowed: price.direct.unwrap_or(false),
                    channel: self.peer_ref(peer)?.into(),
                    send_paid_messages_stars: price.stars,
                };
                client.invoke(&req).await.map_err(|e| lf!("Ціну не змінено: {e}", "Price not changed: {e}"))?;
                self.out.send(Ev::Notice(l!("Зміни збережено", "Changes saved").into()));
                let _ = self.back.send(Cmd::LoadChatInfo(peer));
            }
        }
        Ok(())
    }

    async fn load_exempt(&self, client: &grammers_client::Client) -> Result<(), String> {
        let req = tl::functions::account::GetPrivacy { key: tl::enums::InputPrivacyKey::NoPaidMessages };
        let tl::enums::account::PrivacyRules::Rules(r) = client.invoke(&req).await.map_err(|e| lf!("Приватність: {e}", "Privacy: {e}"))?;
        let list = self.privacy_exceptions(&r).await.allow;
        self.out.send(Ev::Paid(PaidEv::Exempt(list)));
        Ok(())
    }

    /// The owner is found by the link's username, phone or contact token; the chat opens even if the
    /// token is refused, as in Telegram Desktop.
    async fn open_free_link(&self, client: &grammers_client::Client, link: FreeLink) -> Result<(), String> {
        let not_found = || l!("Посилання недійсне", "The link is invalid").to_owned();
        let peer = match &link.target {
            FreeTarget::Username(name) => self.resolve_peer(name).await?,
            FreeTarget::Phone(phone) => {
                let tl::enums::contacts::ResolvedPeer::Peer(r) =
                    client.invoke(&tl::functions::contacts::ResolvePhone { phone: phone.clone() }).await.map_err(|_| not_found())?;
                let id = PeerId::from(&r.peer);
                r.users.into_iter().map(|u| Peer::User(User::from_raw(client, u))).find(|p| p.id() == id).ok_or_else(not_found)?
            }
            FreeTarget::Contact(token) => {
                let u = client.invoke(&tl::functions::contacts::ImportContactToken { token: token.clone() }).await.map_err(|_| not_found())?;
                Peer::User(User::from_raw(client, u))
            }
        };
        if !self.remember(&peer).await {
            return Err(not_found());
        }
        let mut peer = peer;
        let person = matches!(&peer, Peer::User(u) if !u.is_bot() && !u.is_self());
        if person {
            let (id, name) = (peer.id(), super::peer_title(&peer));
            let req = tl::functions::contacts::ImportNoPaidMessagesToken { user_id: self.peer_ref(id)?.into(), token: link.token };
            let error = match client.invoke(&req).await {
                // The user comes back without the price for us.
                Ok(u) => {
                    peer = Peer::User(User::from_raw(client, u));
                    None
                }
                Err(e) if e.is("NO_PAID_MESSAGES_TOKEN_INVALID") => Some(l!("Посилання для безкоштовних повідомлень недійсне або застаріло.", "This link for free messages is invalid or has expired.").to_owned()),
                Err(e) => Some(e.to_string()),
            };
            self.out.send(Ev::Paid(PaidEv::LinkUsed { peer: id, name, error }));
        }
        self.out.send(Ev::ChatFound(found_chat(&peer, String::new())));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(target: FreeTarget, token: &str) -> Option<FreeLink> {
        Some(FreeLink { target, token: token.into() })
    }

    #[test]
    fn free_links() {
        assert_eq!(free_link("https://t.me/olena_koval?free=AbC-12_x"), link(FreeTarget::Username("olena_koval".into()), "AbC-12_x"));
        assert_eq!(free_link("t.me/+380500000001?free=tok"), link(FreeTarget::Phone("380500000001".into()), "tok"));
        assert_eq!(free_link("https://telegram.me/contact/Xy9_-z?x=1&free=tok#frag"), link(FreeTarget::Contact("Xy9_-z".into()), "tok"));
        assert_eq!(free_link("https://t.me/olena_koval"), None);
        assert_eq!(free_link("https://t.me/olena_koval?free="), None);
        assert_eq!(free_link("https://t.me/olena/5?free=tok"), None);
        assert_eq!(free_link("https://t.me/../x?free=tok"), None);
        assert_eq!(free_link("https://evil.example/t.me/olena_koval?free=tok"), None);
        assert_eq!(free_link("https://t.me/olena_koval?free=to%2Fk"), None);
        assert_eq!(free_link("https://t.me/+12?free=tok"), None);
    }
}
