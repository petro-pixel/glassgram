//! GIFs and videos in the editor: the picture being edited is one frame, and "Done" hands the same
//! edit to ffmpeg, with strokes and text as a still layer over the clip. Trimming and muting are
//! the clip's own tools.

use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::render::{self, Loaded};
use super::*;

/// Long side of an edited clip: what Telegram plays inline without a quality loss worth the size.
const OUT_PX: u32 = 1280;
/// The shortest clip the trim handles leave, in seconds.
const MIN_LEN: f32 = 0.2;

/// What ffmpeg found in the file, and its upright frame size.
#[derive(Clone, Copy)]
pub(super) struct Info {
    pub(super) size: (u32, u32),
    pub(super) duration: f32,
    pub(super) audio: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Trim {
    pub(super) start: f32,
    pub(super) end: f32,
    pub(super) duration: f32,
    pub(super) mute: bool,
}

impl Trim {
    fn full(duration: f32) -> Self {
        Self { start: 0.0, end: duration, duration, mute: false }
    }

    pub(super) fn changed(&self) -> bool {
        self.mute || self.start > 0.01 || self.end < self.duration - 0.01
    }
}

pub(in crate::app) fn is_clip(p: &Path) -> bool {
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    matches!(ext.as_str(), "gif" | "mp4" | "mov" | "m4v" | "webm" | "mkv")
}

fn is_gif(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("gif"))
}

/// Duration and audio from ffmpeg's banner: unlike ffprobe, ffmpeg is always shipped with the app.
fn parse_probe(banner: &str) -> Option<(f32, bool)> {
    let at = banner.find("Duration: ")? + "Duration: ".len();
    let mut parts = banner[at..].split(',').next()?.trim().split(':');
    let (h, m, s): (f32, f32, f32) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
    Some((h * 3600.0 + m * 60.0 + s, banner.contains("Audio: ")))
}

