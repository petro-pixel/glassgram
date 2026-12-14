//! Mini app window: a separate process (`glassgram --webview`) with a system WebView
//! (WebView2 on Windows, WebKitGTK on Linux, WKWebView on macOS) — egui can't host one,
//! and Wayland doesn't allow embedding it into our window.
//!
//! Talks to the main process in JSON lines: stdin gets `{"open": …}` once, then `{"event": …}`
//! to pass into the page (`Telegram.WebView.receiveEvent`); stdout gets the page's bridge calls
//! that need the network or the main window. Everything visual (main / secondary / back buttons,
//! popups, viewport, theme) is handled inside the page by `BRIDGE_JS`.
//!
//! The same process shows HTML widgets from messages (`Open::widget`): the bot's HTML in this
//! isolated process, as Telegram Desktop 7.4.6 does, with no network and only `WIDGET_JS`.

use std::io::{BufRead, Write};

use serde::{Deserialize, Serialize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::window::WindowBuilder;
use wry::WebViewBuilder;

/// What the main process sends first.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Open {
    pub url: String,
    pub title: String,
    /// `theme_params` JSON for the page.
    pub theme: String,
    /// Strings for the window's own buttons and popups, in the interface language.
    pub strings: Strings,
    /// Set for an HTML widget from a message: `url` is unused and the page is this HTML.
    #[serde(default)]
    pub widget: Option<WidgetOpen>,
}

/// An HTML widget (`messageMediaWidget`) to show instead of a mini app URL. It gets the much
/// smaller `TelegramWidget` bridge (`WIDGET_JS`), no network and no navigation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WidgetOpen {
    pub html: String,
    /// Size anchors in CSS px; 0 is "auto" on that axis.
    pub width: i32,
    pub height: i32,
    /// What the page reads synchronously at start (state, flags, theme, its storage), as JSON.
    pub init: serde_json::Value,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Strings {
    pub back: String,
    pub ok: String,
    pub cancel: String,
    pub close: String,
}

/// A line from the main process after `Open`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToView {
    /// Pass an event into the page.
    Event { r#type: String, data: serde_json::Value },
    Close,
}

/// A bridge call from the page that the main process answers.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FromView {
    pub r#type: String,
    #[serde(default)]
    pub data: serde_json::Value,
}

enum User {
    Line(ToView),
    Eof,
    /// The page asked for the window to fill the screen, or to leave it.
    Fullscreen(bool),
    /// A widget without a height anchor measured its content (CSS px).
    Height(f64),
    /// A widget asked to close its window.
    Close,
}

/// Bridge calls handled here or in the page; everything else goes to the main process.
fn local(call: &FromView) -> bool {
    matches!(call.r#type.as_str(), "web_app_open_link" | "web_app_request_fullscreen" | "web_app_exit_fullscreen")
}

pub fn run() {
    let mut first = String::new();
    if std::io::stdin().read_line(&mut first).is_err() {
        return;
    }
    let Ok(open) = serde_json::from_str::<Open>(first.trim()) else { return };

    let event_loop = EventLoopBuilder::<User>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let window_proxy = event_loop.create_proxy();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if let Ok(msg) = serde_json::from_str::<ToView>(&line) {
                let _ = proxy.send_event(User::Line(msg));
            }
        }
        // The main process is gone: close with it.
        let _ = proxy.send_event(User::Eof);
    });

    let size = open.widget.as_ref().map_or((420.0, 720.0), widget_window_size);
    let Ok(window) = WindowBuilder::new().with_title(&open.title).with_inner_size(tao::dpi::LogicalSize::new(size.0, size.1)).build(&event_loop) else { return };
    let builder = match &open.widget {
        Some(w) => widget_builder(w, window_proxy),
        None => mini_app_builder(&open, window_proxy),
    };
    // On Linux the WebView lives in the window's GTK box: that works on Wayland as well as X11.
    #[cfg(target_os = "linux")]
    let webview = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        match window.default_vbox() {
            Some(vbox) => builder.build_gtk(vbox),
            None => return,
        }
    };
    #[cfg(not(target_os = "linux"))]
    let webview = builder.build(&window);
    let Ok(webview) = webview else { return };

    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } | Event::UserEvent(User::Line(ToView::Close) | User::Eof) => *flow = ControlFlow::Exit,
            Event::UserEvent(User::Line(ToView::Event { r#type, data })) => {
                let js = format!("window.__glassgram && window.__glassgram.receive({}, {})", serde_json::Value::String(r#type), data);
                let _ = webview.evaluate_script(&js);
            }
            Event::UserEvent(User::Close) => *flow = ControlFlow::Exit,
            Event::UserEvent(User::Height(h)) => {
                let width = window.inner_size().to_logical::<f64>(window.scale_factor()).width;
                window.set_inner_size(tao::dpi::LogicalSize::new(width, h.clamp(WIDGET_MIN_H, WIDGET_MAX_H)));
            }
            Event::UserEvent(User::Fullscreen(on)) => {
                window.set_fullscreen(on.then_some(tao::window::Fullscreen::Borderless(None)));
                let js = format!("window.__glassgram && window.__glassgram.receive('fullscreen_changed', {{ is_fullscreen: {on} }})");
                let _ = webview.evaluate_script(&js);
            }
            _ => {}
        }
    });
}

