//! The open chat's theme colours (`themeSettings`): its accent inside bubbles and the tone of
//! outgoing bubbles. Only bubbles read them; the chrome keeps `ACCENT`. A theme's colour keeps its
//! hue but takes the accent's brightness, so text over it reads as well as over our own blue.

use std::sync::atomic::{AtomicU32, Ordering};

use eframe::egui::Color32;

use super::ACCENT;

/// 0xRRGGBB with bit 24 set when the chat has a colour; 0 — ours.
static ACCENT_TONE: AtomicU32 = AtomicU32::new(0);
static BUBBLE_TONE: AtomicU32 = AtomicU32::new(0);

/// `ACCENT`'s luma, the brightness a theme colour is brought to.
const ACCENT_LUMA: f32 = (0.299 * 92.0 + 0.587 * 124.0 + 0.114 * 255.0) / 255.0;

/// A server colour (0xRRGGBB) with its hue kept and the accent's saturation range and brightness;
/// `None` for greys, which have no hue to keep.
pub fn theme_tone(rgb: u32) -> Option<Color32> {
    let c = [(rgb >> 16) & 0xff, (rgb >> 8) & 0xff, rgb & 0xff].map(|x| x as f32 / 255.0);
    let (max, min) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
    if max - min < 0.04 {
        return None;
    }
    let s = ((max - min) / max).clamp(0.45, 0.85);
    let full = c.map(|x| 1.0 - s * (1.0 - (x - min) / (max - min)));
    let luma = 0.299 * full[0] + 0.587 * full[1] + 0.114 * full[2];
    let v = (ACCENT_LUMA / luma).min(1.0);
    let [r, g, b] = full.map(|x| (x * v * 255.0).round() as u8);
    Some(Color32::from_rgb(r, g, b))
}

/// Sets the colours for the chat being drawn (server values, 0xRRGGBB); `None` or a grey — ours.
pub fn set_chat_theme(accent: Option<u32>, bubble: Option<u32>) {
    let pack = |c: Option<u32>| c.and_then(theme_tone).map_or(0, |c| 1 << 24 | (c.r() as u32) << 16 | (c.g() as u32) << 8 | c.b() as u32);
    let accent = pack(accent);
    ACCENT_TONE.store(accent, Ordering::Relaxed);
    BUBBLE_TONE.store(match pack(bubble) {
        0 => accent,
        b => b,
    }, Ordering::Relaxed);
}

fn unpack(v: u32) -> Option<Color32> {
    (v != 0).then(|| Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

/// The accent inside bubbles: names, quote bars, reply marks, voice buttons.
pub fn chat_accent() -> Color32 {
    unpack(ACCENT_TONE.load(Ordering::Relaxed)).unwrap_or(ACCENT)
}

/// The tint of outgoing bubbles, at `bubble_out_alpha`.
pub fn bubble_out() -> Color32 {
    unpack(BUBBLE_TONE.load(Ordering::Relaxed)).unwrap_or(ACCENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luma(c: Color32) -> f32 {
        (0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32) / 255.0
    }

    #[test]
    fn tones_keep_hue_and_take_accent_brightness() {
        assert_eq!(theme_tone(0x808080), None);
        // A pale yellow and a deep green both end up about as bright as the accent.
        for rgb in [0xfff3b0, 0x1f3f1f, 0xe0569b] {
            let t = theme_tone(rgb).unwrap();
            assert!((luma(t) - ACCENT_LUMA).abs() < 0.03, "{rgb:06x} → {t:?}");
        }
        let y = theme_tone(0xfff3b0).unwrap();
        assert!(y.r() > y.b() && y.g() > y.b());
    }
}
