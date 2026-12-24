//! Custom emoji in message text: the fallback emoji keeps its place in the layout and the
//! picture is drawn over it once it arrives. Bubbles are free functions, so the pictures are
//! reached through the egui context rather than passed down every call.
//!
//! Animated (`.tgs`) emoji play: a thread draws the whole loop once at text size, the frames are
//! kept per document id and one small texture per emoji shows the frame of the moment. Only
//! emoji painted on screen are played, and only so many at a time; the rest keep their still.

use std::io::Read;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::sync::{Arc, Mutex};

use super::*;
use crate::format::{Span, Style};
use eframe::egui::{ColorImage, Galley, Painter, text::CCursor, text::LayoutJob};

#[derive(Default)]
struct Shelf {
    /// Pictures by document id. Tiny, so they stay outside the texture budget.
    tex: HashMap<i64, TextureHandle>,
    /// Ids drawn this frame without a picture.
    wanted: HashSet<i64>,
    /// Ids already asked for: they are not asked again.
    asked: HashSet<i64>,
    /// `.tgs` / `.webm` files of animated emoji by document id.
    files: HashMap<i64, PathBuf>,
    /// Emoji being played.
    anims: HashMap<i64, Anim>,
    /// Animated emoji painted on screen this frame.
    seen: HashSet<i64>,
    /// Files that could not be drawn: they stay still.
    broken: HashSet<i64>,
    /// Playing is allowed (autoplay and looping on, "reduce motion" off).
    motion: bool,
    /// `.tgs` files of standard reaction animations, keyed by VS16-stripped emoji.
    react_files: HashMap<String, PathBuf>,
    /// Decoded frames of standard reactions (bounded to `MAX_REACT_CACHE`).
    react_frames: HashMap<String, Vec<Arc<ColorImage>>>,
    /// Reactions currently decoding on a background thread.
    react_rx: HashMap<String, Receiver<Vec<Arc<ColorImage>>>>,
    /// Reactions whose `.tgs` failed to decode.
    react_broken: HashSet<String>,
    /// Active one-shot reaction bursts over reaction chips.
    bursts: Vec<ReactionBurst>,
}

/// Frames per second of a played emoji, and the longest loop drawn (Telegram's are up to 3 s).
const FPS: f64 = 30.0;
const MAX_SECS: f64 = 3.0;
/// Maximum reaction burst animation duration in seconds.
const REACT_MAX_SECS: f64 = 2.0;
/// Pixel size of decoded standard reaction bursts.
const REACT_SIDE: usize = 64;
/// Maximum cached standard reaction animations.
const MAX_REACT_CACHE: usize = 12;
/// Emoji played at once; beyond it the others stay still. 24 loops of 90 frames at 48 px ≈ 20 MB.
const MAX_ANIMS: usize = 24;
/// Frames of an emoji off screen this long are dropped.
const KEEP_SECS: f64 = 10.0;

struct ReactionBurst {
    msg_id: i32,
    emoji: String,
    started: f64,
    tex: Option<TextureHandle>,
    shown: usize,
}

/// Splits raw RGBA byte output into at most `max_frames` square images of `side × side`.
fn split_rgba_frames(bytes: &[u8], side: usize, max_frames: usize) -> Vec<Arc<ColorImage>> {
    let frame_bytes = side.saturating_mul(side).saturating_mul(4);
    if frame_bytes == 0 || max_frames == 0 {
        return Vec::new();
    }
    bytes.chunks_exact(frame_bytes).take(max_frames).map(|chunk| Arc::new(ColorImage::from_rgba_unmultiplied([side, side], chunk))).collect()
}