fn write_out(call: &FromView) {
    let mut out = std::io::stdout().lock();
    let _ = serde_json::to_writer(&mut out, call);
    let _ = out.write_all(b"\n");
    let _ = out.flush();
}

fn mini_app_builder(open: &Open, window_proxy: EventLoopProxy<User>) -> WebViewBuilder<'static> {
    let init = BRIDGE_JS.replace("__THEME__", &open.theme).replace("__STRINGS__", &serde_json::to_string(&open.strings).unwrap_or_else(|_| "{}".into()));
    WebViewBuilder::new()
        .with_url(&open.url)
        .with_initialization_script(&init)
        // Mini apps are web pages: never let one navigate the window to local files or app handlers.
        .with_navigation_handler(|url| ["https:", "http:", "about:", "blob:", "data:"].iter().any(|s| url.starts_with(s)))
        .with_ipc_handler(move |req| {
            let Ok(call) = serde_json::from_str::<FromView>(req.body()) else { return };
            if local(&call) {
                match call.r#type.as_str() {
                    "web_app_request_fullscreen" => drop(window_proxy.send_event(User::Fullscreen(true))),
                    "web_app_exit_fullscreen" => drop(window_proxy.send_event(User::Fullscreen(false))),
                    _ => open_web_link(&call),
                }
                return;
            }
            write_out(&call);
        })
}

/// The page chooses the link: web links only, as Telegram's `openLink` allows; the rest is dropped.
fn open_web_link(call: &FromView) {
    if let Some(url) = call.data.get("url").and_then(|u| u.as_str()).filter(|u| u.starts_with("https://") || u.starts_with("http://")) {
        crate::platform::open_url(url);
    }
}

/// Widget window size when an anchor is "auto", and the bounds of any height.
const WIDGET_W: f64 = 360.0;
const WIDGET_H: f64 = 420.0;
const WIDGET_MIN_H: f64 = 120.0;
/// The longest bridge call a widget may post (bytes): `localStorage` (4 KB) escaped as JSON fits.
const MAX_WIDGET_CALL: usize = 16 * 1024;
const WIDGET_MAX_H: f64 = 900.0;

fn widget_window_size(w: &WidgetOpen) -> (f64, f64) {
    let width = if w.width > 0 { f64::from(w.width).clamp(200.0, 800.0) } else { WIDGET_W };
    let height = if w.height > 0 { f64::from(w.height).clamp(WIDGET_MIN_H, WIDGET_MAX_H) } else { WIDGET_H };
    (width, height)
}

/// No network, frames, workers or forms: a widget is a self-contained page (`data:` images only)
/// that talks to nothing but its bridge. Put before the HTML, so a policy of the page's own can
/// only tighten it, never loosen it.
const WIDGET_CSP: &str = "<meta http-equiv=\"x-dns-prefetch-control\" content=\"off\"><meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; media-src data: blob:; connect-src 'none'; webrtc 'block'; frame-src 'none'; child-src 'none'; worker-src 'none'; object-src 'none'; form-action 'none'; base-uri 'none'\">";

