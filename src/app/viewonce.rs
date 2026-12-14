//! View-once and timed photos and videos, as Telegram Desktop shows them: a blurred cover with a
//! "1" (or the timer) instead of the picture; a click opens it in the viewer or the player, and
//! once that is closed the message says the media has expired. Ours stay covered for us too.

use super::*;
use crate::backend::VIEW_ONCE;

#[derive(Default)]
pub(super) struct ViewOnce {
    opened: Vec<Opened>,
}

/// Media opened by a click.
struct Opened {
    key: (PeerId, i32),
    /// The viewer or the player has shown it (or the audio has played).
    shown: bool,
    /// A voice or round message: it plays as usual and expires when it stops.
    audio: bool,
    /// The timer, for timed photos and videos: it runs from the moment the media is shown.
    secs: Option<i32>,
    since: Option<f64>,
}

/// The "1" in a dashed ring, Telegram's view-once mark.
pub(super) fn once_mark(p: &egui::Painter, c: egui::Pos2, radius: f32, color: Color32) {
    let n = 12;
    for k in 0..n {
        let a0 = k as f32 / n as f32 * std::f32::consts::TAU;
        let a1 = a0 + std::f32::consts::TAU / n as f32 * 0.6;
        let pts: Vec<_> = (0..=4).map(|i| a0 + (a1 - a0) * i as f32 / 4.0).map(|a| c + vec2(a.cos(), a.sin()) * radius).collect();
        p.add(egui::Shape::line(pts, egui::Stroke::new(1.6, color)));
    }
    p.text(c, Align2::CENTER_CENTER, "1", FontId::proportional(radius * 1.1), color);
}

/// The cover over self-destructing media: dimmed, with the "view once" mark or the timer.
pub(super) fn cover(p: &egui::Painter, r: Rect, radius: f32, m: &Msg) {
    p.rect_filled(r, radius, Color32::from_black_alpha(90));
    let c = Rect::from_center_size(r.center() - vec2(0.0, 12.0), vec2(54.0, 54.0));
    glass::glass(p, c, Glass::tinted(27.0, Color32::BLACK, 110));
    let once = m.ttl == Some(VIEW_ONCE);
    if once {
        once_mark(p, c.center(), 14.0, glass::ON_DARK);
    } else {
        icons::draw(p, Rect::from_center_size(c.center(), vec2(24.0, 24.0)), Icon::Clock, glass::ON_DARK);
    }
    let label = match m.ttl {
        Some(VIEW_ONCE) | None => l!("Одноразовий перегляд", "View once").to_owned(),
        Some(secs) => lf!("Зникне через {secs} с після перегляду", "Disappears {secs} s after viewing"),
    };
    let g = p.layout_no_wrap(label, FontId::proportional(12.5), glass::ON_DARK);
    let chip = Rect::from_center_size(pos2(r.center().x, c.bottom() + 18.0), g.size() + vec2(16.0, 8.0));
    p.rect_filled(chip, chip.height() / 2.0, Color32::from_black_alpha(120));
    p.galley(chip.min + vec2(8.0, 4.0), g, glass::ON_DARK);
}

impl App {
    /// A click on self-destructing media: received media opens (and is marked viewed, so it
    /// expires for both sides); ours can't be opened, as in the official apps. A voice or round
    /// message plays as usual and expires once it stops.
    pub(super) fn open_view_once(&mut self, peer: PeerId, action: Action) -> Option<Action> {
        let (Action::View(id) | Action::Play(id)) = action else { return Some(action) };
        let Some(m) = self.find(peer, id) else { return Some(action) };
        let (out, audio, ttl) = (m.out, m.plays_once(), m.ttl);
        if out && !audio {
            self.toast = Some((l!("Співрозмовник зможе переглянути це один раз", "The recipient can view this once").into(), 0.0, false));
            return None;
        }
        if !out && !self.view_once.opened.iter().any(|o| o.key == (peer, id)) {
            let secs = ttl.filter(|s| *s != VIEW_ONCE && !audio);
            self.view_once.opened.push(Opened { key: (peer, id), shown: false, audio, secs, since: None });
            self.send(Cmd::MarkListened { peer, id });
        }
        Some(action)
    }

    /// Whether a click on message `id` opens self-destructing media.
    pub(super) fn is_view_once(&self, peer: PeerId, id: i32) -> bool {
        self.find(peer, id).is_some_and(|m| m.self_destructing() || m.plays_once())
    }

    /// Media closed after being shown expires; its pictures are dropped. While timed media is
    /// open its countdown runs, and it closes when the time is up.
    pub(super) fn view_once_frame(&mut self) {
        let now = self.ctx.input(|i| i.time);
        let viewer = self.viewer.as_ref().map(|v| (v.peer, v.id));
        let player = self.video.showing();
        let voice = self.playback.player.current;
        let mut gone = Vec::new();
        let mut left = None;
        let mut over = false;
        for o in &mut self.view_once.opened {
            let open = if o.audio { voice == Some(o.key) || player == Some(o.key) } else { viewer == Some(o.key) || player == Some(o.key) };
            if open {
                o.shown = true;
                if let Some(secs) = o.secs {
                    let since = *o.since.get_or_insert(now);
                    let rest = secs as f64 - (now - since);
                    left = Some(rest.max(0.0));
                    over |= rest <= 0.0;
                }
            } else if o.shown {
                gone.push(o.key);
            }
        }
        if let Some(rest) = left {
            countdown_chip(&self.ctx, rest);
            self.ctx.request_repaint_after(Duration::from_millis(250));
        }
        if over {
            self.viewer = None;
            self.close_video();
        }
        if gone.is_empty() {
            return;
        }
        self.view_once.opened.retain(|o| !gone.contains(&o.key));
        for (peer, id) in gone {
            if let Some(m) = self.find_mut(peer, id) {
                m.expire_media();
            }
            self.spoilers.forget((peer, id));
            self.textures.remove(&ImgKey::Photo(peer, id));
            self.textures.remove(&ImgKey::Full(peer, id));
        }
    }
}

/// The seconds left of timed media, in a chip at the top of the screen over the viewer.
fn countdown_chip(ctx: &egui::Context, rest: f64) {
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("view-once-countdown")));
    let secs = rest.ceil() as i32;
    let g = p.layout_no_wrap(lf!("Зникне через {secs} с", "Disappears in {secs} s"), FontId::proportional(13.5), glass::ON_DARK);
    let screen = ctx.content_rect();
    let chip = Rect::from_center_size(pos2(screen.center().x, screen.top() + 40.0), g.size() + vec2(44.0, 12.0));
    p.rect_filled(chip, chip.height() / 2.0, Color32::from_black_alpha(150));
    icons::draw(&p, Rect::from_center_size(pos2(chip.left() + 18.0, chip.center().y), vec2(16.0, 16.0)), Icon::Clock, glass::ON_DARK);
    p.galley(pos2(chip.left() + 32.0, chip.center().y - g.size().y / 2.0), g, glass::ON_DARK);
}