/// Decodes up to `MAX_SECS` of a `.webm` custom emoji via `ffmpeg` into RGBA frames.
fn decode_webm(path: &PathBuf, side: usize) -> Option<Vec<Arc<ColorImage>>> {
    let max_frames = (MAX_SECS * FPS).ceil() as usize;
    let max_bytes = (max_frames * side * side * 4) as u64;
    let vf = format!("fps=30,scale={side}:{side}:force_original_aspect_ratio=decrease,pad={side}:{side}:(ow-iw)/2:(oh-ih)/2:color=0x00000000");
    let mut child = crate::platform::tool("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-t", "3", "-vf", &vf, "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    let mut raw = Vec::new();
    if let Some(stdout) = child.stdout.take() {
        let _ = stdout.take(max_bytes).read_to_end(&mut raw);
    }
    let _ = child.wait();
    let frames = split_rgba_frames(&raw, side, max_frames);
    (!frames.is_empty()).then_some(frames)
}

fn decode_tgs(path: &PathBuf, side: usize, max_secs: f64) -> Option<Vec<Arc<ColorImage>>> {
    let data = std::fs::read(path).ok()?;
    let mut anim = crate::lottie::Lottie::load(&data, side as u16).ok()?;
    let count = ((anim.duration().min(max_secs) * FPS).ceil() as usize).max(1);
    let frames: Vec<Arc<ColorImage>> = (0..count)
        .map(|k| Arc::new(ColorImage::from_rgba_unmultiplied([side, side], &anim.frame(k as f64 / FPS))))
        .collect();
    (!frames.is_empty()).then_some(frames)
}

struct Anim {
    /// The drawing thread's single answer: the whole loop.
    rx: Option<Receiver<Vec<Arc<ColorImage>>>>,
    frames: Vec<Arc<ColorImage>>,
    tex: Option<TextureHandle>,
    shown: usize,
    started: f64,
    seen_at: f64,
}

impl Anim {
    fn start(path: PathBuf, side: usize, now: f64) -> Self {
        let (tx, rx) = sync_channel(1);
        std::thread::spawn(move || {
            let is_webm = path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("webm"));
            let frames = if is_webm { decode_webm(&path, side) } else { decode_tgs(&path, side, MAX_SECS) };
            if let Some(frames) = frames {
                let _ = tx.send(frames);
            }
        });
        Self { rx: Some(rx), frames: Vec::new(), tex: None, shown: usize::MAX, started: now, seen_at: now }
    }

    /// Shows the frame of the moment; `false`: the file could not be drawn.
    fn advance(&mut self, ctx: &egui::Context, id: i64, now: f64) -> bool {
        if let Some(rx) = &self.rx {
            match rx.try_recv() {
                Ok(frames) => {
                    self.frames = frames;
                    self.rx = None;
                    self.started = now;
                }
                Err(TryRecvError::Empty) => return true,
                Err(TryRecvError::Disconnected) => return false,
            }
        }
        if self.frames.is_empty() {
            return false;
        }
        let k = ((now - self.started) * FPS) as usize % self.frames.len();
        if k != self.shown {
            self.shown = k;
            let img = self.frames[k].clone();
            match &mut self.tex {
                Some(t) => t.set(img, TextureOptions::LINEAR),
                None => self.tex = Some(ctx.load_texture(format!("emoji-anim{id}"), img, TextureOptions::LINEAR)),
            }
        }
        true
    }
}

/// Shared with the painting code through `ctx.data`.
#[derive(Clone, Default)]
pub(super) struct CustomEmoji(Arc<Mutex<Shelf>>);

fn slot() -> egui::Id {
    egui::Id::unique("custom-emoji-shelf")
}

impl CustomEmoji {
    fn of(ctx: &egui::Context) -> Option<Self> {
        ctx.data(|d| d.get_temp::<Self>(slot()))
    }

    /// Keeps a picture that came for a custom emoji.
    pub(super) fn on_image(&self, key: ImgKey, tex: &TextureHandle) {
        if let ImgKey::Emoji(id) = key
            && let Ok(mut s) = self.0.lock()
        {
            s.tex.insert(id, tex.clone());
        }
    }

    /// Keeps the file of an animated emoji, to play it once its still picture is shown.
    pub(super) fn on_file(&self, id: i64, path: PathBuf) {
        if let Ok(mut s) = self.0.lock() {
            s.files.insert(id, path);
        }
    }

    /// Keeps the `.tgs` file of a standard reaction animation.
    pub(super) fn on_reaction_file(&self, emoji: String, path: PathBuf) {
        let key = crate::backend::norm_reaction(&emoji);
        if let Ok(mut s) = self.0.lock() {
            s.react_files.insert(key.clone(), path.clone());
            if !s.react_frames.contains_key(&key) && !s.react_rx.contains_key(&key) && !s.react_broken.contains(&key) {
                let (tx, rx) = sync_channel(1);
                s.react_rx.insert(key, rx);
                std::thread::spawn(move || {
                    if let Some(frames) = decode_tgs(&path, REACT_SIDE, REACT_MAX_SECS) {
                        let _ = tx.send(frames);
                    }
                });
            }
        }
    }