/// `WIDGET_CSP` ahead of everything but the doctype (before it the page would fall into quirks mode).
fn with_csp(html: &str) -> String {
    let body = html.trim_start_matches('\u{feff}').trim_start();
    let doctype = body.get(..9).is_some_and(|s| s.eq_ignore_ascii_case("<!doctype"));
    match body.find('>').filter(|_| doctype) {
        Some(end) => format!("{}{WIDGET_CSP}{}", &body[..=end], &body[end + 1..]),
        None => format!("{WIDGET_CSP}{body}"),
    }
}

/// The widget's window: its HTML under `WIDGET_CSP`, the `TelegramWidget` bridge and nothing else.
/// Handled here: `widget_close`, `widget_resize` (only without a height anchor). `widget_request`,
/// `widget_watch`, `widget_storage`, `widget_open_link` and `widget_open_tg_link` go to the main
/// process, which checks each one again: the page itself can post anything, with or without a tap.
fn widget_builder(w: &WidgetOpen, window_proxy: EventLoopProxy<User>) -> WebViewBuilder<'static> {
    let auto_height = w.height <= 0;
    let init = WIDGET_JS.replace("__INIT__", &w.init.to_string());
    // The first navigation is our own HTML (`about:blank`, or a `data:` URL on some engines); no
    // other `data:` page may replace it, since that one would run without `WIDGET_CSP`.
    let loaded = std::cell::Cell::new(false);
    WebViewBuilder::new()
        .with_html(with_csp(&w.html))
        .with_initialization_script(&init)
        .with_incognito(true)
        // A second lock behind the CSP: whatever escapes it (WebRTC, prefetch) meets a proxy that
        // isn't there. Linux and Windows; macOS honours it from 14 with wry's `mac-proxy`.
        .with_proxy_config(wry::ProxyConfig::Http(wry::ProxyEndpoint { host: "127.0.0.1".into(), port: "1".into() }))
        .with_navigation_handler(move |url| {
            let first = !loaded.replace(true);
            url.starts_with("about:") || (first && url.starts_with("data:"))
        })
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
        .with_download_started_handler(|_, _| false)
        // No camera, microphone, location or clipboard for a stranger's page.
        .with_permission_handler(|_| wry::PermissionResponse::Deny)
        .with_ipc_handler(move |req| {
            // Every call is a few short fields: a bigger one is not from the bridge.
            if req.body().len() > MAX_WIDGET_CALL {
                return;
            }
            let Ok(call) = serde_json::from_str::<FromView>(req.body()) else { return };
            match call.r#type.as_str() {
                "widget_close" => drop(window_proxy.send_event(User::Close)),
                "widget_resize" if auto_height => {
                    if let Some(h) = call.data.get("height").and_then(|h| h.as_f64()).filter(|h| h.is_finite()) {
                        let _ = window_proxy.send_event(User::Height(h));
                    }
                }
                "widget_request" | "widget_watch" | "widget_storage" | "widget_open_link" | "widget_open_tg_link" => write_out(&call),
                _ => {}
            }
        })
}

