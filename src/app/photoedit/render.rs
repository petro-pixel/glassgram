//! The photo editor's picture work off the UI thread: decoding with the camera's EXIF turn applied,
//! text drawn on the CPU (so the preview and the result are one picture) and the final render:
//! turn, mirror, straighten, crop, then blur, the strokes and text over the photo.

use std::path::{Path, PathBuf};
use eframe::egui::ColorImage;
use image::{DynamicImage, GrayImage, ImageDecoder, RgbaImage};
use vello_cpu::kurbo::{self, BezPath, Cap, Circle, Join, RoundedRect, Shape as _};
use vello_cpu::peniko::{Blob, Color, FontData};
use vello_cpu::{Pixmap, RenderContext, Resources};
use super::{Edit, Font, Stroke, TextItem, TextStyle, clip};

/// Long side of the result: the upload compresses photos to the same size anyway.
const OUT_PX: u32 = 2560;
/// Long side of the editor's preview.
const PREVIEW_PX: u32 = 1600;

/// Opens a picture upright: phones store portrait photos sideways with an EXIF turn.
fn open(path: &Path) -> Result<DynamicImage, String> {
    let mut dec = image::ImageReader::open(path).map_err(|e| e.to_string())?.with_guessed_format().map_err(|e| e.to_string())?.into_decoder().map_err(|e| e.to_string())?;
    let orientation = dec.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = DynamicImage::from_decoder(dec).map_err(|e| e.to_string())?;
    img.apply_orientation(orientation);
    Ok(img)
}

/// What the editor opens: the picture to work on and, for a GIF or video, what ffmpeg found.
pub(super) struct Loaded {
    pub(super) img: RgbaImage,
    pub(super) clip: Option<clip::Info>,
}

/// The preview the editor works on.
pub(super) fn preview(path: &Path) -> Result<Loaded, String> {
    Ok(Loaded { img: shrink(open(path)?.to_rgba8()), clip: None })
}

pub(super) fn shrink(img: RgbaImage) -> RgbaImage {
    if img.width().max(img.height()) > PREVIEW_PX { DynamicImage::ImageRgba8(img).thumbnail(PREVIEW_PX, PREVIEW_PX).to_rgba8() } else { img }
}

/// How much a picture grows when turned by `deg`, so that its frame has no empty corners.
pub(super) fn cover_scale(w: f32, h: f32, deg: f32) -> f32 {
    let (s, c) = deg.abs().to_radians().sin_cos();
    ((w * c + h * s) / w).max((w * s + h * c) / h)
}

/// Where a point of the straightened frame (0..1) samples the picture under it.
pub(super) fn straight_uv(p: [f32; 2], [w, h]: [f32; 2], deg: f32) -> [f32; 2] {
    if deg == 0.0 {
        return p;
    }
    let (x, y) = ((p[0] - 0.5) * w, (p[1] - 0.5) * h);
    let k = cover_scale(w, h, deg);
    let (s, c) = deg.to_radians().sin_cos();
    [(x * c + y * s) / k / w + 0.5, (y * c - x * s) / k / h + 0.5]
}

/// The picture straightened by `deg`, same size, sampled bilinearly.
fn straighten(img: &RgbaImage, deg: f32) -> RgbaImage {
    let (w, h) = img.dimensions();
    let size = [w as f32, h as f32];
    RgbaImage::from_fn(w, h, |x, y| {
        let uv = straight_uv([(x as f32 + 0.5) / size[0], (y as f32 + 0.5) / size[1]], size, deg);
        let (fx, fy) = ((uv[0] * size[0] - 0.5).clamp(0.0, size[0] - 1.0), (uv[1] * size[1] - 0.5).clamp(0.0, size[1] - 1.0));
        let (x0, y0) = (fx as u32, fy as u32);
        let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
        let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
        let (a, b, c, d) = (img.get_pixel(x0, y0).0, img.get_pixel(x1, y0).0, img.get_pixel(x0, y1).0, img.get_pixel(x1, y1).0);
        image::Rgba(std::array::from_fn(|k| {
            let top = a[k] as f32 * (1.0 - tx) + b[k] as f32 * tx;
            let bottom = c[k] as f32 * (1.0 - tx) + d[k] as f32 * tx;
            (top * (1.0 - ty) + bottom * ty).round() as u8
        }))
    })
}