    /// Starts a one-shot animation burst over a standard reaction chip.
    pub(super) fn trigger_reaction(&self, msg_id: i32, emoji: &str, now: f64) {
        let key = crate::backend::norm_reaction(emoji);
        if let Ok(mut s) = self.0.lock() {
            if !s.motion {
                return;
            }
            if !s.react_frames.contains_key(&key)
                && !s.react_rx.contains_key(&key)
                && !s.react_broken.contains(&key)
                && let Some(path) = s.react_files.get(&key).cloned()
            {
                let (tx, rx) = sync_channel(1);
                s.react_rx.insert(key.clone(), rx);
                std::thread::spawn(move || {
                    if let Some(frames) = decode_tgs(&path, REACT_SIDE, REACT_MAX_SECS) {
                        let _ = tx.send(frames);
                    }
                });
            }
            s.bursts.retain(|b| !(b.msg_id == msg_id && b.emoji == key));
            s.bursts.push(ReactionBurst { msg_id, emoji: key, started: now, tex: None, shown: usize::MAX });
        }
    }

    /// Whether a `.tgs` file for this standard reaction is already cached in memory.
    pub(super) fn has_reaction_file(&self, emoji: &str) -> bool {
        let key = crate::backend::norm_reaction(emoji);
        self.0.lock().ok().is_some_and(|s| s.react_files.contains_key(&key))
    }

    fn texture(&self, id: i64) -> Option<egui::TextureId> {
        let mut s = self.0.lock().ok()?;
        let still = s.tex.get(&id).map(|t| t.id());
        if still.is_none() {
            s.wanted.insert(id);
        }
        let playing = s.anims.get(&id).filter(|_| s.motion).and_then(|a| a.tex.as_ref()).map(|t| t.id());
        playing.or(still)
    }

    /// The emoji is painted on screen: an animated one gets played.
    fn seen(&self, id: i64) {
        if let Ok(mut s) = self.0.lock()
            && s.files.contains_key(&id)
        {
            s.seen.insert(id);
        }
    }

    /// Once a frame: publishes itself for the painting code and returns ids to ask for.
    fn frame(&self, ctx: &egui::Context, motion: bool) -> Vec<i64> {
        ctx.data_mut(|d| d.insert_temp(slot(), self.clone()));
        let Ok(mut s) = self.0.lock() else { return Vec::new() };
        s.motion = motion;
        let seen = std::mem::take(&mut s.seen);
        if motion {
            let now = ctx.input(|i| i.time);
            // Text size (15 pt, drawn a little larger) in pixels.
            let side = ((24.0 * ctx.pixels_per_point()).ceil() as usize).clamp(16, 64);
            let Shelf { tex, files, anims, broken, .. } = &mut *s;
            for id in seen {
                // The still picture first: it also means the file is on disk.
                if broken.contains(&id) || !tex.contains_key(&id) {
                    continue;
                }
                if !anims.contains_key(&id) {
                    if anims.len() >= MAX_ANIMS {
                        continue;
                    }
                    let Some(path) = files.get(&id) else { continue };
                    anims.insert(id, Anim::start(path.clone(), side, now));
                }
                if let Some(a) = anims.get_mut(&id) {
                    a.seen_at = now;
                    if !a.advance(ctx, id, now) {
                        anims.remove(&id);
                        broken.insert(id);
                    }
                }
            }
            anims.retain(|_, a| now - a.seen_at < KEEP_SECS);
            let done: Vec<String> = s
                .react_rx
                .iter()
                .filter_map(|(k, rx)| match rx.try_recv() {
                    Ok(frames) => Some((k.clone(), Some(frames))),
                    Err(TryRecvError::Disconnected) => Some((k.clone(), None)),
                    Err(TryRecvError::Empty) => None,
                })
                .collect::<Vec<_>>()
                .into_iter()
                .map(|(k, res)| {
                    match res {
                        Some(frames) => {
                            if s.react_frames.len() >= MAX_REACT_CACHE
                                && let Some(drop_key) = s.react_frames.keys().next().cloned()
                            {
                                s.react_frames.remove(&drop_key);
                            }
                            s.react_frames.insert(k.clone(), frames);
                        }
                        None => {
                            s.react_broken.insert(k.clone());
                        }
                    }
                    k
                })
                .collect();
            for k in done {
                s.react_rx.remove(&k);
            }
            let Shelf { bursts, react_frames, react_broken, .. } = &mut *s;
            bursts.retain(|b| {
                if let Some(frames) = react_frames.get(&b.emoji) {
                    (now - b.started) * FPS < frames.len() as f64
                } else {
                    !react_broken.contains(&b.emoji) && now - b.started < 4.0
                }
            });
            if !s.bursts.is_empty() {
                ctx.request_repaint();
            }
        } else {
            s.anims.clear();
            s.bursts.clear();
        }
        let wanted = std::mem::take(&mut s.wanted);
        let Shelf { tex, asked, .. } = &mut *s;
        wanted.into_iter().filter(|id| !tex.contains_key(id) && asked.insert(*id)).collect()
    }

