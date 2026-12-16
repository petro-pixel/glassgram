//! Theme: which of light/dark is in force, Auto-Night Mode, and the live "dynamic glass" light.
//!
//! All theme changes — the manual radio, the quick day/night toggle, the Auto-Night schedule
//! crossing midnight or the hour, the desktop scheme flipping — run through one crossfade here, so
//! the switch is never an abrupt flash. The live background morphs from dark to light (the shader
//! takes a fractional `mix`), while panels and text cross at the midpoint under a short glass wash.
//! "Reduce motion" turns the crossfade off and the theme flips at once.

use eframe::egui::{self, Color32, Id, LayerId, Order, Rect};

use crate::glass;
use crate::settings::{AutoNight, Theme};

use super::App;

/// How long the crossfade lasts.
const DUR: f64 = 0.34;

/// The animated crossfade between the light and dark themes.
pub(super) struct ThemeAnim {
    /// Current position, 0 = dark … 1 = light; eased toward the target.
    mix: f32,
    /// Where we are heading (the last requested theme).
    target: bool,
    /// `mix` and time when the running crossfade began.
    start_mix: f32,
    start_t: f64,
    animating: bool,
    /// False until the first frame has set the theme without animating it.
    inited: bool,
}

impl Default for ThemeAnim {
    fn default() -> Self {
        Self { mix: 0.0, target: false, start_mix: 0.0, start_t: 0.0, animating: false, inited: false }
    }
}

impl ThemeAnim {
    /// Advance toward `want` (true = light). Returns the theme to paint this frame, the background
    /// crossfade position (0…1) and the curtain opacity (0…1) that hides the mid-point flip.
    pub(super) fn tick(&mut self, want: bool, now: f64, reduce_motion: bool) -> (bool, f32, f32) {
        let want_f = if want { 1.0 } else { 0.0 };
        if !self.inited {
            self.mix = want_f;
            self.target = want;
            self.inited = true;
        }
        if want != self.target {
            self.target = want;
            if reduce_motion {
                self.mix = want_f;
                self.animating = false;
            } else {
                self.start_mix = self.mix;
                self.start_t = now;
                self.animating = true;
            }
        }
        if self.animating {
            let p = ((now - self.start_t) / DUR).clamp(0.0, 1.0) as f32;
            // Ease in and out, so the wash swells and clears gently.
            let e = p * p * (3.0 - 2.0 * p);
            self.mix = self.start_mix + (want_f - self.start_mix) * e;
            if p >= 1.0 {
                self.mix = want_f;
                self.animating = false;
            }
        }
        let light = self.mix >= 0.5;
        // A triangle peaking at the half-way point (mix = 0.5), where panels and text flip.
        let curtain = if self.animating { (1.0 - (self.mix * 2.0 - 1.0).abs()) * 0.62 } else { 0.0 };
        (light, self.mix, curtain)
    }
}

impl App {
    /// Whether light or dark is wanted this frame, honouring Auto-Night Mode. Auto-Night overrides
    /// the manual `Theme`: `System` follows the desktop, `Scheduled` is dark through the night window.
    pub(super) fn want_light(&self, ctx: &egui::Context) -> bool {
        let system = ctx.system_theme() == Some(egui::Theme::Light);
        match self.settings.auto_night {
            AutoNight::Off => match self.settings.theme {
                Theme::Light => true,
                Theme::Dark => false,
                Theme::System => system,
            },
            AutoNight::System => system,
            AutoNight::Scheduled => !in_night(now_minutes(), self.settings.night_from, self.settings.night_to),
        }
    }

    /// The quick day/night toggle (accounts menu): flip to the opposite theme and take manual control,
    /// so the choice sticks. The frame loop animates the change.
    pub(super) fn toggle_theme(&mut self) {
        let light_now = self.want_light(&self.ctx);
        self.settings.auto_night = AutoNight::Off;
        self.settings.theme = if light_now { Theme::Dark } else { Theme::Light };
        self.settings.save();
    }

    /// Feed the glass light direction for this frame: the resting top-left tilted toward the pointer
    /// and drifting slowly, so the specular glint is alive. Frozen flat under "Reduce motion".
    pub(super) fn update_light_dir(&self, ctx: &egui::Context, rect: Rect, now: f64) {
        if self.settings.reduce_motion {
            glass::set_light_dir(glass::LIGHT_BASE);
            return;
        }
        let mut dir = glass::LIGHT_BASE;
        // Tilt toward the pointer: move the cursor right and the light comes more from the right, as
        // if the whole glass surface were tipped toward it.
        if let Some(p) = ctx.input(|i| i.pointer.latest_pos()) {
            let half = (rect.size() * 0.5).max(egui::vec2(1.0, 1.0));
            let rel = (p - rect.center()) / half; // −1…1 across the window
            dir += egui::vec2(rel.x * 0.42, rel.y * 0.26);
        }
        // A slow wobble so it never sits perfectly still, even with the pointer away.
        let t = now as f32;
        dir += egui::vec2((t * 0.27).sin() * 0.05, (t * 0.21).cos() * 0.04);
        glass::set_light_dir(dir);
    }

    /// The full-window wash that hides the instant flip of panels and text at the crossfade's peak.
    pub(super) fn paint_theme_curtain(&self, ctx: &egui::Context, rect: Rect, mix: f32, alpha: f32) {
        if alpha <= 0.0 {
            return;
        }
        // The background tone we are crossing through, so the wash blends with it.
        let top = Color32::from_rgb(16, 18, 44).lerp_to_gamma(Color32::from_rgb(238, 241, 255), mix);
        let color = Color32::from_rgba_unmultiplied(top.r(), top.g(), top.b(), (alpha * 255.0) as u8);
        let painter = ctx.layer_painter(LayerId::new(Order::Foreground, Id::unique("theme-curtain")));
        painter.rect_filled(rect, 0.0, color);
    }
}

/// Minutes since local midnight, now.
fn now_minutes() -> u16 {
    let z = jiff::Zoned::now();
    z.hour() as u16 * 60 + z.minute() as u16
}

/// Whether `m` falls in the dark window `[from, to)`; `from > to` wraps past midnight.
fn in_night(m: u16, from: u16, to: u16) -> bool {
    if from <= to { m >= from && m < to } else { m >= from || m < to }
}

#[cfg(test)]
mod tests {
    use super::in_night;

    #[test]
    fn night_window_wraps_midnight() {
        // 22:00 → 07:00.
        let (from, to) = (22 * 60, 7 * 60);
        assert!(in_night(23 * 60, from, to)); // 23:00 — night
        assert!(in_night(2 * 60, from, to)); // 02:00 — night
        assert!(!in_night(12 * 60, from, to)); // noon — day
        assert!(in_night(from, from, to)); // the edge is night
        assert!(!in_night(to, from, to)); // the far edge is day
    }

    #[test]
    fn night_window_same_day() {
        // A daytime window 09:00 → 17:00 (unusual, but must still behave).
        let (from, to) = (9 * 60, 17 * 60);
        assert!(in_night(12 * 60, from, to));
        assert!(!in_night(20 * 60, from, to));
        assert!(!in_night(6 * 60, from, to));
    }
}