fn frame(path: &Path, at: f32) -> Result<RgbaImage, String> {
    let grab = |at: f32| {
        crate::platform::tool("ffmpeg")
            .args(["-nostdin", "-loglevel", "error", "-ss", &format!("{at:.3}"), "-i"])
            .arg(path)
            .args(["-frames:v", "1", "-f", "image2pipe", "-c:v", "png", "-"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .map_err(|e| e.to_string())
    };
    let mut out = grab(at)?;
    // Past the last key frame of a short clip there may be nothing to decode.
    if out.stdout.is_empty() && at > 0.0 {
        out = grab(0.0)?;
    }
    image::load_from_memory_with_format(&out.stdout, image::ImageFormat::Png).map(|i| i.to_rgba8()).map_err(|e| e.to_string())
}

/// Opens a clip for the editor: its info and a frame to work on.
pub(super) fn load(path: &Path) -> Result<Loaded, String> {
    let probe = crate::platform::tool("ffmpeg").args(["-hide_banner", "-nostdin", "-i"]).arg(path).stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
    let (duration, audio) = parse_probe(&String::from_utf8_lossy(&probe.stderr)).ok_or_else(|| l!("Не вдалося прочитати відео", "Could not read the video").to_owned())?;
    let img = frame(path, 0.0)?;
    let size = img.dimensions();
    Ok(Loaded { img: render::shrink(img), clip: Some(Info { size, duration, audio }) })
}

fn even(v: f32) -> u32 {
    ((v / 2.0).round() as u32 * 2).max(2)
}

/// Where the crop lands in the turned frame, and the output size: encoders want even sides.
fn geometry(info: &Info, edit: &Edit) -> ([u32; 4], [u32; 2]) {
    let (w, h) = if edit.rot % 2 == 1 { (info.size.1, info.size.0) } else { info.size };
    let [x0, y0, x1, y1] = edit.crop;
    let cw = even((x1 - x0) * w as f32).min(w & !1).max(2);
    let ch = even((y1 - y0) * h as f32).min(h & !1).max(2);
    let cx = ((x0 * w as f32) as u32 & !1).min(w.saturating_sub(cw));
    let cy = ((y0 * h as f32) as u32 & !1).min(h.saturating_sub(ch));
    let scale = (OUT_PX as f32 / cw.max(ch) as f32).min(1.0);
    ([cx, cy, cw, ch], [even(cw as f32 * scale), even(ch as f32 * scale)])
}

/// The filter graph: turn, straighten, crop, then blur, the still layer and (for a GIF) a palette.
fn graph(info: &Info, edit: &Edit, layer: Option<usize>, mask: Option<usize>, gif: bool) -> String {
    let ([cx, cy, cw, ch], [ow, oh]) = geometry(info, edit);
    let mut base = Vec::new();
    match edit.rot % 4 {
        1 => base.push("transpose=1".to_owned()),
        2 => base.push("hflip,vflip".to_owned()),
        3 => base.push("transpose=2".to_owned()),
        _ => {}
    }
    if edit.flip {
        base.push("hflip".to_owned());
    }
    if edit.angle != 0.0 {
        let (w, h) = if edit.rot % 2 == 1 { (info.size.1, info.size.0) } else { info.size };
        let s = render::cover_scale(w as f32, h as f32, edit.angle);
        base.push(format!("scale=ceil(iw*{s:.5}/2)*2:ceil(ih*{s:.5}/2)*2,rotate={:.5}:ow={w}:oh={h}:c=black", edit.angle.to_radians()));
    }
    base.push(format!("crop={cw}:{ch}:{cx}:{cy},scale={ow}:{oh},setsar=1"));
    let mut g = format!("[0:v]{}[base]", base.join(","));
    let mut last = "base";
    if let Some(m) = mask {
        let sigma = render::blur_sigma(ow, oh, edit.crop);
        g += &format!(";[base]split[sharp][soft];[soft]gblur=sigma={sigma:.2}[smooth];[{m}:v]format=gray[mask];[smooth][mask]alphamerge[blurred];[sharp][blurred]overlay=shortest=1[unblurred]");
        last = "unblurred";
    }
    if let Some(l) = layer {
        g += &format!(";[{last}][{l}:v]overlay=shortest=1[drawn]");
        last = "drawn";
    }
    if gif {
        g += &format!(";[{last}]split[p0][p1];[p0]palettegen=stats_mode=diff[pal];[p1][pal]paletteuse=dither=bayer:bayer_scale=3[out]");
    } else {
        g += &format!(";[{last}]format=yuv420p[out]");
    }
    g
}

/// Renders the edit of a clip into a new temporary file. `cancel`: the editor was closed.
pub(super) fn render(path: &Path, info: &Info, edit: &Edit, cancel: &Arc<AtomicBool>) -> Result<PathBuf, String> {
    let (_, [ow, oh]) = geometry(info, edit);
    let trim = edit.trim.unwrap_or(Trim::full(info.duration));
    let len = format!("{:.3}", (trim.end - trim.start).max(MIN_LEN));
    let gif = is_gif(path);
    let stem = crate::platform::safe_file_name(&path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
    let file = crate::platform::temp_file(&format!("{stem}.{}", if gif { "gif" } else { "mp4" }));
    // The still layers live only as long as ffmpeg needs them.
    let mut stills: Vec<PathBuf> = Vec::new();
    let result = (|| {
        let mut cmd = crate::platform::tool("ffmpeg");
        cmd.args(["-nostdin", "-y", "-loglevel", "error", "-ss", &format!("{:.3}", trim.start), "-t", &len, "-i"]).arg(path);
        let mut next = 1;
        let mut still = |cmd: &mut std::process::Command, save: &dyn Fn(&Path) -> Result<(), String>, name: &str| -> Result<usize, String> {
            let f = crate::platform::temp_file(name);
            stills.push(f.clone());
            save(&f)?;
            cmd.args(["-loop", "1", "-t", &len, "-i"]).arg(&f);
            next += 1;
            Ok(next - 1)
        };
        let layer = match render::layer(ow, oh, edit) {
            Some(img) => Some(still(&mut cmd, &|f| img.save_with_format(f, image::ImageFormat::Png).map_err(|e| e.to_string()), "layer.png")?),
            None => None,
        };
        let mask = match render::blur_mask(ow, oh, edit) {
            Some(img) => Some(still(&mut cmd, &|f| img.save_with_format(f, image::ImageFormat::Png).map_err(|e| e.to_string()), "mask.png")?),
            None => None,
        };
        cmd.args(["-filter_complex", &graph(info, edit, layer, mask, gif), "-map", "[out]"]);
        if gif {
            cmd.args(["-f", "gif"]);
        } else {
            if info.audio && !trim.mute {
                cmd.args(["-map", "0:a:0?", "-c:a", "aac", "-b:a", "128k"]);
            }
            cmd.args(["-crf", "23", "-preset", "veryfast", "-movflags", "+faststart"]);
        }
        let mut child = cmd.arg(&file).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
        loop {
            if cancel.load(Ordering::Relaxed) {
                let _ = child.kill();
                let _ = child.wait();
                return Err(String::new());
            }
            match child.try_wait().map_err(|e| e.to_string())? {
                Some(s) if s.success() => return Ok(()),
                Some(_) => return Err(l!("ffmpeg не зміг обробити відео", "ffmpeg could not process the video").to_owned()),
                None => std::thread::sleep(std::time::Duration::from_millis(40)),
            }
        }
    })();
    for f in stills {
        let _ = std::fs::remove_file(f);
    }
    match result {
        Ok(()) => Ok(file),
        Err(e) => {
            let _ = std::fs::remove_file(&file);
            Err(e)
        }
    }
}

fn clock(t: f32) -> String {
    let t = t.max(0.0);
    format!("{}:{:04.1}", (t / 60.0) as u32, t % 60.0)
}

impl PhotoEditor {
    /// Fills in the clip's trim when it opens for the first time.
    pub(super) fn on_clip(&mut self, info: Info) {
        self.clip = Some(info);
        self.edit.trim.get_or_insert(Trim::full(info.duration));
    }

    /// Shows the frame the trimmed clip starts on.
    fn seek(&mut self, ctx: &egui::Context, at: f32) {
        let (tx, rx) = mpsc::channel();
        let (path, ctx) = (self.source.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(frame(&path, at).map(render::shrink));
            ctx.request_repaint();
        });
        self.poster = Some(rx);
    }

    /// The trim range with its two handles, the times and the sound switch.
    pub(super) fn trim_tools(&mut self, ui: &mut Ui) {
        let (Some(info), Some(mut t)) = (self.clip, self.edit.trim) else { return };
        let width = (ui.available_width() - if info.audio { 190.0 } else { 140.0 }).max(120.0);
        let (r, _) = ui.allocate_exact_size(vec2(width, 40.0), Sense::hover());
        let line = Rect::from_center_size(r.center(), vec2(r.width() - 20.0, 6.0));
        let duration = t.duration.max(0.01);
        let x_of = |v: f32| line.left() + line.width() * (v / duration).clamp(0.0, 1.0);
        let v_of = |x: f32| ((x - line.left()) / line.width()).clamp(0.0, 1.0) * duration;
        let p = ui.painter().clone();
        p.rect_filled(line, 3.0, glass::veil(40));
        let mut moved = false;
        let mut released = false;
        for (k, start) in [(0, true), (1, false)] {
            let x = x_of(if start { t.start } else { t.end });
            let hit = Rect::from_center_size(pos2(x, r.center().y), vec2(24.0, 40.0));
            let resp = ui.interact(hit, ui.scope_id().with(("photo-editor-trim", k)), Sense::drag());
            if resp.drag_started() {
                self.push_undo();
            }
            if let Some(pos) = resp.interact_pointer_pos().filter(|_| resp.dragged()) {
                let v = v_of(pos.x);
                if start {
                    t.start = v.min(t.end - MIN_LEN).max(0.0);
                } else {
                    t.end = v.max(t.start + MIN_LEN).min(t.duration);
                }
                moved = true;
            }
            released |= resp.drag_stopped() && start;
            if resp.hovered() || resp.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
        }
        p.rect_filled(Rect::from_min_max(pos2(x_of(t.start), line.top()), pos2(x_of(t.end), line.bottom())), 3.0, ACCENT);
        for v in [t.start, t.end] {
            p.rect_filled(Rect::from_center_size(pos2(x_of(v), r.center().y), vec2(8.0, 26.0)), 4.0, ink());
        }
        if moved {
            self.edit.trim = Some(t);
        }
        if released {
            self.seek(ui.ctx(), t.start);
        }
        let label = format!("{} – {}", clock(t.start), clock(t.end));
        let (l, _) = ui.allocate_exact_size(vec2(112.0, 40.0), Sense::hover());
        ui.painter().text(l.center(), Align2::CENTER_CENTER, label, FontId::proportional(12.5), ink());
        if info.audio {
            let hint = if t.mute { l!("Увімкнути звук", "Turn sound on") } else { l!("Вимкнути звук", "Turn sound off") };
            if Self::tool(ui, "mute", if t.mute { Icon::Muted } else { Icon::Volume }, hint, true) {
                self.push_undo();
                t.mute = !t.mute;
                self.edit.trim = Some(t);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_banner() {
        let b = "Input #0, mov\n  Duration: 00:01:02.50, start: 0.0\n  Stream #0:0: Video: h264\n  Stream #0:1: Audio: aac\n";
        assert_eq!(parse_probe(b), Some((62.5, true)));
        assert_eq!(parse_probe("  Duration: 00:00:03.00, x\n Video: gif"), Some((3.0, false)));
        assert_eq!(parse_probe("Duration: N/A, bitrate"), None);
    }

    #[test]
    fn sides_stay_even_and_inside_the_frame() {
        let info = Info { size: (641, 361), duration: 1.0, audio: false };
        let edit = Edit { crop: [0.1, 0.13, 0.77, 0.91], rot: 1, ..Edit::default() };
        let ([cx, cy, cw, ch], [ow, oh]) = geometry(&info, &edit);
        assert!(cw % 2 == 0 && ch % 2 == 0 && ow % 2 == 0 && oh % 2 == 0);
        assert!(cx + cw <= 361 && cy + ch <= 641);
    }

    /// A GIF stays a GIF, cropped and trimmed.
    #[test]
    fn renders_a_gif() {
        let src = crate::platform::temp_file("clip-test.gif");
        let made = crate::platform::tool("ffmpeg")
            .args(["-nostdin", "-loglevel", "quiet", "-y", "-f", "lavfi", "-i", "testsrc2=size=160x120:rate=10", "-t", "2"])
            .arg(&src)
            .status();
        if !made.is_ok_and(|s| s.success()) {
            return;
        }
        let Loaded { clip: Some(info), .. } = load(&src).expect("load") else { panic!("no clip info") };
        let edit = Edit { crop: [0.0, 0.0, 0.5, 0.5], trim: Some(Trim { start: 0.5, end: 1.5, duration: info.duration, mute: false }), ..Edit::default() };
        let out = render(&src, &info, &edit, &Arc::new(AtomicBool::new(false))).expect("render");
        assert_eq!(out.extension().and_then(|e| e.to_str()), Some("gif"));
        assert_eq!(&std::fs::read(&out).expect("read")[..3], b"GIF");
        let Loaded { clip: Some(done), .. } = load(&out).expect("load result") else { panic!("no clip info") };
        assert_eq!(done.size, (80, 60));
        assert!((done.duration - 1.0).abs() < 0.3, "{}", done.duration);
        let _ = std::fs::remove_file(src);
        let _ = std::fs::remove_file(out);
    }

    /// The real thing, when ffmpeg is here: a trimmed, cropped, drawn and blurred clip comes out playable.
    #[test]
    fn renders_a_clip() {
        let src = crate::platform::temp_file("clip-test.mp4");
        let made = crate::platform::tool("ffmpeg")
            .args(["-nostdin", "-loglevel", "quiet", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x240:rate=10", "-f", "lavfi", "-i", "sine=frequency=440", "-t", "2", "-pix_fmt", "yuv420p", "-shortest"])
            .arg(&src)
            .status();
        if !made.is_ok_and(|s| s.success()) {
            return;
        }
        let Loaded { clip: Some(info), .. } = load(&src).expect("load") else { panic!("no clip info") };
        assert!(info.audio && (info.duration - 2.0).abs() < 0.3);
        let mut edit = Edit { crop: [0.0, 0.0, 0.5, 1.0], angle: 5.0, trim: Some(Trim { start: 0.5, end: 1.5, duration: info.duration, mute: true }), ..Edit::default() };
        edit.strokes.push(Stroke { points: vec![[0.1, 0.1], [0.4, 0.8]], color: [255, 0, 0], width: 0.03, blur: false });
        edit.strokes.push(Stroke { points: vec![[0.3, 0.1], [0.3, 0.8]], color: [0, 0, 0], width: 0.06, blur: true });
        let out = render(&src, &info, &edit, &Arc::new(AtomicBool::new(false))).expect("render");
        let Loaded { clip: Some(done), .. } = load(&out).expect("load result") else { panic!("no clip info") };
        assert_eq!(done.size, (160, 240));
        assert!(!done.audio, "muted");
        assert!((done.duration - 1.0).abs() < 0.3, "{}", done.duration);
        let _ = std::fs::remove_file(src);
        let _ = std::fs::remove_file(out);
    }
}