    /// An account switch: another account may not see the same documents.
    pub(super) fn clear(&self) {
        if let Ok(mut s) = self.0.lock() {
            *s = Shelf::default();
        }
    }
}

impl App {
    /// Asks the backend for the custom emoji drawn without a picture last frame.
    pub(super) fn custom_emoji_frame(&mut self, ctx: &egui::Context) {
        let s = &self.settings;
        let motion = s.autoplay && s.loop_stickers && !s.reduce_motion;
        let ids = self.custom_emoji.frame(ctx, motion);
        // The lock is released before sending: the demo answers inside `send`.
        if !ids.is_empty() {
            self.send(Cmd::LoadCustomEmoji(ids));
        }
    }
}

/// Spans of custom emoji that should show a picture (not under a hidden spoiler).
fn emoji_spans(spans: &[Span], revealed: bool) -> impl Iterator<Item = (&Span, i64)> {
    spans.iter().filter_map(move |s| {
        let id = s.emoji_id()?;
        let hidden = !revealed && spans.iter().any(|o| o.style == Style::Spoiler && o.start < s.end && s.start < o.end);
        (!hidden).then_some((s, id))
    })
}

/// Hides the fallback glyphs of custom emoji that already have pictures, keeping their width so
/// nothing shifts when the picture lands or while editing.
pub(crate) fn hide_in_job(ctx: &egui::Context, job: &mut LayoutJob, spans: &[Span], revealed: bool) {
    let Some(shelf) = CustomEmoji::of(ctx) else { return };
    let hide: Vec<(usize, usize)> = emoji_spans(spans, revealed).filter(|(_, id)| shelf.texture(*id).is_some()).map(|(s, _)| (s.start, s.end)).collect();
    if hide.is_empty() {
        return;
    }
    // `LayoutJob::append` merges neighbours of the same format, so the emoji usually share a
    // section with the text around them: cut the sections at the emoji edges.
    let mut out = Vec::with_capacity(job.sections.len() + hide.len() * 2);
    for sec in std::mem::take(&mut job.sections) {
        let (a, b) = (sec.byte_range.start.0, sec.byte_range.end.0);
        let mut cuts: Vec<usize> = hide.iter().flat_map(|h| [h.0, h.1]).filter(|c| *c > a && *c < b).collect();
        cuts.extend([a, b]);
        cuts.sort_unstable();
        cuts.dedup();
        for (i, w) in cuts.windows(2).enumerate() {
            let mut piece = sec.clone();
            piece.byte_range = egui::text::ByteIndex(w[0])..egui::text::ByteIndex(w[1]);
            if i > 0 {
                piece.leading_space = 0.0;
            }
            if hide.iter().any(|h| h.0 <= w[0] && w[1] <= h.1) {
                piece.format.color = Color32::TRANSPARENT;
            }
            out.push(piece);
        }
    }
    job.sections = out;
}

/// Lays out text whose custom emoji already have pictures: their fallback text turns invisible
/// but keeps its width, so nothing moves when the picture lands.
pub(super) fn galley(p: &Painter, mut job: LayoutJob, spans: &[Span], revealed: bool) -> Arc<Galley> {
    hide_in_job(p.ctx(), &mut job, spans, revealed);
    p.layout_job(job)
}

/// Draws custom emoji pictures over an editable field's galley.
pub(crate) fn paint_in_field(p: &Painter, galley: &Galley, origin: egui::Pos2, text: &str, spans: &[Span]) {
    paint(p, galley, origin, text, spans, true);
}

/// A one-line chat list preview with its custom emoji, cut with "…" at `width`.
pub(super) fn preview(p: &Painter, at: egui::Pos2, text: &str, spans: &[Span], size: f32, color: Color32, width: f32) {
    let mut job = LayoutJob::single_section(text.to_owned(), egui::TextFormat::simple(egui::FontId::proportional(size), color));
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(10.0));
    let g = galley(p, job, spans, false);
    p.galley(at, g.clone(), color);
    // Past the cut there is no glyph to stand on; the "…" takes the last place of the row.
    let shown = g.rows.iter().map(|r| r.char_count_excluding_newline().0).sum::<usize>() - g.elided as usize;
    let fits: Vec<Span> = spans.iter().filter(|s| text.get(..s.end).is_some_and(|t| t.chars().count() <= shown)).cloned().collect();
    paint(p, &g, at, text, &fits, false);
}

/// Draws one custom emoji in a square (emoji statuses); a missing picture is asked for.
pub(crate) fn paint_id(p: &Painter, id: i64, rect: Rect) {
    paint_tinted(p, id, rect, Color32::WHITE);
}