/// Runs before a widget's own scripts: `TelegramWidget` (SDK v1 of Telegram's widget sandbox, the
/// parts a desktop window can honour), the theme as `--tg-theme-*` CSS variables, and Web Storage
/// kept per message by the main process. `viewer` and `wallet` are always null and `copyText` is
/// absent: this window can't tell a tap from a script, so nothing that needs one is offered.
const WIDGET_JS: &str = r#"
(() => {
  const init = __INIT__;
  // CSP doesn't cover WebRTC everywhere and it can reach any host: a widget has no use for it.
  for (const k of ['RTCPeerConnection', 'webkitRTCPeerConnection', 'RTCDataChannel', 'RTCIceCandidate', 'RTCSessionDescription']) {
    try { Object.defineProperty(window, k, { value: undefined, writable: false, configurable: false }); } catch (e) {}
  }
  const post = (type, data) => window.ipc.postMessage(JSON.stringify({ type, data: data ?? null }));
  const norm = (v) => (typeof v === 'string' && v !== '') ? v : null;
  const bytes = (s) => new TextEncoder().encode(s).length;
  const handlers = {};
  let chatData = init.is_copy ? null : norm(init.chat_data);
  let publicData = norm(init.public_data);
  let nextReq = 1, waiting = null;
  const fail = (code) => { const e = new Error(code); e.name = 'WidgetRequestError'; e.code = code; return e; };

  // Web Storage of this message: 4 KB per area, `localStorage` committed to the main process.
  const QUOTA = 4096;
  const storage = (items, commit) => {
    const map = new Map(Object.entries(items || {}).map(([k, v]) => [String(k), String(v)]));
    const size = () => { let n = 0; for (const [k, v] of map) n += bytes(k) + bytes(v); return n; };
    let queued = false;
    const changed = () => { if (commit && !queued) { queued = true; queueMicrotask(() => { queued = false; commit(Object.fromEntries(map)); }); } };
    return {
      get length() { return map.size; },
      key(i) { const k = [...map.keys()][i]; return k === undefined ? null : k; },
      getItem(k) { k = String(k); return map.has(k) ? map.get(k) : null; },
      setItem(k, v) {
        k = String(k); v = String(v);
        const old = map.get(k);
        map.set(k, v);
        if (size() > QUOTA) {
          if (old === undefined) map.delete(k); else map.set(k, old);
          throw new DOMException('The quota has been exceeded.', 'QuotaExceededError');
        }
        changed();
      },
      removeItem(k) { if (map.delete(String(k))) changed(); },
      clear() { if (map.size) { map.clear(); changed(); } },
    };
  };
  const local = storage(init.storage, (items) => post('widget_storage', { items }));
  const session = storage({}, null);
  try {
    Object.defineProperty(window, 'localStorage', { value: local, configurable: false });
    Object.defineProperty(window, 'sessionStorage', { value: session, configurable: false });
  } catch (e) {}

  const fire = (type) => (handlers[type] || []).slice().forEach((h) => { try { h.call(TW); } catch (e) { console.error(e); } });
  const TW = {
    profile: 1,
    isProfileAtLeast: (n) => n <= 1,
    colorScheme: init.color_scheme,
    theme: init.color_scheme,
    themeParams: Object.freeze(Object.assign({}, init.theme)),
    get isActive() { return !document.hidden; },
    onEvent(type, h) { if (typeof h === 'function') (handlers[type] = handlers[type] || []).push(h); },
    offEvent(type, h) { const l = handlers[type]; const i = l ? l.indexOf(h) : -1; if (i >= 0) l.splice(i, 1); },
    onTheme(cb) { if (typeof cb === 'function') cb(init.color_scheme); },
    openLink(url) { post('widget_open_link', { url: String(url) }); },
    openTelegramLink(url) { post('widget_open_tg_link', { url: String(url) }); },
    HapticFeedback: {
      impactOccurred() { return TW.HapticFeedback; },
      notificationOccurred() { return TW.HapticFeedback; },
      selectionChanged() { return TW.HapticFeedback; },
    },
    ready() {},
    setResizeAnchor() {},
    watchPublicData() { post('widget_watch', { on: true }); },
    unwatchPublicData() { post('widget_watch', { on: false }); },
    get chatData() { return chatData; },
    get publicData() { return publicData; },
    isForward: !!init.is_copy,
    chatType: init.is_copy ? null : (init.chat_type || null),
    viewer: null,
    isPreview: false,
    wallet: null,
    request(data) {
      if (typeof data !== 'string' || bytes(data) < 1 || bytes(data) > 64) throw new TypeError('data must be a string of 1-64 bytes');
      if (!init.can_query) return Promise.reject(fail('NOT_ALLOWED'));
      if (waiting) return Promise.reject(fail('BUSY'));
      const req = nextReq++;
      return new Promise((resolve, reject) => { waiting = { req, resolve, reject }; post('widget_request', { req, data }); });
    },
    // Glassgram's own: the widget is in a window of its own here, so it may close it.
    close() { post('widget_close'); },
  };
  Object.defineProperty(window, 'TelegramWidget', { value: Object.freeze(TW), writable: false, configurable: false });

  const receive = (type, d) => {
    d = d || {};
    if (type === 'data_changed') {
      const c = init.is_copy ? null : norm(d.chat_data), p = norm(d.public_data);
      const cc = c !== chatData, pc = p !== publicData;
      chatData = c; publicData = p;
      if (cc) fire('chatDataChanged');
      if (pc) fire('publicDataChanged');
    } else if (type === 'request_answered' && waiting && waiting.req === d.req) {
      const w = waiting; waiting = null;
      if (d.error) w.reject(fail(String(d.error))); else w.resolve(Object.freeze({ result: typeof d.result === 'string' ? d.result : null }));
    }
  };
  window.__glassgram = { receive };

  document.addEventListener('visibilitychange', () => fire(document.hidden ? 'deactivated' : 'activated'));
  const paint = () => {
    const root = document.documentElement;
    root.style.colorScheme = init.color_scheme;
    for (const [k, v] of Object.entries(init.theme || {})) root.style.setProperty('--tg-theme-' + k.replace(/_/g, '-'), v);
    // Without a height anchor the window follows the content.
    let last = 0;
    const measure = () => { const h = Math.ceil(root.scrollHeight); if (Math.abs(h - last) > 1) { last = h; post('widget_resize', { height: h }); } };
    if (window.ResizeObserver) new ResizeObserver(measure).observe(root);
    measure();
  };
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', paint); else paint();
})();
"#;

