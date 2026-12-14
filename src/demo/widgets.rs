//! Demo HTML widget: a forecast card from Weather Bot. "Refresh" inside it asks the bot, which
//! answers and changes the widget's shared state, as `updateMessageWidgetData` would.

use std::sync::atomic::{AtomicI32, Ordering};

use super::*;
use crate::backend::WidgetInfo;

/// The widget message in Weather Bot's chat (6).
pub(super) const ID: i32 = 52;

/// How many times the demo bot refreshed the forecast: the next numbers come from it.
static REFRESHES: AtomicI32 = AtomicI32::new(0);

/// A small static page, as a bot would send it: inline CSS and JS, the theme from the client.
const HTML: &str = r#"<!DOCTYPE html><html><head><meta charset="utf-8"><title>Kyiv forecast</title><style>
body{margin:0;font:15px system-ui,sans-serif;background:var(--tg-theme-bg-color);color:var(--tg-theme-text-color)}
.c{padding:16px}h1{font-size:17px;margin:0}.t{font-size:44px;font-weight:600;margin:4px 0}
.h{color:var(--tg-theme-hint-color);font-size:13px}.row{display:flex;gap:8px;margin-top:12px}
.d{flex:1;text-align:center;padding:8px 0;border-radius:12px;background:var(--tg-theme-secondary-bg-color)}
button{margin-top:14px;width:100%;height:40px;border:0;border-radius:12px;font:inherit;cursor:pointer;
background:var(--tg-theme-button-color);color:var(--tg-theme-button-text-color)}
</style></head><body><div class="c"><h1>Kyiv</h1><div class="t" id="t">–</div><div class="h" id="s"></div>
<div class="row" id="w"></div><button id="b">Refresh</button><div class="h" id="r" style="margin-top:8px"></div></div>
<script>
const W = window.TelegramWidget, $ = (id) => document.getElementById(id);
function draw() {
  let d = {};
  try { d = JSON.parse(W.publicData || '{}'); } catch (e) {}
  $('t').textContent = (d.now ?? '–') + '°';
  $('s').textContent = d.sky || '';
  $('w').replaceChildren(...(d.week || []).map(([day, t]) => { const e = document.createElement('div'); e.className = 'd'; e.textContent = day + ' ' + t + '°'; return e; }));
}
W.onEvent('publicDataChanged', draw);
draw();
let n = +(localStorage.getItem('refreshes') || 0);
$('b').onclick = () => W.request('refresh').then(
  (a) => { n++; localStorage.setItem('refreshes', n); $('r').textContent = (a.result || '') + ' · ' + n; },
  (e) => { $('r').textContent = e.code; });
</script></body></html>"#;

/// The shared state: the forecast as the bot writes it.
fn forecast(k: i32) -> String {
    let skies = ["Sunny, light wind", "Partly cloudy", "Light rain", "Clear and cold"];
    let now = 4 + (k * 3) % 7;
    serde_json::json!({
        "now": now,
        "sky": skies[(k as usize) % skies.len()],
        "week": [["Mon", now + 1], ["Tue", now - 1], ["Wed", now + 2], ["Thu", now]],
    })
    .to_string()
}

/// The widget message: the caption is the text the chat list and search show.
pub(super) fn message(base: Msg) -> Msg {
    let widget = WidgetInfo {
        width: 320,
        height: 250,
        html: HTML.into(),
        title: "Kyiv forecast".into(),
        public_data: Some(forecast(REFRESHES.load(Ordering::Relaxed))),
        can_query: true,
        background_query: true,
        ..WidgetInfo::default()
    };
    let text = "Your forecast, right in the chat.";
    Msg { id: ID, text: text.into(), spans: format::from_entities(text, &[], 0), widget: Some(widget), ..base }
}

pub(super) fn handle(app: &mut App, cmd: Cmd) {
    match cmd {
        Cmd::WidgetQuery { peer, id, req, .. } => {
            let k = REFRESHES.fetch_add(1, Ordering::Relaxed) + 1;
            // The bot writes the new state, then answers the request.
            app.push_event(Ev::WidgetData { peer, id, public: Some(forecast(k)), public_hash: Some(i64::from(k)), chat: None });
            app.push_event(Ev::WidgetAnswer { peer, id, req, result: Ok(Some("Updated".into())) });
        }
        // A static widget: nothing new to poll.
        Cmd::WidgetPublicData { peer, id, .. } => app.push_event(Ev::WidgetPublicData { peer, id, data: None, period: 30 }),
        _ => {}
    }
}