/// The same in a tint: background patterns are one-colour emoji drawn faintly.
pub(super) fn paint_tinted(p: &Painter, id: i64, rect: Rect, tint: Color32) {
    let Some(shelf) = CustomEmoji::of(p.ctx()) else { return };
    let Some(tex) = shelf.texture(id) else { return };
    if p.clip_rect().intersects(rect) {
        shelf.seen(id);
        p.image(tex, rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tint);
    }
}

/// A custom emoji in a chip (reactions, Saved Messages tags): a faint dot holds its place until
/// the picture arrives, since there is no fallback emoji to show.
pub(super) fn paint_chip(p: &Painter, id: i64, rect: Rect) {
    if CustomEmoji::of(p.ctx()).is_some_and(|s| s.texture(id).is_none()) {
        p.circle_filled(rect.center(), rect.width() * 0.4, glass::veil(40));
    }
    paint_id(p, id, rect);
}

/// Draws a one-shot animated `.tgs` burst over a standard reaction chip when active.
pub(super) fn paint_reaction_burst(p: &Painter, msg_id: i32, emoji: &str, chip: Rect) {
    let Some(shelf) = CustomEmoji::of(p.ctx()) else { return };
    let key = crate::backend::norm_reaction(emoji);
    let now = p.ctx().input(|i| i.time);
    let Ok(mut s) = shelf.0.lock() else { return };
    if !s.motion {
        return;
    }
    let Some(frames) = s.react_frames.get(&key).cloned() else { return };
    let Some(burst) = s.bursts.iter_mut().find(|b| b.msg_id == msg_id && b.emoji == key) else { return };
    let k = ((now - burst.started).max(0.0) * FPS) as usize;
    if k >= frames.len() {
        return;
    }
    if k != burst.shown {
        burst.shown = k;
        let img = frames[k].clone();
        match &mut burst.tex {
            Some(t) => t.set(img, TextureOptions::LINEAR),
            None => burst.tex = Some(p.ctx().load_texture(format!("react-burst-{msg_id}-{key}"), img, TextureOptions::LINEAR)),
        }
    }
    if let Some(tex) = &burst.tex {
        let progress = k as f32 / frames.len().max(1) as f32;
        let alpha = if progress > 0.8 { ((1.0 - progress) / 0.2 * 255.0) as u8 } else { 255 };
        let center = pos2(chip.left() + 18.0, chip.center().y);
        let r = Rect::from_center_size(center, egui::Vec2::splat(48.0));
        p.image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::from_white_alpha(alpha));
    }
}

#[cfg(test)]
mod tests {
    use super::split_rgba_frames;

    #[test]
    fn norm_reaction_strips_vs16() {
        assert_eq!(crate::backend::norm_reaction("❤️"), "❤");
        assert_eq!(crate::backend::norm_reaction("👍"), "👍");
    }

    #[test]
    fn split_rgba_frames_caps_and_drops_partial() {
        let side = 2;
        let frame_bytes = side * side * 4;
        let data = vec![200u8; frame_bytes * 4 + 5];
        let frames = split_rgba_frames(&data, side, 3);
        assert_eq!(frames.len(), 3);
        assert_eq!(frames[0].size, [2, 2]);
        assert!(split_rgba_frames(&data, 0, 3).is_empty());
        assert!(split_rgba_frames(&data, side, 0).is_empty());
    }
}

/// Draws the pictures of custom emoji over a galley painted at `origin`.
pub(super) fn paint(p: &Painter, galley: &Galley, origin: egui::Pos2, text: &str, spans: &[Span], revealed: bool) {
    let Some(shelf) = CustomEmoji::of(p.ctx()) else { return };
    for (s, id) in emoji_spans(spans, revealed) {
        let Some(tex) = shelf.texture(id) else { continue };
        let (Some(head), Some(tail)) = (text.get(..s.start), text.get(..s.end)) else { continue };
        let a = galley.pos_from_cursor(CCursor::new(head.chars().count()));
        let b = galley.pos_from_cursor(CCursor::new(tail.chars().count()));
        // The fallback emoji's box; a span split across rows is drawn at its start.
        let width = if (a.min.y - b.min.y).abs() < 1.0 { b.min.x - a.min.x } else { a.height() };
        let side = a.height().min(width.max(a.height() * 0.8)) * 1.05;
        let center = origin + vec2(a.min.x + width / 2.0, a.center().y);
        let r = Rect::from_center_size(center, vec2(side, side));
        if p.clip_rect().intersects(r) {
            shelf.seen(id);
            p.image(tex, r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
    }
}