/// Runs before the page's own scripts. Provides `TelegramWebviewProxy` (what telegram-web-app.js
/// calls on desktop) and draws the window's own controls in a closed shadow root, so the page's
/// styles can't touch them.
const BRIDGE_JS: &str = r#"
(() => {
  const theme = __THEME__;
  const t = __STRINGS__;
  const toHost = (type, data) => window.ipc.postMessage(JSON.stringify({ type, data: data ?? null }));
  const receive = (type, data) => {
    const wv = window.Telegram && window.Telegram.WebView;
    if (wv && wv.receiveEvent) wv.receiveEvent(type, data ?? null);
  };
  let ui = null, main = null, second = null, back = null, bar = null;
  const state = { main: {}, second: {} };
  const barHeight = () => (bar && bar.style.display !== 'none') ? bar.offsetHeight : 0;
  const viewport = () => receive('viewport_changed', { height: window.innerHeight - barHeight(), width: window.innerWidth, is_expanded: true, is_state_stable: true });

  const build = () => {
    if (ui) return;
    const host = document.createElement('div');
    host.style.cssText = 'position:fixed;inset:0;pointer-events:none;z-index:2147483647';
    document.documentElement.appendChild(host);
    ui = host.attachShadow({ mode: 'closed' });
    ui.innerHTML = `<style>
      :host{all:initial}
      *{box-sizing:border-box;font:500 15px system-ui,-apple-system,"Segoe UI",Ubuntu,sans-serif}
      .bar{position:fixed;left:0;right:0;bottom:0;display:none;gap:8px;padding:8px 12px;pointer-events:auto;background:${theme.bg_color||'#fff'}}
      .bar button{flex:1;height:44px;border:0;border-radius:12px;cursor:pointer}
      .bar button[disabled]{opacity:.5;cursor:default}
      .back{position:fixed;left:10px;top:10px;width:36px;height:36px;border-radius:18px;border:0;display:none;pointer-events:auto;cursor:pointer;
        background:rgba(0,0,0,.45);color:#fff;font-size:20px;line-height:36px}
      .veil{position:fixed;inset:0;background:rgba(0,0,0,.4);display:flex;align-items:center;justify-content:center;pointer-events:auto}
      .pop{width:min(320px,90vw);border-radius:16px;padding:18px;background:${theme.secondary_bg_color||theme.bg_color||'#fff'};color:${theme.text_color||'#000'}}
      .pop h3{margin:0 0 8px;font-size:17px}.pop p{margin:0 0 14px;white-space:pre-wrap;color:${theme.hint_color||'#777'}}
      .pop .row{display:flex;flex-direction:column;gap:6px}
      .pop button{height:40px;border:0;border-radius:10px;cursor:pointer;background:${theme.button_color||'#3390ec'};color:${theme.button_text_color||'#fff'}}
      .pop button.d{background:transparent;color:${theme.destructive_text_color||'#e53935'}}
      .pop button.c{background:transparent;color:${theme.link_color||'#3390ec'}}
    </style>
    <div class="bar"><button class="s"></button><button class="m"></button></div>
    <button class="back" title="${t.back}">‹</button>`;
    bar = ui.querySelector('.bar'); main = ui.querySelector('.m'); second = ui.querySelector('.s'); back = ui.querySelector('.back');
    main.onclick = () => receive('main_button_pressed');
    second.onclick = () => receive('secondary_button_pressed');
    back.onclick = () => receive('back_button_pressed');
    window.addEventListener('resize', viewport);
  };
  const paint = (btn, p, mainBtn) => {
    btn.style.display = p.is_visible ? '' : 'none';
    btn.textContent = p.is_progress_visible ? '…' : (p.text || '');
    btn.disabled = p.is_active === false;
    btn.style.background = p.color || (mainBtn ? (theme.button_color || '#3390ec') : (theme.secondary_bg_color || '#eee'));
    btn.style.color = p.text_color || (mainBtn ? (theme.button_text_color || '#fff') : (theme.button_color || '#3390ec'));
    btn.style.order = (!mainBtn && p.position === 'right') ? 2 : 0;
  };
  const layout = () => {
    bar.style.display = (state.main.is_visible || state.second.is_visible) ? 'flex' : 'none';
    viewport();
  };
  const popup = (p) => {
    const veil = document.createElement('div');
    veil.className = 'veil';
    const box = document.createElement('div');
    box.className = 'pop';
    if (p.title) { const h = document.createElement('h3'); h.textContent = p.title; box.appendChild(h); }
    const m = document.createElement('p'); m.textContent = p.message || ''; box.appendChild(m);
    const row = document.createElement('div'); row.className = 'row';
    for (const b of (p.buttons && p.buttons.length ? p.buttons : [{ id: '', type: 'close' }])) {
      const e = document.createElement('button');
      e.textContent = b.text || ({ ok: t.ok, close: t.close, cancel: t.cancel }[b.type] || t.ok);
      if (b.type === 'destructive') e.className = 'd';
      if (b.type === 'cancel' || b.type === 'close') e.className = 'c';
      e.onclick = () => { veil.remove(); receive('popup_closed', { button_id: b.id }); };
      row.appendChild(e);
    }
    box.appendChild(row); veil.appendChild(box); ui.appendChild(veil);
  };

  // Calls the window answers by itself; the rest go to the host.
  const local = {
    web_app_ready: () => {},
    web_app_expand: () => viewport(),
    web_app_request_viewport: () => viewport(),
    web_app_request_theme: () => receive('theme_changed', { theme_params: theme }),
    web_app_request_safe_area: () => receive('safe_area_changed', { top: 0, bottom: 0, left: 0, right: 0 }),
    web_app_request_content_safe_area: () => receive('content_safe_area_changed', { top: 0, bottom: 0, left: 0, right: 0 }),
    web_app_setup_main_button: (p) => { build(); state.main = p || {}; paint(main, state.main, true); layout(); },
    web_app_setup_secondary_button: (p) => { build(); state.second = p || {}; paint(second, state.second, false); layout(); },
    web_app_setup_back_button: (p) => { build(); back.style.display = p && p.is_visible ? 'block' : 'none'; },
    web_app_open_popup: (p) => { build(); popup(p || {}); },
    web_app_set_header_color: () => {},
    web_app_set_background_color: () => {},
    web_app_set_bottom_bar_color: (p) => { build(); if (p && p.color) bar.style.background = p.color; },
    web_app_setup_closing_behavior: () => {},
    web_app_setup_swipe_behavior: () => {},
    web_app_trigger_haptic_feedback: () => {},
    web_app_check_home_screen: () => receive('home_screen_checked', { status: 'unsupported' }),
    // A desktop has no location, biometry or camera scanner for pages, as in Telegram Desktop.
    web_app_check_location: () => receive('location_checked', { available: false }),
    web_app_request_location: () => receive('location_requested', { available: false }),
    web_app_biometry_get_info: () => receive('biometry_info_received', { available: false }),
    web_app_biometry_request_access: () => receive('biometry_info_received', { available: false }),
    web_app_open_scan_qr_popup: () => receive('scan_qr_popup_closed', {}),
  };
  window.TelegramWebviewProxy = {
    postEvent(type, json) {
      let data = null;
      try { data = json ? JSON.parse(json) : null; } catch (e) {}
      if (local[type]) local[type](data); else toHost(type, data);
    },
  };
  window.__glassgram = { receive };
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', build); else build();
})();
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csp_goes_after_the_doctype_and_before_everything_else() {
        let html = with_csp("<!DOCTYPE html><html><script>x</script></html>");
        assert!(html.starts_with(&format!("<!DOCTYPE html>{WIDGET_CSP}<html>")));
        assert!(with_csp("<p>hi</p>").starts_with(WIDGET_CSP));
    }
}
