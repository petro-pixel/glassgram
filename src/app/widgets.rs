//! HTML widgets in bot messages (Telegram Desktop 7.4): the card in the bubble and the widget's
//! window. The bot's HTML never runs in this process: "Open" starts the separate WebView process
//! (`webview.rs`, the mini app machinery) in widget mode, without network or navigation, and
//! every bridge call it sends out is checked here again, since the page can post anything.

use std::collections::{HashMap, VecDeque};

use grammers_client::session::types::PeerKind;

use super::webapp::{View, send_view, spawn_view, theme_json, view_strings};
use super::*;
use crate::backend::{WIDGET_PERIOD, WidgetInfo};
use crate::webview::{FromView, Open, ToView, WidgetOpen};

/// At most this many requests in `RATE_WINDOW` seconds: the server's own limit per user and bot.
const RATE: usize = 5;
const RATE_WINDOW: f64 = 5.0;
/// A request's `data`: 1–64 bytes, as a callback button's.
const MAX_QUERY: usize = 64;
/// The shortest shared-state poll period the server may name (s).
const MIN_PERIOD: f64 = 5.0;
/// Web Storage per message: keys and values in UTF-8 bytes.
const STORAGE_QUOTA: usize = 4096;
/// The fewest seconds between two links a widget opens: a script needs no tap to ask.
const LINK_GAP: f64 = 2.0;

/// An open widget window.
struct Win {
    peer: PeerId,
    id: i32,
    /// The state the window shows (the HTML went to the window).
    state: WidgetInfo,
    view: View,
    /// The request waiting for the bot's answer: one at a time.
    waiting: Option<u32>,
    /// When the recent requests went out, for the rate limit.
    sent: VecDeque<f64>,
    /// The widget follows its shared state (`watchPublicData`); only shared widgets have one.
    watching: bool,
    /// When to poll the shared state next; `None` while a poll is out or when not watching.
    next_poll: Option<f64>,
    /// When the widget last opened a link.
    last_link: f64,
}

