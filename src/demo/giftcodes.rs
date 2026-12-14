//! A demo gift code card and a link to it in "Tech News"; the code is free until "Use link".

use super::*;
use crate::backend::GiftCodeInfo;

const CARD: i32 = 45;
const LINK: i32 = 46;
/// The slug of the demo code; any other one answers "doesn't exist".
const SLUG: &str = "DemoGift2026Premium";

thread_local! {
    /// Set once the demo code was used.
    static USED: std::cell::Cell<Option<i64>> = const { std::cell::Cell::new(None) };
}

pub(super) fn posts(base: impl Fn(i32, &str) -> Msg) -> [Msg; 2] {
    let card = WebPageInfo {
        id: CARD as i64,
        url: SLUG.into(),
        site: l!("Подарунковий код", "Gift code").into(),
        title: "Telegram Premium for 3 months".into(),
        description: l!("Ви виграли розіграш", "You won a giveaway").into(),
        photo: false,
        iv: false,
        card: CardKind::GiftCode,
    };
    let link = format!("https://t.me/giftcode/{SLUG}");
    let (text, ents) = format::parse(&format!("Your gift: [{link}]({link})"));
    [
        Msg { id: CARD, text: String::new(), webpage: Some(card), ..base(35, "Tech News") },
        Msg { id: LINK, spans: format::from_entities(&text, &ents, 0), text, ..base(36, "Tech News") },
    ]
}

pub(super) fn check(app: &mut App, slug: String) {
    let result = if slug == SLUG {
        Ok(GiftCodeInfo { from: Some("Tech News".into()), via_giveaway: true, to: None, days: 90, date: jiff::Timestamp::now().as_second() - 20 * 86_400, used: USED.get() })
    } else {
        Err(l!("Цього коду не існує або він недійсний.", "This code doesn't exist or is not valid.").to_owned())
    };
    app.push_event(Ev::GiftCode { slug, result });
}

pub(super) fn apply(app: &mut App, slug: String) {
    let result = if USED.get().is_some() {
        Err(l!("Цей код уже використано.", "This code has already been used.").to_owned())
    } else {
        USED.set(Some(jiff::Timestamp::now().as_second()));
        Ok(())
    };
    app.push_event(Ev::GiftCodeApplied { slug, result });
}