/// How soft the blur brush is: a share of the whole picture's long side, so the preview matches the result.
const BLUR: f32 = 0.012;

/// The blur's sigma in pixels for an output of `ow`×`oh` showing `crop` of the picture.
pub(super) fn blur_sigma(ow: u32, oh: u32, crop: [f32; 4]) -> f32 {
    let [x0, y0, x1, y1] = crop;
    (ow as f32 / (x1 - x0).max(1e-3)).max(oh as f32 / (y1 - y0).max(1e-3)) * BLUR
}

/// The turned preview, blurred. Done small: a blur has no detail to lose and this runs on the UI thread.
pub(super) fn blurred_preview(base: &RgbaImage, rot: u8, flip: bool) -> RgbaImage {
    const SIDE: u32 = 640;
    let turned = turn(base, rot, flip);
    let (w, h) = turned.dimensions();
    let scale = (SIDE as f32 / w.max(h) as f32).min(1.0);
    let (sw, sh) = (((w as f32 * scale) as u32).max(1), ((h as f32 * scale) as u32).max(1));
    let small = image::imageops::resize(&turned, sw, sh, image::imageops::FilterType::Triangle);
    image::imageops::fast_blur(&small, sw.max(sh) as f32 * BLUR)
}

/// `rot` quarter turns clockwise, then a mirror: the order `Edit` keeps them in.
pub(super) fn turn(img: &RgbaImage, rot: u8, flip: bool) -> RgbaImage {
    use image::imageops;
    let turned = match rot % 4 {
        1 => imageops::rotate90(img),
        2 => imageops::rotate180(img),
        3 => imageops::rotate270(img),
        _ => img.clone(),
    };
    if flip { imageops::flip_horizontal(&turned) } else { turned }
}