impl Win {
    fn event(&mut self, kind: &str, data: serde_json::Value) {
        send_view(&mut self.view.stdin, &ToView::Event { r#type: kind.to_owned(), data });
    }

    /// The whole state again: the page fires its change events for what differs.
    fn push_state(&mut self) {
        let data = serde_json::json!({ "chat_data": self.state.chat_data, "public_data": self.state.public_data });
        self.event("data_changed", data);
    }
}

/// Widget windows and what widgets keep for themselves.
#[derive(Default)]
pub(super) struct Widgets {
    open: Vec<Win>,
    /// `localStorage` of each widget message (chat, message), kept while the app runs.
    storage: HashMap<(PeerId, i32), serde_json::Map<String, serde_json::Value>>,
}

impl Widgets {
    /// Logout, account switch or quit: windows close and the stored data goes with the account.
    pub(super) fn close_all(&mut self) {
        for w in &mut self.open {
            send_view(&mut w.view.stdin, &ToView::Close);
            let _ = w.view.child.kill();
        }
        self.open.clear();
        self.storage.clear();
    }

    fn win(&mut self, peer: PeerId, id: i32) -> Option<&mut Win> {
        self.open.iter_mut().find(|w| w.peer == peer && w.id == id)
    }
}

/// The preview area of the card, from the size anchors.
fn preview_h(w: &WidgetInfo, width: f32, k: f32) -> f32 {
    let h = match (w.width, w.height) {
        (0, 0) => 96.0 * k,
        (0, h) => h as f32 * 0.5,
        (cw, h) if h > 0 => width * h as f32 / cw as f32,
        _ => 96.0 * k,
    };
    h.clamp(84.0 * k, 160.0 * k)
}

const BUTTON_H: f32 = 34.0;

pub(super) fn card_height(w: &WidgetInfo, width: f32, k: f32) -> f32 {
    preview_h(w, width, k) + 8.0 * k + BUTTON_H * k
}

fn size_text(w: &WidgetInfo) -> String {
    match (w.width, w.height) {
        (0, 0) => l!("Розмір: авто", "Size: auto").to_owned(),
        (cw, 0) => lf!("Ширина {cw} px", "Width {cw} px"),
        (0, h) => lf!("Висота {h} px", "Height {h} px"),
        (cw, h) => format!("{cw} × {h} px"),
    }
}

/// The card: a placeholder with the page's title and size, the network marker, and "Open".
pub(super) fn draw_card(ui: &mut Ui, m: &Msg, w: &WidgetInfo, rect: Rect, k: f32) -> Option<Action> {
    let p = ui.painter().clone();
    let area = Rect::from_min_size(rect.min, vec2(rect.width(), preview_h(w, rect.width(), k)));
    // A plain tint, not glass: the bubble under it already is the one glass layer.
    p.rect_filled(area, 12.0 * k, glass::veil(22));
    let title = if w.title.is_empty() { l!("Віджет", "Widget") } else { w.title.as_str() };
    let mut lines = vec![(elided(ui, title, 14.5 * k, ink(), area.width() - 24.0), 0.0)];
    lines.push((elided(ui, &size_text(w), 12.0 * k, ink_dim(), area.width() - 24.0), 2.0 * k));
    // Where it may ask the bot, say so: a tap there may send data to the bot's server.
    if w.can_query {
        lines.push((elided(ui, l!("Може надсилати дані боту", "Can send data to the bot"), 12.0 * k, ink_dim(), area.width() - 24.0), 2.0 * k));
    }
    let icon = 24.0 * k;
    let text_h: f32 = lines.iter().map(|(g, gap)| g.size().y + gap).sum();
    let mut y = area.center().y - (icon + 6.0 * k + text_h) / 2.0;
    icons::draw(&p, Rect::from_min_size(pos2(area.center().x - icon / 2.0, y), vec2(icon, icon)), Icon::Bot, rgba(ink(), 200));
    y += icon + 6.0 * k;
    for (g, gap) in lines {
        y += gap;
        let h = g.size().y;
        p.galley(pos2(area.center().x - g.size().x / 2.0, y), g, ink());
        y += h;
    }
    let b = Rect::from_min_size(pos2(rect.left(), area.bottom() + 8.0 * k), vec2(rect.width(), BUTTON_H * k));
    glass::button(ui, b, ("widget", m.id), l!("Відкрити", "Open"), false, true).clicked().then_some(Action::Widget(m.id))
}

impl App {
    /// "Open" on a widget card: its HTML in a window of its own (one per message).
    pub(super) fn open_widget(&mut self, peer: PeerId, id: i32) {
        if self.widgets.win(peer, id).is_some() {
            return;
        }
        let Some(m) = self.find(peer, id) else { return };
        let Some(mut state) = m.widget.clone() else { return };
        let chat = self.chats.iter().find(|c| c.id == peer);
        let bot = if m.sender.is_empty() { chat.map(|c| c.title.clone()).unwrap_or_default() } else { m.sender.clone() };
        let title = match (state.title.is_empty(), bot.is_empty()) {
            (true, true) => l!("Віджет", "Widget").to_owned(),
            (true, false) => bot,
            (false, true) => state.title.clone(),
            (false, false) => format!("{} — {bot}", state.title),
        };
        let chat_type = match peer.kind() {
            PeerKind::User => "private",
            PeerKind::Chat => "group",
            _ if chat.is_some_and(|c| c.kind == ChatKind::Channel) => "channel",
            _ => "supergroup",
        };
        let theme = theme_json();
        let init = serde_json::json!({
            "chat_data": state.chat_data,
            "public_data": state.public_data,
            "is_copy": state.is_copy,
            "can_query": state.can_query,
            "chat_type": chat_type,
            "color_scheme": if glass::is_light() { "light" } else { "dark" },
            "theme": serde_json::from_str::<serde_json::Value>(&theme).unwrap_or_default(),
            "storage": self.widgets.storage.get(&(peer, id)),
        });
        let html = std::mem::take(&mut state.html);
        let widget = WidgetOpen { html, width: state.width, height: state.height, init };
        let open = Open { url: String::new(), title, theme, strings: view_strings(), widget: Some(widget) };
        match spawn_view(&self.ctx, &open) {
            Ok(view) => self.widgets.open.push(Win { peer, id, state, view, waiting: None, sent: VecDeque::new(), watching: false, next_poll: None, last_link: f64::NEG_INFINITY }),
            Err(e) => self.toast = Some((lf!("Не вдалося відкрити віджет: {e}", "Could not open the widget: {e}"), 0.0, true)),
        }
    }

    /// Bridge calls from widget windows, shared-state polls and closed windows; every frame.
    pub(super) fn poll_widgets(&mut self) {
        if self.widgets.open.is_empty() {
            return;
        }
        let now = self.ctx.input(|i| i.time);
        let mut calls = Vec::new();
        let mut polls = Vec::new();
        self.widgets.open.retain_mut(|w| {
            while let Ok(c) = w.view.rx.try_recv() {
                calls.push((w.peer, w.id, c));
            }
            if w.next_poll.is_some_and(|at| now >= at) {
                w.next_poll = None;
                polls.push(Cmd::WidgetPublicData { peer: w.peer, id: w.id, hash: w.state.public_hash });
            }
            // The window was closed by the user or by the widget.
            !matches!(w.view.child.try_wait(), Ok(Some(_)))
        });
        for cmd in polls {
            self.send(cmd);
        }
        for (peer, id, call) in calls {
            self.widget_call(peer, id, call, now);
        }
        self.ctx.request_repaint_after(Duration::from_secs(1));
    }

    /// One bridge call. Each is an API for a stranger's page: nothing here reads local data, and
    /// what goes to the network is bounded the way the server bounds it.
    fn widget_call(&mut self, peer: PeerId, id: i32, call: FromView, now: f64) {
        let Some(w) = self.widgets.win(peer, id) else { return };
        let str_of = |k: &str| call.data.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_owned();
        match call.r#type.as_str() {
            // `TelegramWidget.request(data)`: a callback query to the bot, only where the server
            // allows the widget to ask (`can_query`), one at a time and within the rate limit.
            "widget_request" => {
                let Some(req) = call.data.get("req").and_then(|r| r.as_u64()).and_then(|r| u32::try_from(r).ok()) else { return };
                let data = str_of("data");
                let refused = if !w.state.can_query {
                    Some("NOT_ALLOWED")
                } else if data.is_empty() || data.len() > MAX_QUERY {
                    Some("FAILED")
                } else if w.waiting.is_some() {
                    Some("BUSY")
                } else {
                    w.sent.retain(|t| now - t < RATE_WINDOW);
                    (w.sent.len() >= RATE).then_some("RATE_LIMITED")
                };
                if let Some(code) = refused {
                    return w.event("request_answered", serde_json::json!({ "req": req, "error": code }));
                }
                w.waiting = Some(req);
                w.sent.push_back(now);
                self.send(Cmd::WidgetQuery { peer, id, req, data });
            }
            // `watchPublicData()` / `unwatchPublicData()`: poll the shared state while the window
            // is open. A static widget has none to follow, as the server would answer anyway.
            "widget_watch" => {
                let on = call.data.get("on").and_then(|v| v.as_bool()).unwrap_or(false) && w.state.widget_id.is_some();
                if on != w.watching {
                    w.watching = on;
                    w.next_poll = on.then_some(now);
                }
            }
            // `localStorage` of this message: strings only, within the quota, kept in memory.
            "widget_storage" => {
                let Some(items) = call.data.get("items").and_then(|v| v.as_object()) else { return };
                let size = items.iter().fold(0usize, |n, (k, v)| n.saturating_add(k.len()).saturating_add(v.as_str().map_or(usize::MAX, str::len)));
                if size <= STORAGE_QUOTA {
                    self.widgets.storage.insert((peer, id), items.clone());
                }
            }
            // `openLink(url)`: web links only, and only after the user agrees (the page may ask
            // without a tap); a newer ask replaces one still on screen.
            "widget_open_link" => {
                let url = str_of("url");
                if (url.starts_with("https://") || url.starts_with("http://")) && now - w.last_link >= LINK_GAP {
                    w.last_link = now;
                    self.opening = Some(confirm::Opening::WidgetLink(url));
                    // The question is in the main window: bring it up from behind the widget's.
                    self.ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
            }
            // `openTelegramLink(url)`: t.me links only, opened as if clicked in the chat. Without
            // the leading slash `https://t.me@host/…` would point to another site.
            "widget_open_tg_link" => {
                let url = str_of("url");
                if let Some(path) = url.strip_prefix("https://t.me").filter(|p| p.starts_with('/')).filter(|_| now - w.last_link >= LINK_GAP) {
                    w.last_link = now;
                    let link = format!("https://t.me{path}");
                    self.apply(peer, Action::Open(link));
                }
            }
            _ => {}
        }
    }

    pub(super) fn widget_event(&mut self, ev: Ev) {
        let now = self.ctx.input(|i| i.time);
        match ev {
            Ev::WidgetData { peer, id, public, public_hash, chat } => {
                if let Some(w) = self.find_mut(peer, id).and_then(|m| m.widget.as_mut()) {
                    w.apply(public.clone(), public_hash, chat.clone());
                }
                if let Some(win) = self.widgets.win(peer, id) {
                    win.state.apply(public, public_hash, chat);
                    win.push_state();
                }
            }
            Ev::WidgetAnswer { peer, id, req, result } => {
                let Some(win) = self.widgets.win(peer, id) else { return };
                if win.waiting == Some(req) {
                    win.waiting = None;
                }
                let data = match result {
                    Ok(result) => serde_json::json!({ "req": req, "result": result }),
                    Err(code) => serde_json::json!({ "req": req, "error": code }),
                };
                win.event("request_answered", data);
            }
            Ev::WidgetPublicData { peer, id, data, period } => {
                let Some(win) = self.widgets.win(peer, id) else { return };
                if win.watching {
                    let period = if period > 0 { period } else { WIDGET_PERIOD };
                    win.next_poll = Some(now + f64::from(period).max(MIN_PERIOD));
                }
                let Some((hash, text)) = data else { return };
                let shared = win.state.widget_id;
                win.state.apply(Some(text.clone()), Some(hash), None);
                win.push_state();
                // The shared state is the object's: every loaded message showing it gets it.
                for m in self.history.values_mut().flatten() {
                    if let Some(w) = m.widget.as_mut().filter(|w| w.widget_id.is_some() && w.widget_id == shared) {
                        w.apply(Some(text.clone()), Some(hash), None);
                    }
                }
            }
            _ => {}
        }
    }
}
