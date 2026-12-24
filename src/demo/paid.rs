//! Demo paid messages: Andriy pays us per message (the bar and "Remove fee"), Olena writes for free,
//! the free-message links, Maria's link that makes writing to her free, and Rust Team's price.

use super::*;
use crate::backend::{BusinessBotBar, ExportedLink, FreeLink, FreeTarget, PaidCmd, PaidEv, PaidPrice};

/// Andriy, who pays us; Maria, who charges us and sends her link for free messages.
const PAYER: i64 = 5;
const MARIA: i64 = 8;
const PAYER_STARS: i64 = 15;
/// Maria's link, as the server would export it.
pub(super) const MARIA_LINK: &str = "https://t.me/maria_shevchenko_demo?free=Mf3kQ9xZ";

thread_local! {
    /// People writing to us for free, by id.
    static EXEMPT: std::cell::RefCell<Vec<i64>> = std::cell::RefCell::new(vec![1]);
    /// How many times the links were revoked: each gives a new token.
    static REVOKED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// Rust Team's price per message, as last saved.
    static GROUP_STARS: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
    /// Demo business bot pause state in Maria's chat.
    static BIZ_PAUSED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn exempt_list() -> Vec<ChatInfo> {
    let names = [(1, "Olena Koval"), (5, "Andriy"), (8, "Maria Shevchenko")];
    EXEMPT.with_borrow(|e| e.iter().filter_map(|id| names.iter().find(|(i, _)| i == id)).map(|(id, name)| person(*id, name, "", Presence::None)).collect())
}

/// The price in Rust Team's Edit box (we own it, so we may change it).
pub(super) fn group_price(id: i64) -> Option<PaidPrice> {
    (id == 2).then(|| PaidPrice { stars: GROUP_STARS.get(), direct: None })
}

/// Maria's link; the service message comes once it is used.
pub(super) fn add(chat: i64, peer: PeerId, msgs: &mut Vec<Msg>) {
    if chat != MARIA {
        return;
    }
    let (text, ents) = format::parse(&format!("So you don't pay for every message: [{MARIA_LINK}]({MARIA_LINK})"));
    msgs.push(Msg { id: 60, sender: "Maria".into(), time: "12:40".into(), spans: format::from_entities(&text, &ents, 0), text, ..Msg::placeholder(peer) });
}

pub(super) fn handle(app: &mut App, cmd: PaidCmd) {
    let ev = |e: PaidEv| Ev::Paid(e);
    match cmd {
        PaidCmd::LoadCharge(peer) => {
            let pays = peer == PeerId::user_unchecked(PAYER) && !EXEMPT.with_borrow(|e| e.contains(&PAYER));
            app.push_event(ev(PaidEv::Charge { peer, stars: pays.then_some(PAYER_STARS) }));
            let bot = (peer == PeerId::user_unchecked(MARIA)).then(|| BusinessBotBar {
                bot_name: "SupportBot".into(),
                paused: BIZ_PAUSED.get(),
                manage_url: "https://t.me/weather_demo_bot".into(),
            });
            app.push_event(ev(PaidEv::BusinessBot { peer, bot }));
        }
        PaidCmd::ToggleBusinessBotPaused { peer, paused } => {
            BIZ_PAUSED.set(paused);
            app.push_event(ev(PaidEv::BusinessBotPaused { peer, paused }));
        }
        PaidCmd::LoadRevenue(peer) => app.push_event(ev(PaidEv::Revenue { peer, stars: 45 })),
        PaidCmd::SetExempt { peer, exempt, .. } => {
            let id = peer.bare_id_unchecked();
            EXEMPT.with_borrow_mut(|e| {
                e.retain(|x| *x != id);
                if exempt {
                    e.push(id);
                }
            });
            let stars = (!exempt && id == PAYER).then_some(PAYER_STARS);
            app.push_event(ev(PaidEv::Charge { peer, stars }));
            app.push_event(ev(PaidEv::Exempt(exempt_list())));
        }
        PaidCmd::LoadExempt => app.push_event(ev(PaidEv::Exempt(exempt_list()))),
        PaidCmd::ExportLink { revoke, temporary } => {
            if revoke {
                REVOKED.set(REVOKED.get() + 1);
            }
            let n = REVOKED.get();
            let expires = temporary.then(|| jiff::Timestamp::now().as_second() as i32 + 86_400);
            let url = format!("https://t.me/glassgram_demo?free={}{n}", if temporary { "Tmp7Qx" } else { "Gl4ssK2" });
            app.push_event(ev(PaidEv::Link(ExportedLink { url, expires })));
        }
        PaidCmd::OpenLink(FreeLink { target, .. }) => {
            let peer = PeerId::user_unchecked(MARIA);
            if target == FreeTarget::Username("maria_shevchenko_demo".into()) {
                app.push_event(ev(PaidEv::LinkUsed { peer, name: "Maria Shevchenko".into(), error: None }));
                app.push_event(Ev::ChatFound(person(MARIA, "Maria Shevchenko", "", Presence::Recently)));
                let text = l!("Ви скористалися посиланням для безкоштовних повідомлень", "You used a link for free messages").into();
                app.push_event(Ev::NewMsg(Msg { id: 62, out: true, time: "12:42".into(), text, ..Msg::placeholder(peer) }));
            } else {
                let error = Some(l!("Посилання для безкоштовних повідомлень недійсне або застаріло.", "This link for free messages is invalid or has expired.").into());
                app.push_event(ev(PaidEv::LinkUsed { peer, name: String::new(), error }));
            }
        }
        PaidCmd::SetGroupPrice { price, .. } => {
            GROUP_STARS.set(price.stars);
            app.push_event(Ev::Notice(l!("Зміни збережено", "Changes saved").into()));
        }
    }
}
