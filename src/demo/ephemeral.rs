//! A demo group bot that answers commands in "Rust Team" so that only we see the reply,
//! plus a demo guest AI bot (`@ai_assistant`) available in groups and private chats.

use super::*;
use crate::backend::{ButtonStyle, EphemeralMsg, IvBlock, IvPage, IvText, ephemeral_photo_key};

/// "Rust Team": commands sent there get an ephemeral answer.
pub(super) const GROUP: i64 = 2;
/// Demo guest AI bot (`bot_guestchat`).
pub(super) const AI_BOT: i64 = 36;

pub(super) fn guest_bots() -> Vec<Mentionable> {
    vec![Mentionable { id: PeerId::user_unchecked(AI_BOT), name: "AI Assistant".into(), username: "ai_assistant".into(), bot: true, guest_ai: true }]
}

pub(super) fn search_guest_bots(query: &str) -> Vec<Mentionable> {
    let q = query.trim().to_lowercase();
    guest_bots()
        .into_iter()
        .filter(|b| b.name.to_lowercase().contains(&q) || b.username.to_lowercase().contains(&q))
        .collect()
}

pub(super) fn answer(app: &mut App, peer: PeerId, text: &str) {
    let id = 1 + rand_ish().rem_euclid(1000);
    let reply = format!("Only you can see this reply to {text}.");
    let (plain, ents) = format::parse(&reply);
    let b = |t: &str, data: &[u8]| Button { text: t.into(), action: ButtonAction::Callback(data.to_vec()), style: ButtonStyle::Plain, icon: None };
    app.push_event(Ev::Image { key: ephemeral_photo_key(peer, id), image: super::media::story_picture(id) });
    let rich_page = IvPage {
        url: String::new(),
        blocks: vec![
            IvBlock::Header(IvText::plain("Quick Summary")),
            IvBlock::Paragraph(IvText::plain("Be kind, stay on topic, and check pinned release notes.")),
        ],
        views: None,
        rtl: false,
        part: false,
    };
    app.push_event(Ev::Ephemeral(EphemeralMsg {
        peer,
        id,
        from: "Rust Team Bot".into(),
        welcome: false,
        spans: format::from_entities(&plain, &ents, 0),
        text: plain,
        buttons: vec![vec![b("I agree", b"agree"), b("Show the release notes", b"notes")]],
        media: None,
        photo: true,
        file: None,
        webpage: None,
        rich_page: Some(rich_page),
        noforwards: false,
        reply_to: None,
    }));
}

pub(super) fn reply_answer(app: &mut App, peer: PeerId, reply_to: i32, text: &str) {
    let id = 2000 + rand_ish().rem_euclid(1000);
    let body = format!("Follow-up (only you see this): got \"{text}\".");
    app.push_event(Ev::Ephemeral(EphemeralMsg {
        peer,
        id,
        from: "AI Assistant".into(),
        welcome: false,
        spans: Vec::new(),
        text: body,
        buttons: Vec::new(),
        media: None,
        photo: false,
        file: None,
        webpage: None,
        rich_page: None,
        noforwards: false,
        reply_to: Some(reply_to),
    }));
}

pub(super) fn guest_reply(app: &mut App, peer: PeerId, query: &str) {
    let m = Msg {
        out: false,
        sender: "AI Assistant".into(),
        guest_via: Some("AI Assistant".into()),
        id: 21_000 + rand_ish(),
        ..outgoing(peer, format!("AI summary for: {}", query.replace("@ai_assistant", "").trim()), None)
    };
    app.push_event(Ev::NewMsg(m));
    reply_answer(app, peer, 0, query);
}

pub(super) fn welcome(app: &mut App, peer: PeerId) {
    if peer != PeerId::user_unchecked(GROUP) {
        return;
    }
    let text = "Welcome to **Rust Team**! Read the pinned notes or tap below to introduce yourself.";
    let (plain, ents) = format::parse(text);
    let ok = Button {
        text: "Say hi".into(),
        action: ButtonAction::Callback(b"agree".to_vec()),
        style: ButtonStyle::Success,
        icon: Some(9003),
    };
    let notes = Button {
        text: "Release notes".into(),
        action: ButtonAction::Callback(b"notes".to_vec()),
        style: ButtonStyle::Plain,
        icon: None,
    };
    app.push_event(Ev::Image { key: ephemeral_photo_key(peer, 500), image: super::media::story_picture(4) });
    app.push_event(Ev::WelcomeMessages {
        peer,
        msgs: vec![
            EphemeralMsg {
                peer,
                id: 500,
                from: "Rust Team Bot".into(),
                welcome: true,
                spans: format::from_entities(&plain, &ents, 0),
                text: plain,
                buttons: vec![vec![ok, notes]],
                media: None,
                photo: true,
                file: None,
                webpage: None,
                rich_page: None,
                noforwards: false,
                reply_to: None,
            },
            EphemeralMsg {
                peer,
                id: 501,
                from: "Rust Team Bot".into(),
                welcome: true,
                spans: Vec::new(),
                text: "Tip: mention @ai_assistant anytime for a quick summary.".into(),
                buttons: Vec::new(),
                media: None,
                photo: false,
                file: None,
                webpage: None,
                rich_page: None,
                noforwards: false,
                reply_to: None,
            },
        ],
    });
}

pub(super) fn forward(app: &mut App, from: PeerId, id: i32, to: PeerId) {
    let Some(m) = app.find_ephemeral(from, id) else { return };
    let text = if m.text.is_empty() { m.snippet() } else { m.text.clone() };
    let from_name = if m.from.is_empty() { "Bot".to_owned() } else { m.from };
    let copy = Msg { text, spans: m.spans, forwarded: Some(from_name), ..outgoing(to, String::new(), None) };
    app.push_event(Ev::NewMsg(copy));
    let title = app.demo_history().find(|(p, _, _)| *p == to).map(|(_, (t, _), _)| t.to_owned()).unwrap_or_default();
    app.push_event(Ev::Notice(lf!("Переслано → {title}", "Forwarded → {title}")));
}

pub(super) fn press(app: &mut App, peer: PeerId, id: i32, data: Vec<u8>) {
    let text = if data == b"agree" { "Thanks! Welcome to the team 🦀" } else { "Release 0.8 ships on Friday" };
    app.push_event(Ev::BotAnswer { text: text.into(), alert: false });
    if data == b"agree" {
        app.push_event(Ev::EphemeralGone { peer, ids: vec![id] });
    }
}