/// Renders the edit of `path` into a new temporary file: PNG when the picture has transparency, JPEG otherwise.
pub(super) fn render(path: &Path, edit: &Edit) -> Result<PathBuf, String> {
    let src = open(path)?;
    let alpha = src.color().has_alpha();
    let mut img = turn(&src.to_rgba8(), edit.rot, edit.flip);
    drop(src);
    if edit.angle != 0.0 {
        img = straighten(&img, edit.angle);
    }
    let (w, h) = img.dimensions();
    let [x0, y0, x1, y1] = edit.crop;
    let px = |v: f32, n: u32| ((v.clamp(0.0, 1.0) * n as f32).round() as u32).min(n);
    let (cx, cy) = (px(x0, w).min(w - 1), px(y0, h).min(h - 1));
    let (cw, ch) = (px(x1, w).saturating_sub(cx).max(1), px(y1, h).saturating_sub(cy).max(1));
    let mut out = DynamicImage::ImageRgba8(image::imageops::crop_imm(&img, cx, cy, cw, ch).to_image());
    drop(img);
    if cw.max(ch) > OUT_PX {
        out = out.resize(OUT_PX, OUT_PX, image::imageops::FilterType::Triangle);
    }
    let mut rgba = out.to_rgba8();
    overlay(&mut rgba, edit);
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let stem = crate::platform::safe_file_name(&stem);
    let file = crate::platform::temp_file(&format!("{stem}.{}", if alpha { "png" } else { "jpg" }));
    if alpha {
        rgba.save_with_format(&file, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    } else {
        let rgb = DynamicImage::ImageRgba8(rgba).to_rgb8();
        let f = std::fs::File::create(&file).map_err(|e| e.to_string())?;
        image::codecs::jpeg::JpegEncoder::new_with_quality(std::io::BufWriter::new(f), 92).encode_image(&rgb).map_err(|e| e.to_string())?;
    }
    Ok(file)
}

/// Blurs under the blur strokes, then draws the other strokes and the text.
fn overlay(rgba: &mut RgbaImage, edit: &Edit) {
    let (ow, oh) = rgba.dimensions();
    if let Some(mask) = blur_mask(ow, oh, edit) {
        let soft = image::imageops::fast_blur(&*rgba, blur_sigma(ow, oh, edit.crop));
        for ((dst, s), m) in rgba.pixels_mut().zip(soft.pixels()).zip(mask.pixels()) {
            let a = m.0[0] as u32;
            dst.0 = std::array::from_fn(|k| ((s.0[k] as u32 * a + dst.0[k] as u32 * (255 - a)) / 255) as u8);
        }
    }
    let Some(top) = layer(ow, oh, edit) else { return };
    for (dst, o) in rgba.pixels_mut().zip(top.pixels()) {
        let a = o.0[3] as u32;
        if a == 0 {
            continue;
        }
        let mix = |s: u8, d: u8| ((s as u32 * a + d as u32 * (255 - a)) / 255) as u8;
        dst.0 = [mix(o.0[0], dst.0[0]), mix(o.0[1], dst.0[1]), mix(o.0[2], dst.0[2]), (a + dst.0[3] as u32 * (255 - a) / 255) as u8];
    }
}

/// Draws onto a transparent `ow`×`oh` canvas showing the edit's crop.
fn canvas(ow: u32, oh: u32, edit: &Edit, draw: impl FnOnce(&mut RenderContext, &mut Resources, &dyn Fn([f32; 2]) -> kurbo::Point, f64)) -> Pixmap {
    let [x0, y0, x1, y1] = edit.crop.map(|v| v as f64);
    // Positions are fractions of the whole turned picture; the output shows only the crop.
    let (tw, th) = (ow as f64 / (x1 - x0).max(1e-6), oh as f64 / (y1 - y0).max(1e-6));
    let map = move |p: [f32; 2]| kurbo::Point::new((p[0] as f64 - x0) * tw, (p[1] as f64 - y0) * th);
    let mut ctx = RenderContext::new(ow as u16, oh as u16);
    let mut res = Resources::new();
    draw(&mut ctx, &mut res, &map, tw.max(th));
    let mut target = Pixmap::new(ow as u16, oh as u16);
    ctx.flush();
    ctx.render(&mut target, &mut res);
    target
}

/// The strokes and text alone, on transparency. `None`: there are none.
pub(super) fn layer(ow: u32, oh: u32, edit: &Edit) -> Option<RgbaImage> {
    let texts = || edit.texts.iter().filter(|t| !t.text.trim().is_empty());
    if !edit.strokes.iter().any(|s| !s.blur) && texts().next().is_none() {
        return None;
    }
    let target = canvas(ow, oh, edit, |ctx, res, map, long| {
        for s in edit.strokes.iter().filter(|s| !s.blur) {
            stroke(ctx, s, map, long);
        }
        for t in texts() {
            if let Some(lay) = layout(t, t.size as f64 * long) {
                paint_text(ctx, res, &lay, t, map(t.pos));
            }
        }
    });
    let raw: Vec<u8> = target.take_unpremultiplied().into_iter().flat_map(|p| [p.r, p.g, p.b, p.a]).collect();
    RgbaImage::from_raw(ow, oh, raw)
}

/// Where the blur brush went, as coverage. `None`: nowhere.
pub(super) fn blur_mask(ow: u32, oh: u32, edit: &Edit) -> Option<GrayImage> {
    if !edit.strokes.iter().any(|s| s.blur) {
        return None;
    }
    let target = canvas(ow, oh, edit, |ctx, _, map, long| {
        for s in edit.strokes.iter().filter(|s| s.blur) {
            stroke(ctx, &Stroke { color: [255, 255, 255], ..s.clone() }, map, long);
        }
    });
    let raw: Vec<u8> = target.take_unpremultiplied().into_iter().map(|p| p.a).collect();
    GrayImage::from_raw(ow, oh, raw)
}

fn rgb([r, g, b]: [u8; 3]) -> Color {
    Color::from_rgb8(r, g, b)
}

fn stroke(ctx: &mut RenderContext, s: &Stroke, map: &dyn Fn([f32; 2]) -> kurbo::Point, long: f64) {
    let w = (s.width as f64 * long).max(1.0);
    ctx.set_paint(rgb(s.color));
    let Some((first, rest)) = s.points.split_first() else { return };
    if rest.is_empty() {
        ctx.fill_path(&Circle::new(map(*first), w / 2.0).to_path(0.1));
        return;
    }
    let mut path = BezPath::new();
    path.move_to(map(*first));
    for p in rest {
        path.line_to(map(*p));
    }
    ctx.set_stroke(kurbo::Stroke::new(w).with_caps(Cap::Round).with_join(Join::Round));
    ctx.stroke_path(&path);
}

/// Text laid out at a font size in pixels: the lines' outlines and the box around them.
pub(super) struct Layout {
    lines: Vec<(BezPath, f64)>,
    text_w: f64,
    px: f64,
    /// The whole box, padding included: what a chip fills and a click hits.
    pub(super) size: kurbo::Size,
}

const LINE: f64 = 1.22;

fn pad(px: f64) -> f64 {
    px * 0.32
}

/// The colour font's glyph of a one-glyph emoji (an optional emoji-style selector aside).
pub(super) fn emoji_glyph(emoji: &str) -> Option<u16> {
    let mut chars = emoji.chars().filter(|c| *c != '\u{fe0f}');
    let (c, None) = (chars.next()?, chars.next()) else { return None };
    let face = ttf_parser::Face::parse(crate::format::NOTO_COLOR_EMOJI, 0).ok()?;
    face.glyph_index(c).map(|g| g.0)
}

pub(super) fn layout(t: &TextItem, px: f64) -> Option<Layout> {
    if t.font == Font::Emoji {
        emoji_glyph(&t.text)?;
        let side = px * 1.25;
        return Some(Layout { lines: Vec::new(), text_w: side, px, size: kurbo::Size::new(side, side) });
    }
    let lines = t.text.split('\n').map(|l| crate::draw::text_path_in(t.font.data(), l, px)).collect::<Option<Vec<_>>>()?;
    let text_w = lines.iter().map(|l| l.1).fold(0.0, f64::max);
    let size = kurbo::Size::new(text_w + 2.0 * pad(px), lines.len() as f64 * px * LINE + 2.0 * pad(px) * 0.6);
    Some(Layout { lines, text_w, px, size })
}

/// Black or white, whichever reads on `c`.
pub(super) fn contrast(c: [u8; 3]) -> [u8; 3] {
    let lum = 0.299 * c[0] as f32 + 0.587 * c[1] as f32 + 0.114 * c[2] as f32;
    if lum > 160.0 { [0, 0, 0] } else { [255, 255, 255] }
}

/// A colour emoji centred on `center`, through the same COLR renderer as the rest of the picture.
fn paint_emoji(ctx: &mut RenderContext, res: &mut Resources, emoji: &str, px: f64, center: kurbo::Point) {
    static FONT: std::sync::LazyLock<FontData> = std::sync::LazyLock::new(|| FontData::new(Blob::new(std::sync::Arc::new(crate::format::NOTO_COLOR_EMOJI)), 0));
    let Some(id) = emoji_glyph(emoji) else { return };
    let Ok(face) = ttf_parser::Face::parse(crate::format::NOTO_COLOR_EMOJI, 0) else { return };
    let scale = px / face.units_per_em() as f64;
    let advance = face.glyph_hor_advance(ttf_parser::GlyphId(id)).unwrap_or(face.units_per_em()) as f64 * scale;
    let (ascent, descent) = (face.ascender() as f64 * scale, face.descender() as f64 * scale);
    let glyph = vello_cpu::Glyph { id: id as u32, x: (center.x - advance / 2.0) as f32, y: (center.y + (ascent + descent) / 2.0) as f32 };
    ctx.set_paint(Color::BLACK);
    ctx.glyph_run(res, &FONT).font_size(px as f32).fill_glyphs(std::iter::once(glyph));
}

fn paint_text(ctx: &mut RenderContext, res: &mut Resources, lay: &Layout, t: &TextItem, center: kurbo::Point) {
    let px = lay.px;
    if t.font == Font::Emoji {
        return paint_emoji(ctx, res, &t.text, px, center);
    }
    let origin = center - kurbo::Vec2::new(lay.size.width / 2.0, lay.size.height / 2.0);
    let fill = match t.style {
        TextStyle::Chip => {
            ctx.set_paint(rgb(t.color));
            ctx.fill_path(&RoundedRect::from_rect(kurbo::Rect::from_origin_size(origin, lay.size), px * 0.36).to_path(0.1));
            contrast(t.color)
        }
        _ => t.color,
    };
    let mut path = BezPath::new();
    for (k, (line, w)) in lay.lines.iter().enumerate() {
        let x = origin.x + pad(px) + (lay.text_w - w) / 2.0;
        let base = origin.y + pad(px) * 0.6 + k as f64 * px * LINE + px * 0.95;
        path.extend(kurbo::Affine::translate((x, base)) * line.clone());
    }
    if t.style == TextStyle::Outline {
        ctx.set_paint(rgb(contrast(t.color)));
        ctx.set_stroke(kurbo::Stroke::new(px * 0.16).with_join(Join::Round));
        ctx.stroke_path(&path);
    }
    ctx.set_paint(rgb(fill));
    ctx.fill_path(&path);
}

/// One text item as a picture for the preview, `px` being its font size in screen pixels.
pub(super) fn text_image(t: &TextItem, px: f64) -> Option<ColorImage> {
    let lay = layout(t, px.clamp(4.0, 600.0))?;
    let (w, h) = (lay.size.width.ceil().clamp(1.0, 4000.0) as u16, lay.size.height.ceil().clamp(1.0, 4000.0) as u16);
    let mut ctx = RenderContext::new(w, h);
    let mut res = Resources::new();
    paint_text(&mut ctx, &mut res, &lay, t, kurbo::Point::new(lay.size.width / 2.0, lay.size.height / 2.0));
    let mut target = Pixmap::new(w, h);
    ctx.flush();
    ctx.render(&mut target, &mut res);
    let rgba: Vec<u8> = target.take_unpremultiplied().into_iter().flat_map(|p| [p.r, p.g, p.b, p.a]).collect();
    Some(ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_an_edit() {
        let path = crate::platform::temp_file("edit-test.png");
        RgbaImage::from_pixel(400, 300, image::Rgba([20, 40, 60, 255])).save(&path).expect("save");
        let mut edit = Edit::default();
        edit.rotate_left();
        edit.crop = [0.25, 0.0, 0.75, 1.0];
        edit.strokes.push(Stroke { points: vec![[0.3, 0.3], [0.6, 0.6]], color: [255, 0, 0], width: 0.05, blur: false });
        edit.texts.push(TextItem { text: "Hi\nthere".into(), pos: [0.5, 0.5], size: 0.1, color: [255, 255, 255], style: TextStyle::Chip, font: Font::Bold });
        let out = render(&path, &edit).expect("render");
        let img = image::open(&out).expect("open").to_rgba8();
        // Turned to 300×400, then half the width kept.
        assert_eq!(img.dimensions(), (150, 400));
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_file(out);
    }

    #[test]
    fn straightening_covers_the_frame() {
        // Every corner of the frame still samples inside the picture.
        for deg in [-45.0, -12.5, 3.0, 45.0] {
            for p in [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]] {
                let [u, v] = straight_uv(p, [1200.0, 800.0], deg);
                assert!((-1e-3..=1.001).contains(&u) && (-1e-3..=1.001).contains(&v), "{deg}: {u} {v}");
            }
        }
        assert_eq!(straight_uv([0.2, 0.7], [10.0, 10.0], 0.0), [0.2, 0.7]);
    }

    #[test]
    fn blur_changes_only_under_the_brush() {
        let mut img = RgbaImage::from_fn(200, 100, |x, _| if x % 8 < 4 { image::Rgba([0, 0, 0, 255]) } else { image::Rgba([255, 255, 255, 255]) });
        let before = img.clone();
        let edit = Edit { strokes: vec![Stroke { points: vec![[0.1, 0.5], [0.3, 0.5]], color: [0, 0, 0], width: 0.1, blur: true }], ..Edit::default() };
        overlay(&mut img, &edit);
        assert_ne!(img.get_pixel(40, 50), before.get_pixel(40, 50));
        assert_eq!(img.get_pixel(160, 50), before.get_pixel(160, 50));
    }

    #[test]
    fn emoji_draws_in_colour() {
        let t = TextItem { text: "😀".into(), pos: [0.5, 0.5], size: 0.5, color: [0, 0, 0], style: TextStyle::Plain, font: Font::Emoji };
        let img = text_image(&t, 64.0).expect("emoji");
        let coloured = img.pixels.iter().filter(|c| c.a() > 200 && c.r() > 200 && c.b() < 120).count();
        assert!(coloured > 100, "{coloured}");
        // Families and flags need shaping, so they are not offered.
        assert!(emoji_glyph("👨‍👩‍👧").is_none() && emoji_glyph("🇺🇦").is_none());
        assert!(emoji_glyph("❤️").is_some());
    }
}
