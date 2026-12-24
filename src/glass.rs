//! “Liquid glass”: translucent panels with a gradient fill, a specular rim,
//! inner “refraction” on the far edge and a soft shadow over the live background.

use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use eframe::egui::{
    self, Color32, CornerRadius, FontId, Mesh, Painter, Pos2, Rect, Response, Sense, Shape,
    Stroke, StrokeKind, TextEdit, TextureHandle, TextureId, Ui, Vec2, pos2, vec2,
    epaint::{ColorMode, PathShape, PathStroke, Shadow, Vertex, WHITE_UV},
};

use crate::icons::{self, Icon};

mod chat_tone;
mod palette;
pub use chat_tone::*;
pub use palette::*;

pub const ACCENT: Color32 = Color32::from_rgb(92, 124, 255);
/// Light text over dark, for the photo viewer, which is always dark.
pub const ON_DARK: Color32 = Color32::from_rgb(244, 246, 255);
/// Errors and destructive states (failed send, taken username); readable in both themes.
pub const DANGER: Color32 = Color32::from_rgb(235, 87, 96);
/// Confirming choices (green bot buttons); light text stays readable on it in both themes.
pub const SUCCESS: Color32 = Color32::from_rgb(46, 166, 98);

static LIGHT: AtomicBool = AtomicBool::new(false);

/// Switches all colours below to the light theme.
pub fn set_light(on: bool) {
    LIGHT.store(on, Ordering::Relaxed);
}

/// Message text size in points (Settings → Chat Settings); stored as `f32` bits.
static MSG_FONT: AtomicU32 = AtomicU32::new(0x4170_0000); // 15.0

pub fn set_msg_font(size: f32) {
    MSG_FONT.store(size.to_bits(), Ordering::Relaxed);
}

/// Size of message text in bubbles and of message-like text (captions, ads, translations).
pub fn msg_font() -> f32 {
    f32::from_bits(MSG_FONT.load(Ordering::Relaxed))
}

pub fn is_light() -> bool {
    LIGHT.load(Ordering::Relaxed)
}

/// Theme crossfade position, 0 = dark, 1 = light. Equals `is_light()` as 0/1 at rest; between the
/// two during an animated theme change (`app/theme.rs`), so the live background morphs smoothly.
static MIX: AtomicU32 = AtomicU32::new(0); // 0.0

pub fn set_theme_mix(m: f32) {
    MIX.store(m.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
}

pub fn theme_mix() -> f32 {
    f32::from_bits(MIX.load(Ordering::Relaxed))
}

/// Direction the glass light comes from, as a normalised screen vector (y down). Set once a frame
/// from the pointer and a slow drift (`app/theme.rs`), read by the CPU rim and fed to the shader,
/// so the specular glint tilts with the cursor and never sits dead still. Stored as `f32` bits.
static LIGHT_X: AtomicU32 = AtomicU32::new(0);
static LIGHT_Y: AtomicU32 = AtomicU32::new(0);

/// The resting light direction: from the top left and a little in front, as Apple's panels.
pub const LIGHT_BASE: Vec2 = Vec2 { x: -0.5, y: -0.86 };

pub fn set_light_dir(dir: Vec2) {
    let d = if dir.length_sq() < 1e-6 { LIGHT_BASE } else { dir.normalized() };
    LIGHT_X.store(d.x.to_bits(), Ordering::Relaxed);
    LIGHT_Y.store(d.y.to_bits(), Ordering::Relaxed);
}

/// Whether the user is moving around by keyboard (Tab, arrows) rather than the mouse: only then
/// the focused widget shows its ring (`app/a11y.rs`).
static KEYBOARD: AtomicBool = AtomicBool::new(false);

pub fn set_keyboard(on: bool) {
    KEYBOARD.store(on, Ordering::Relaxed);
}

pub fn keyboard() -> bool {
    KEYBOARD.load(Ordering::Relaxed)
}

/// Accessibility switches, as on Apple: "Reduce transparency", "Increase contrast", "Reduce motion".
static SOLID: AtomicBool = AtomicBool::new(false);
static CONTRAST: AtomicBool = AtomicBool::new(false);
static CALM: AtomicBool = AtomicBool::new(false);

/// Returns whether anything changed, so the caller restyles egui.
pub fn set_access(solid: bool, contrast: bool, calm: bool) -> bool {
    let changed = SOLID.swap(solid, Ordering::Relaxed) != solid;
    let changed = (CONTRAST.swap(contrast, Ordering::Relaxed) != contrast) | changed;
    (CALM.swap(calm, Ordering::Relaxed) != calm) | changed
}

/// Glass becomes opaque: no blur, the tint laid over the panel tone.
pub fn solid() -> bool {
    SOLID.load(Ordering::Relaxed)
}

fn contrast() -> bool {
    CONTRAST.load(Ordering::Relaxed)
}

/// The background stands still and egui doesn't animate.
pub fn calm() -> bool {
    CALM.load(Ordering::Relaxed)
}

pub fn ink() -> Color32 {
    if is_light() { Color32::from_rgb(22, 26, 46) } else { ON_DARK }
}

pub fn ink_dim() -> Color32 {
    match (is_light(), contrast()) {
        (true, false) => Color32::from_rgb(88, 96, 126),
        (true, true) => Color32::from_rgb(48, 54, 82),
        (false, false) => Color32::from_rgb(178, 186, 214),
        (false, true) => Color32::from_rgb(218, 223, 242),
    }
}

/// Tone of dense panels (input field, menus, chips).
pub fn chrome() -> Color32 {
    if is_light() { Color32::from_rgb(250, 251, 255) } else { Color32::from_rgb(28, 32, 70) }
}

/// Subtle highlight (hover, placeholders): light on dark, dark on light.
pub fn veil(alpha: u8) -> Color32 {
    let alpha = if contrast() { (alpha as f32 * 1.7).min(255.0) as u8 } else { alpha };
    if is_light() { Color32::from_black_alpha((alpha as f32 * 0.6) as u8) } else { Color32::from_white_alpha(alpha) }
}

/// Tone and density of incoming bubbles.
pub fn bubble_in() -> (Color32, u8) {
    if is_light() { (Color32::WHITE, 190) } else { (Color32::from_rgb(200, 210, 255), 28) }
}

/// Density of the accent tone of outgoing bubbles.
pub fn bubble_out_alpha() -> u8 {
    if is_light() { 70 } else { 140 }
}

/// Destructive actions (leave, delete), readable in both themes.
pub fn danger() -> Color32 {
    if is_light() { Color32::from_rgb(214, 48, 72) } else { Color32::from_rgb(255, 110, 130) }
}

/// Growth in statistics, the pair of `danger()`.
pub fn positive() -> Color32 {
    if is_light() { Color32::from_rgb(38, 156, 74) } else { Color32::from_rgb(110, 214, 140) }
}

/// A chart series colour from the server, made calm for the current theme: Telegram's light-theme
/// tones are lifted on dark glass, dark-theme ones deepened on light.
pub fn chart_color(rgb: [u8; 3], sent_dark: bool) -> Color32 {
    let c = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
    match (is_light(), sent_dark) {
        (false, false) => c.lerp_to_gamma(Color32::from_rgb(232, 236, 255), 0.18),
        (true, true) => c.lerp_to_gamma(Color32::from_rgb(20, 24, 44), 0.15),
        _ => c,
    }
}

/// Folder tag colours as Telegram numbers them: red, orange, violet, green, cyan, blue, pink.
pub const TAG_COLORS: usize = 7;

/// A chat wallpaper under the messages: content, so no glass of its own. On the GPU it goes into the
/// background before the blur, so the glass header and field over it refract the wallpaper.
pub fn wallpaper(p: &Painter, rect: Rect, radius: f32, tex: &egui::TextureHandle, layer: crate::blur::WallLayer) {
    if gpu() {
        crate::blur::set_wallpaper(Some(layer));
        return;
    }
    let shape = egui::epaint::RectShape::filled(rect, radius, Color32::WHITE).with_texture(tex.id(), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)));
    p.add(shape);
    p.rect_filled(rect, radius, layer.veil);
}

/// What a wallpaper of mean luminance `lum` (0–1) is mixed towards, so text in the current theme
/// stays readable: a light picture darkens in the dark theme, a dark one lightens in the light theme.
pub fn wallpaper_veil(lum: f32) -> Color32 {
    let (target, base) = if is_light() { (0.5f32, 255u8) } else { (0.28, 0) };
    let a = if is_light() { (target - lum) / (1.0 - lum).max(0.01) } else { 1.0 - target / lum.max(0.01) };
    Color32::from_rgba_unmultiplied(base, base, base, (a.clamp(0.0, 0.75) * 255.0) as u8)
}

/// A folder tag's colour, deeper on light backgrounds so the small text stays readable.
pub fn tag_color(id: i32) -> Color32 {
    const DARK: [(u8, u8, u8); TAG_COLORS] = [(255, 110, 110), (255, 165, 80), (185, 140, 255), (110, 215, 130), (90, 210, 230), (110, 165, 255), (255, 120, 190)];
    const LIGHT: [(u8, u8, u8); TAG_COLORS] = [(214, 52, 52), (214, 110, 20), (128, 78, 214), (38, 150, 70), (20, 140, 170), (40, 105, 225), (210, 60, 140)];
    let (r, g, b) = if is_light() { LIGHT } else { DARK }[id.rem_euclid(TAG_COLORS as i32) as usize];
    Color32::from_rgb(r, g, b)
}

/// Link colour inside a bubble.
pub fn link(out: bool) -> Color32 {
    match (is_light(), out) {
        (true, _) => Color32::from_rgb(28, 92, 210),
        (false, true) => Color32::from_rgb(200, 225, 255),
        (false, false) => Color32::from_rgb(130, 190, 255),
    }
}

/// Direction of the “light source”: the resting top-left (`LIGHT_BASE`) tilted by the pointer and a
/// slow drift, so the glint on panels is alive rather than painted on. `set_light_dir` feeds it.
pub fn light() -> Vec2 {
    let d = vec2(f32::from_bits(LIGHT_X.load(Ordering::Relaxed)), f32::from_bits(LIGHT_Y.load(Ordering::Relaxed)));
    if d.length_sq() < 1e-6 { LIGHT_BASE } else { d }
}

#[derive(Clone, Copy)]
pub struct Glass {
    pub radius: f32,
    /// Tint colour; alpha sets the glass “density”.
    pub tint: Color32,
    pub shadow: bool,
    /// Strength of the top highlight (0..1).
    pub shine: f32,
    /// Opacity of the real blur layer (0 means none).
    pub blur: f32,
    /// Apple's "clear" variant: only softened, for controls floating over media; regular glass is frosted.
    pub clear: bool,
}

static GPU: AtomicBool = AtomicBool::new(false);

/// Enables GPU blur (called if the wgpu resources were registered).
pub fn set_gpu(enabled: bool) {
    GPU.store(enabled, Ordering::Relaxed);
}

fn gpu() -> bool {
    GPU.load(Ordering::Relaxed)
}

/// Whether glass panels sample the GPU blur this frame (not under "Reduce transparency").
pub fn live_blur() -> bool {
    gpu() && !solid()
}

impl Glass {
    pub fn panel(radius: f32) -> Self {
        // On a light background glass must be denser, otherwise panels blend into it.
        let alpha = if is_light() { 125 } else { 22 };
        Self { radius, tint: Color32::from_rgba_unmultiplied(255, 255, 255, alpha), shadow: true, shine: 1.0, blur: 1.0, clear: false }
    }

    pub fn tinted(radius: f32, rgb: Color32, alpha: u8) -> Self {
        Self {
            radius,
            tint: Color32::from_rgba_unmultiplied(rgb.r(), rgb.g(), rgb.b(), alpha),
            shadow: false,
            shine: 0.8,
            blur: 0.0,
            clear: false,
        }
    }

    /// The clear variant over photos and video: the content stays visible, only softened; pair it
    /// with a dark tint so light text on it stays readable.
    pub fn clear(mut self) -> Self {
        self.clear = true;
        self
    }

    pub fn frosted(mut self, opacity: f32) -> Self {
        self.blur = opacity;
        self
    }

    pub fn with_shadow(mut self) -> Self {
        self.shadow = true;
        self
    }
}

pub fn rgba(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

/// Points of a rounded rectangle, clockwise (screen coordinates).
/// The number of arc segments depends on the radius in physical pixels (`ppp`), so the chord
/// deviates from the circle by at most 0.1 px and corners stay smooth at any scale.
pub fn rounded_points(rect: Rect, r: f32, ppp: f32) -> Vec<Pos2> {
    let r = r.min(rect.width() / 2.0).min(rect.height() / 2.0).max(0.0);
    if r * ppp < 0.5 {
        return vec![rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()];
    }
    let step = 2.0 * (1.0 - (0.1 / (r * ppp)).min(1.0)).acos();
    let n = ((FRAC_PI_2 / step).ceil() as usize).clamp(2, 96);
    let corners = [
        (pos2(rect.right() - r, rect.top() + r), -FRAC_PI_2),
        (pos2(rect.right() - r, rect.bottom() - r), 0.0),
        (pos2(rect.left() + r, rect.bottom() - r), FRAC_PI_2),
        (pos2(rect.left() + r, rect.top() + r), PI),
    ];
    let mut pts = Vec::with_capacity(4 * (n + 1));
    for (c, start) in corners {
        for i in 0..=n {
            let a = start + FRAC_PI_2 * i as f32 / n as f32;
            pts.push(c + r * vec2(a.cos(), a.sin()));
        }
    }
    // Where arcs meet (when r equals half the side) points coincide, so duplicates are removed.
    pts.dedup_by(|a, b| a.distance(*b) < 1e-3);
    if pts.len() > 1 && pts[0].distance(pts[pts.len() - 1]) < 1e-3 {
        pts.pop();
    }
    pts
}

/// Convex mesh with an anti-aliased edge: an inner ring coloured by `attr`, an outer one
/// transparent, one physical pixel away (like feathering in egui's tessellator).
/// `attr` returns the colour and UV for a point.
fn aa_fan(points: &[Pos2], center: Pos2, ppp: f32, tex: TextureId, attr: impl Fn(Pos2) -> (Color32, Pos2)) -> Mesh {
    let mut mesh = Mesh::with_texture(tex);
    let n = points.len();
    if n < 3 {
        return mesh;
    }
    let half = 0.5 / ppp;
    let vertex = |pos: Pos2, color: Color32, uv: Pos2| Vertex { pos, uv, color };
    let (c, uv) = attr(center);
    mesh.vertices.push(vertex(center, c, uv));
    for i in 0..n {
        let (prev, cur, next) = (points[(i + n - 1) % n], points[i], points[(i + 1) % n]);
        // Outward normal for a clockwise walk with the y axis pointing down.
        let normal = |a: Pos2, b: Pos2| {
            let d = (b - a).normalized();
            vec2(d.y, -d.x)
        };
        let nrm = (normal(prev, cur) + normal(cur, next)).normalized();
        let inner = cur - nrm * half;
        let outer = cur + nrm * half;
        let (ci, ui) = attr(inner);
        let (_, uo) = attr(outer);
        mesh.vertices.push(vertex(inner, ci, ui));
        mesh.vertices.push(vertex(outer, Color32::TRANSPARENT, uo));
    }
    let n = n as u32;
    for i in 0..n {
        let j = (i + 1) % n;
        let (ia, oa, ib, ob) = (1 + 2 * i, 2 + 2 * i, 1 + 2 * j, 2 + 2 * j);
        mesh.add_triangle(0, ia, ib);
        mesh.add_triangle(ia, oa, ib);
        mesh.add_triangle(ib, oa, ob);
    }
    mesh
}

/// Convex anti-aliased mesh with a position-dependent colour.
fn fan(points: &[Pos2], center: Pos2, ppp: f32, color: impl Fn(Pos2) -> Color32) -> Mesh {
    aa_fan(points, center, ppp, TextureId::default(), |q| (color(q), WHITE_UV))
}

/// Radial blob (ellipse) from `inner` at the centre to a transparent edge.
fn radial(center: Pos2, radii: Vec2, inner: Color32) -> Mesh {
    let mut mesh = Mesh::default();
    const SEG: u32 = 48;
    mesh.colored_vertex(center, inner);
    for ring in [0.55_f32, 1.0] {
        let col = if ring < 1.0 { mix(Color32::TRANSPARENT, inner, 0.45) } else { Color32::TRANSPARENT };
        for i in 0..SEG {
            let a = TAU * i as f32 / SEG as f32;
            mesh.colored_vertex(center + vec2(a.cos() * radii.x, a.sin() * radii.y) * ring, col);
        }
    }
    for i in 0..SEG {
        let j = (i + 1) % SEG;
        mesh.add_triangle(0, 1 + i, 1 + j);
        let (a, b, c, d) = (1 + i, 1 + j, 1 + SEG + i, 1 + SEG + j);
        mesh.add_triangle(a, c, b);
        mesh.add_triangle(b, c, d);
    }
    mesh
}

/// Normal of the rounded rectangle's edge at point `p`.
fn edge_normal(rect: Rect, r: f32, p: Pos2) -> Vec2 {
    let inner = rect.shrink(r.min(rect.width() / 2.0).min(rect.height() / 2.0) - 0.01);
    let n = p - inner.clamp(p);
    if n.length_sq() < 1e-6 { vec2(0.0, -1.0) } else { n.normalized() }
}

/// Live background: a dark gradient and slowly drifting coloured blobs.
pub fn background(p: &Painter, rect: Rect, t: f64) {
    let t = if calm() { 0.0 } else { t };
    // The chat sets this frame's wallpaper again while it is laid out.
    crate::blur::set_wallpaper(None);
    HOSTS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    // 0 dark … 1 light; between the two while a theme change crossfades.
    let m = theme_mix();
    if gpu() {
        p.add(crate::blur::background_callback(rect, (t % 100_000.0) as f32, m));
        return;
    }
    let top = mix(Color32::from_rgb(16, 18, 44), Color32::from_rgb(238, 241, 255), m);
    let bottom = mix(Color32::from_rgb(6, 8, 22), Color32::from_rgb(214, 221, 248), m);
    let corners = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()];
    p.add(Shape::mesh(fan(&corners, rect.center(), p.pixels_per_point(), |q| {
        mix(top, bottom, (q.y - rect.top()) / rect.height())
    })));

    let t = t as f32;
    let s = rect.size().min_elem();
    let blobs = [
        (Color32::from_rgb(120, 80, 255), 0.62, 0.07, 0.0),
        (Color32::from_rgb(0, 190, 255), 0.55, 0.05, 2.1),
        (Color32::from_rgb(255, 70, 160), 0.48, 0.06, 4.0),
        (Color32::from_rgb(255, 150, 60), 0.36, 0.08, 5.3),
        (Color32::from_rgb(40, 230, 180), 0.40, 0.045, 1.2),
    ];
    for (col, size, speed, phase) in blobs {
        let c = rect.center()
            + vec2(
                (t * speed + phase).sin() * rect.width() * 0.38,
                (t * speed * 0.8 + phase * 1.7).cos() * rect.height() * 0.34,
            );
        let r = s * size * (1.0 + 0.08 * (t * speed * 3.0 + phase).sin());
        p.add(Shape::mesh(radial(c, vec2(r * 1.15, r), rgba(col, (150.0 - 60.0 * m) as u8))));
    }
}

/// Frosted glass painted so far this frame, by layer: what lies inside it is not glass of its own.
static HOSTS: Mutex<Vec<(egui::LayerId, Rect)>> = Mutex::new(Vec::new());

/// Main function: draws a glass surface.
///
/// Never glass on glass: a control painted inside a frosted panel on the same layer (sidebar
/// buttons, folder tabs, the search field, buttons in a bar) becomes a plain fill on that glass.
/// Surfaces with a shadow float above (popovers, boxes, the selection capsule) and stay glass.
pub fn glass(p: &Painter, rect: Rect, g: Glass) {
    let layer = p.layer_id();
    let mut hosts = HOSTS.lock().unwrap_or_else(|e| e.into_inner());
    // Mostly inside is enough: a strip of tabs scrolled past the panel's edge is still on it.
    let inside = |h: &Rect| h.expand(1.0).contains(rect.center()) && h.intersect(rect).area() >= 0.5 * rect.area();
    if !g.shadow && hosts.iter().any(|(l, h)| *l == layer && inside(h)) {
        drop(hosts);
        p.extend(inset_fill(p.pixels_per_point(), rect, g));
        return;
    }
    if g.blur > 0.0 {
        hosts.push((layer, rect));
    }
    drop(hosts);
    p.extend(glass_shapes(p.pixels_per_point(), rect, g));
}

/// Apple's scroll edge effect: where content scrolls under floating bars, it softens into the frost
/// toward the window edge (`top`: the edge is at the top of `rect`) instead of meeting a hard line.
/// Without the GPU blur, a fade of the panel tone.
pub fn scroll_edge(p: &Painter, rect: Rect, top: bool) {
    if live_blur() {
        let tint = rgba(chrome(), if is_light() { 70 } else { 50 });
        let look = crate::blur::Look { opacity: 1.0, clear: false, light: is_light(), tint, adapt: 0.0, edge: if top { 1.0 } else { -1.0 } };
        p.add(crate::blur::panel_callback(rect, 0.0, 0.0, look));
        return;
    }
    let tone = rgba(chrome(), if solid() { 230 } else { 120 });
    let (a, b) = if top { (tone, Color32::TRANSPARENT) } else { (Color32::TRANSPARENT, tone) };
    let corners = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()];
    p.add(Shape::mesh(fan(&corners, rect.center(), p.pixels_per_point(), |q| mix(a, b, (q.y - rect.top()) / rect.height()))));
}

/// A control on glass: a flat fill, no lens or rim of its own. Neutral tints become a faint veil
/// (lighter on dark glass, darker on light), coloured ones keep their colour.
fn inset_fill(ppp: f32, rect: Rect, g: Glass) -> Vec<Shape> {
    let r = g.radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let pts = rounded_points(rect, r, ppp);
    let (tr, tg, tb, ta) = g.tint.to_srgba_unmultiplied().into();
    let rgb = Color32::from_rgb(tr, tg, tb);
    let fill = if rgb == Color32::WHITE || rgb == chrome() {
        // The neutral tints run 16–46 on dark glass and 150–172 on light: about the same veil.
        veil((ta as f32 * if is_light() { 0.11 } else { 0.75 }) as u8)
    } else {
        g.tint
    };
    let mut out = Vec::with_capacity(2);
    if fill.a() > 0 {
        push(&mut out, Shape::mesh(fan(&pts, rect.center(), ppp, |_| fill)));
    }
    if contrast() {
        push(&mut out, PathShape::closed_line(pts, PathStroke { width: 1.0, color: ColorMode::Solid(rgba(ink(), 90)), kind: StrokeKind::Inside }));
    }
    out
}

/// The shapes of a glass surface, for places that paint without a `Painter` (popup backings).
pub fn glass_shapes(ppp: f32, rect: Rect, g: Glass) -> Vec<Shape> {
    let mut out = Vec::with_capacity(6);
    let r = g.radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    if g.shadow {
        let shadow = Shadow { offset: [0, 12], blur: 40, spread: 0, color: Color32::from_black_alpha(if is_light() { 34 } else { 70 }) };
        push(&mut out, shadow.as_shape(rect, CornerRadius::same(r.min(255.0) as u8)));
    }
    let pts = rounded_points(rect, r, ppp);
    let (tr, tg, tb, ta) = g.tint.to_srgba_unmultiplied().into();
    // On the GPU the shader draws the whole slab: lens, tint, rim light and depth.
    if g.blur > 0.0 && gpu() && !solid() {
        push(&mut out, crate::blur::panel_callback(rect, r, 16.0, lens_look(g)));
        if contrast() {
            plain(&mut out, rect, ppp, pts, g.tint);
        }
        return out;
    }
    if solid() || contrast() {
        plain(&mut out, rect, ppp, pts, g.tint);
        return out;
    }
    let lit = Color32::from_rgba_unmultiplied(
        tr.saturating_add((255 - tr) / 2),
        tg.saturating_add((255 - tg) / 2),
        tb.saturating_add((255 - tb) / 2),
        ta.saturating_add((30.0 * g.shine) as u8),
    );
    let deep = Color32::from_rgba_unmultiplied(tr, tg, tb, ta);
    push(&mut out, Shape::mesh(fan(&pts, rect.center(), ppp, |q| {
        let k = 0.3 * (q.x - rect.left()) / rect.width() + 0.7 * (q.y - rect.top()) / rect.height();
        mix(lit, deep, k)
    })));

    // Specular highlight in the upper part.
    if g.shine > 0.0 && rect.height() > 18.0 {
        let gh = (rect.height() * 0.22).min(34.0);
        let center = pos2(rect.center().x, rect.top() + gh * 0.75);
        let radii = vec2(rect.width() * 0.42 - r * 0.2, gh * 0.7);
        push(&mut out, Shape::mesh(radial(center, radii, Color32::from_white_alpha((22.0 * g.shine) as u8))));
    }

    // Inner “refraction”: a light halo on the edge opposite the light.
    let inset = rect.shrink(2.0);
    let ir = (r - 2.0).max(0.0);
    push(&mut out, PathShape::closed_line(
        rounded_points(inset, ir, ppp),
        PathStroke {
            width: 3.0,
            color: ColorMode::UV(Arc::new(move |_, q| {
                let d = edge_normal(inset, ir, q).dot(-light()).max(0.0);
                Color32::from_white_alpha((d.powi(2) * 34.0) as u8)
            })),
            kind: StrokeKind::Inside,
        },
    ));

    // Rim with a specular glint.
    push(&mut out, PathShape::closed_line(
        pts,
        PathStroke {
            width: 1.2,
            color: ColorMode::UV(Arc::new(move |_, q| {
                let n = edge_normal(rect, r, q);
                let front = n.dot(light()).max(0.0).powi(2);
                let back = n.dot(-light()).max(0.0).powi(3);
                Color32::from_white_alpha((30.0 + 190.0 * front + 70.0 * back).min(255.0) as u8)
            })),
            kind: StrokeKind::Inside,
        },
    ));
    out
}

/// What the shader gets for a frosted glass surface.
fn lens_look(g: Glass) -> crate::blur::Look {
    let (tr, tg, tb, ta) = g.tint.to_srgba_unmultiplied().into();
    // A neutral tint (white, the chrome tone) used to be the frosting that kept text readable;
    // the shader now leans the glass away from what's under it, so the tint only colours it.
    let rgb = Color32::from_rgb(tr, tg, tb);
    let neutral = rgb == Color32::WHITE || rgb == chrome();
    let a = if neutral { ta as f32 * 0.45 } else { ta as f32 };
    // "Increase contrast" draws its denser tint over the glass below.
    let tint = if contrast() { Color32::TRANSPARENT } else { Color32::from_rgba_unmultiplied(tr, tg, tb, a as u8) };
    crate::blur::Look { opacity: g.blur, clear: g.clear, light: is_light(), tint, adapt: if contrast() { 1.0 } else { 0.85 }, edge: 0.0 }
}

fn push(out: &mut Vec<Shape>, s: impl Into<Shape>) {
    out.push(s.into());
}

/// Opaque glass for "Reduce transparency" / "Increase contrast": the tint over the panel tone and a clear rim.
fn plain(out: &mut Vec<Shape>, rect: Rect, ppp: f32, pts: Vec<Pos2>, tint: Color32) {
    let (tr, tg, tb, ta) = tint.to_srgba_unmultiplied().into();
    let base = if solid() { chrome() } else { Color32::TRANSPARENT };
    let a = ta as f32 / 255.0;
    let fill = if solid() {
        mix(base, Color32::from_rgb(tr, tg, tb), a)
    } else {
        // Contrast alone keeps the glass but makes it denser.
        Color32::from_rgba_unmultiplied(tr, tg, tb, (ta as f32 * 1.6).min(255.0) as u8)
    };
    // A clear overlay (avatars, photos) stays clear: it only adds the rim.
    if ta > 0 {
        push(out, Shape::mesh(fan(&pts, rect.center(), ppp, |_| fill)));
    }
    let rim = if contrast() { rgba(ink(), 120) } else { veil(40) };
    push(out, PathShape::closed_line(pts, PathStroke { width: if contrast() { 1.5 } else { 1.0 }, color: ColorMode::Solid(rim), kind: StrokeKind::Inside }));
}

/// Stock egui popups (context menus, submenus, combo lists, tooltips) get a glass backing in place of
/// their flat frame. Called at the end of the frame, when every popup has been painted.
pub fn glass_popups(ctx: &egui::Context) {
    let fill = ctx.global_style().visuals.window_fill;
    let ppp = ctx.pixels_per_point();
    let layers: Vec<egui::LayerId> = ctx.memory(|m| m.layer_ids().filter(|l| matches!(l.order, egui::Order::Foreground | egui::Order::Tooltip)).collect());
    for layer in layers {
        // A popup still growing (`motion::popups`) is scaled at paint time; the lens must know.
        let tf = ctx.layer_transform_to_global(layer);
        ctx.graphics_mut(|g| {
            let Some(list) = g.get_mut(layer) else { return };
            // The frame is reserved first, before the popup's content.
            for k in 0..list.next_idx().0.min(3) {
                list.mutate_shape(egui::layers::ShapeIdx(k), |cs| {
                    if let Some((rect, r)) = popup_frame(&cs.shape, fill) {
                        let g = Glass::tinted(r, chrome(), if is_light() { 225 } else { 215 }).frosted(1.0).with_shadow();
                        let mut shapes = glass_shapes(ppp, rect, g);
                        if let Some(tf) = tf {
                            for s in &mut shapes {
                                if matches!(s, Shape::Callback(_)) {
                                    *s = crate::blur::panel_callback(tf * rect, r * tf.scaling, 16.0, lens_look(g)).into();
                                }
                            }
                        }
                        cs.shape = Shape::Vec(shapes);
                    }
                });
            }
        });
    }
}

/// An egui popup frame: a rectangle with the window fill, maybe after its shadow.
fn popup_frame(shape: &Shape, fill: Color32) -> Option<(Rect, f32)> {
    match shape {
        Shape::Rect(r) if r.fill == fill => Some((r.rect, r.corner_radius.nw as f32)),
        Shape::Vec(v) => v.iter().find_map(|s| popup_frame(s, fill)),
        _ => None,
    }
}

/// Button content: text or a vector icon.
pub enum Label<'a> {
    Text(&'a str),
    Icon(Icon),
}

/// Glass button with text.
pub fn button(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash + std::fmt::Debug, label: &str, accent: bool, enabled: bool) -> Response {
    button_with(ui, rect, id, Label::Text(label), accent, enabled)
}

/// An icon that sits in a button or submenu row next to its label.
pub fn icon_atom(icon: Icon) -> egui::Atom<'static> {
    egui::Atom::paint(Vec2::splat(16.0), move |ui, args| icons::draw(ui.painter(), args.rect, icon, ink_dim()))
}

/// Menu row with an icon on the left, as in Telegram Desktop menus.
pub fn menu_button(ui: &mut Ui, icon: Icon, label: &str) -> Response {
    ui.add(egui::Button::new((icon_atom(icon), label)))
}

/// Glass button with a vector icon.
pub fn icon_button(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash + std::fmt::Debug, icon: Icon, accent: bool, enabled: bool) -> Response {
    button_with(ui, rect, id, Label::Icon(icon), accent, enabled)
}

/// The accent capsule of a pressed-in button; folder tabs slide it from tab to tab.
pub fn accent_glass(rect: Rect, enabled: bool, hover: f32) -> Glass {
    // On a light background the accent fades, so use a denser tone to keep white text readable.
    let base = match (enabled, is_light()) {
        (true, true) => 215.0,
        (true, false) => 150.0,
        (false, _) => 70.0,
    };
    let tint = if is_light() { Color32::from_rgb(52, 84, 228) } else { ACCENT };
    Glass::tinted(rect.height() / 2.0, tint, (base + hover * 40.0).min(255.0) as u8).with_shadow().frosted(1.0)
}

/// A glass capsule button in a colour of its own (a bot's red or green button), light text on it.
pub fn tone_button(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash + std::fmt::Debug, label: &str, tint: Color32) -> Response {
    tone_button_icon(ui, rect, id, label, tint, None)
}

/// Like `tone_button`, with an optional custom emoji icon left of the label.
pub fn tone_button_icon(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash + std::fmt::Debug, label: &str, tint: Color32, icon: Option<i64>) -> Response {
    let resp = ui.interact(rect, ui.scope_id().with(id), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let hover = ui.ctx().animate_bool(resp.id.with("hover"), resp.hovered());
    let rect = rect.expand(hover * 1.5).shrink(if resp.is_pointer_button_down_on() { 2.0 } else { 0.0 });
    let base = if is_light() { 215.0 } else { 165.0 };
    glass(ui.painter(), rect, Glass::tinted(rect.height() / 2.0, tint, (base + hover * 40.0).min(255.0) as u8).with_shadow().frosted(1.0));
    paint_button_label(ui.painter(), rect, label, ON_DARK, icon);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// Glass button with text and an optional custom emoji icon (`keyboardButtonStyle.icon`).
pub fn styled_button(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash + std::fmt::Debug, label: &str, accent: bool, enabled: bool, icon: Option<i64>) -> Response {
    match icon {
        None => button_with(ui, rect, id, Label::Text(label), accent, enabled),
        Some(emoji) => {
            let resp = button_with(ui, rect, id, Label::Text(""), accent, enabled);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
            let color = match (enabled, accent) {
                (true, true) => ON_DARK,
                (true, false) => ink(),
                (false, _) => ink_dim(),
            };
            let press = resp.is_pointer_button_down_on() && enabled;
            let hover = ui.ctx().animate_bool(resp.id.with("hover"), resp.hovered() && enabled);
            let drawn = rect.expand(hover * 1.5).shrink(if press { 2.0 } else { 0.0 });
            paint_button_label(ui.painter(), drawn, label, color, Some(emoji));
            resp
        }
    }
}

/// Draws button text (with an optional 16×16 custom emoji icon) centred inside `rect`.
fn paint_button_label(p: &Painter, rect: Rect, label: &str, color: Color32, icon: Option<i64>) {
    let Some(id) = icon else {
        p.text(rect.center(), egui::Align2::CENTER_CENTER, label, FontId::proportional(15.0), color);
        return;
    };
    let max_text = (rect.width() - 36.0).max(16.0);
    let mut job = egui::text::LayoutJob::single_section(label.to_owned(), egui::TextFormat::simple(FontId::proportional(15.0), color));
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_text);
    let g = p.layout_job(job);
    let (icon_s, gap) = (16.0, 6.0);
    let total = icon_s + gap + g.size().x;
    let x = rect.center().x - total / 2.0;
    crate::app::custom_emoji::paint_id(p, id, Rect::from_center_size(pos2(x + icon_s / 2.0, rect.center().y), Vec2::splat(icon_s)));
    p.galley(pos2(x + icon_s + gap, rect.center().y - g.size().y / 2.0), g, color);
}

/// A round button floating straight over the chat content: Apple's clear glass, which only softens
/// what's under it.
pub fn clear_icon_button(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash + std::fmt::Debug, icon: Icon) -> Response {
    button_glass(ui, rect, id, Label::Icon(icon), false, true, true)
}

/// Glass button with hover and press animation.
pub fn button_with(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash + std::fmt::Debug, label: Label<'_>, accent: bool, enabled: bool) -> Response {
    button_glass(ui, rect, id, label, accent, enabled, false)
}

fn button_glass(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash + std::fmt::Debug, label: Label<'_>, accent: bool, enabled: bool, clear: bool) -> Response {
    let resp = ui.interact(rect, ui.scope_id().with(id), if enabled { Sense::click() } else { Sense::hover() });
    // Screen readers: icon-only buttons are named after their icon; a tooltip adds the details.
    let name = match &label {
        Label::Text(t) => *t,
        Label::Icon(icon) => icons::name(*icon),
    };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name));
    // Tabbing onto a button in a scrolled strip (folder tabs) brings it into view.
    if resp.gained_focus() && keyboard() {
        resp.scroll_to_me(None);
    }
    let hover = ui.ctx().animate_bool(resp.id.with("hover"), resp.hovered() && enabled);
    let press = resp.is_pointer_button_down_on() && enabled;
    let rect = rect.expand(hover * 1.5).shrink(if press { 2.0 } else { 0.0 });
    let g = if accent {
        accent_glass(rect, enabled, hover)
    } else {
        let base = if is_light() { 150.0 } else { 24.0 };
        Glass::tinted(rect.height() / 2.0, Color32::WHITE, (base + hover * 22.0) as u8).frosted(1.0)
    };
    glass(ui.painter(), rect, if clear { g.clear() } else { g });
    // Text on the accent button is always light: the blue background is dark in both themes.
    let color = match (enabled, accent) {
        (true, true) => ON_DARK,
        (true, false) => ink(),
        (false, _) => ink_dim(),
    };
    match label {
        Label::Text(t) => {
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, t, FontId::proportional(15.0), color);
        }
        Label::Icon(icon) => {
            let side = (rect.height() * 0.5).min(22.0);
            icons::draw(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(side)), icon, color);
        }
    }
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// Input field in a glass capsule.
pub fn text_field(ui: &mut Ui, rect: Rect, text: &mut String, hint: &str, password: bool) -> Response {
    field(ui, rect, text, hint, password, None)
}

/// Search field: a magnifier on the left, as in Telegram Desktop.
pub fn search_field(ui: &mut Ui, rect: Rect, text: &mut String, hint: &str) -> Response {
    field(ui, rect, text, hint, false, Some(Icon::Search))
}

fn field(ui: &mut Ui, rect: Rect, text: &mut String, hint: &str, password: bool, icon: Option<Icon>) -> Response {
    let focused_id = ui.scope_id().with(("field", hint));
    let focus = ui.ctx().animate_bool(focused_id, ui.memory(|m| m.has_focus(ui.scope_id().with(("edit", hint)))));
    glass(ui.painter(), rect, Glass::tinted(rect.height() / 2.0, Color32::WHITE, field_alpha(focus)));
    if focus > 0.0 {
        let cr = CornerRadius::same((rect.height() / 2.0) as u8);
        ui.painter().rect_stroke(rect, cr, Stroke::new(1.5, rgba(ACCENT, (focus * 200.0) as u8)), StrokeKind::Outside);
    }
    let mut inner = rect.shrink2(vec2(rect.height() * 0.4, 0.0));
    if let Some(icon) = icon {
        let side = (rect.height() * 0.45).min(18.0);
        let r = Rect::from_center_size(pos2(inner.left() + side / 2.0, rect.center().y), Vec2::splat(side));
        icons::draw(ui.painter(), r, icon, ink_dim());
        inner.min.x += side + 8.0;
    }
    let edit = TextEdit::singleline(text)
        .id(ui.scope_id().with(("edit", hint)))
        .hint_text(hint)
        .password(password)
        .frame(egui::Frame::NONE)
        .font(FontId::proportional(15.5))
        .text_color(ink())
        .align(egui::Align2::LEFT_CENTER)
        .min_size(inner.size())
        .desired_width(inner.width());
    ui.put(inner, edit)
}

/// Density of the input field's white tone depending on focus.
fn field_alpha(focus: f32) -> u8 {
    let base = if is_light() { 150.0 } else { 16.0 };
    (base + focus * 14.0) as u8
}

/// Font of the message input field.
pub const AREA_FONT: f32 = 15.5;

/// Multiline field: Enter without Shift returns `submitted`, Shift+Enter inserts a line break.
/// `send`: the modifiers that send with Enter (`NONE`: Enter sends, Shift+Enter breaks the line;
/// `COMMAND`: Ctrl/Cmd+Enter sends, Enter breaks the line).
pub fn text_area(ui: &mut Ui, rect: Rect, text: &mut String, hint: &str, send: egui::Modifiers) -> (Response, bool) {
    let (resp, submitted, _) = area(ui, rect, text, hint, send, None);
    (resp, submitted)
}

/// The message field: like `text_area`, but the markup shows as it will look (bold bold, markers
/// faded), and the selection's place on screen is kept for the formatting bar (`selection_rect`).
/// `misspelled` (character ranges) get a red wavy underline; the third value is the character a
/// right click landed on, for the spelling menu.
pub fn rich_area(ui: &mut Ui, rect: Rect, text: &mut String, hint: &str, send: egui::Modifiers, misspelled: &[std::ops::Range<usize>]) -> (Response, bool, Option<usize>) {
    area(ui, rect, text, hint, send, Some(misspelled))
}

/// Telegram Desktop's mark for a misspelled word: a thin red wave along the bottom of its glyphs.
fn wavy_underlines(p: &Painter, galley: &egui::Galley, origin: Pos2, ranges: &[std::ops::Range<usize>]) {
    use egui::text::CCursor;
    let stroke = Stroke::new(1.0, danger());
    let wave = |x0: f32, x1: f32, y: f32| {
        let n = (x1 - x0).ceil().max(1.0) as usize;
        let pts: Vec<Pos2> = (0..=n)
            .map(|i| {
                let x = x0 + (x1 - x0) * i as f32 / n as f32;
                pos2(x, y + (x * std::f32::consts::PI / 2.5).sin() * 1.2)
            })
            .collect();
        p.add(Shape::line(pts, stroke));
    };
    for r in ranges {
        // A word may wrap across rows: one wave per row.
        let mut seg: Option<(f32, f32, f32)> = None;
        for c in r.start..r.end {
            let (a, b) = (galley.pos_from_cursor(CCursor::new(c)), galley.pos_from_cursor(CCursor::new(c + 1)));
            if (a.top() - b.top()).abs() > 1.0 {
                continue;
            }
            let y = origin.y + a.bottom() - 1.5;
            let (x0, x1) = (origin.x + a.left(), origin.x + b.left());
            seg = match seg {
                Some((s0, _, sy)) if (sy - y).abs() < 1.0 => Some((s0, x1, sy)),
                Some((s0, s1, sy)) => {
                    wave(s0, s1, sy);
                    Some((x0, x1, y))
                }
                None => Some((x0, x1, y)),
            };
        }
        if let Some((s0, s1, sy)) = seg {
            wave(s0, s1, sy);
        }
    }
}

/// Where the selected text of the `rich_area` with this hint was drawn last frame, if any is selected.
pub fn selection_rect(ctx: &egui::Context, edit_id: egui::Id) -> Option<Rect> {
    ctx.data(|d| d.get_temp::<Option<Rect>>(edit_id.with("selection")).flatten())
}

fn area(ui: &mut Ui, rect: Rect, text: &mut String, hint: &str, send: egui::Modifiers, misspelled: Option<&[std::ops::Range<usize>]>) -> (Response, bool, Option<usize>) {
    let rich = misspelled.is_some();
    let edit_id = ui.scope_id().with(("edit", hint));
    let focus = ui.ctx().animate_bool(ui.scope_id().with(("field", hint)), ui.memory(|m| m.has_focus(edit_id)));
    let radius = (rect.height() / 2.0).min(25.0);
    glass(ui.painter(), rect, Glass::tinted(radius, Color32::WHITE, field_alpha(focus)));
    if focus > 0.0 {
        let cr = CornerRadius::same(radius as u8);
        ui.painter().rect_stroke(rect, cr, Stroke::new(1.5, rgba(ACCENT, (focus * 200.0) as u8)), StrokeKind::Outside);
    }
    // Take Enter before TextEdit, otherwise it inserts a line break.
    let has_focus = ui.memory(|m| m.has_focus(edit_id));
    let submitted = has_focus && ui.input_mut(|i| i.consume_key(send, egui::Key::Enter));
    let inner = rect.shrink2(vec2(20.0, 13.0));
    let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, wrap: f32| {
        let mut job = crate::format::markup_layout(buf.as_str(), AREA_FONT, ink(), rgba(ink_dim(), 120), link(false), wrap);
        if buf.as_str().contains("tg://emoji?id=") {
            let (spans, _) = crate::format::markup_ranges(buf.as_str());
            crate::app::custom_emoji::hide_in_job(ui.ctx(), &mut job, &spans, true);
        }
        ui.fonts_mut(|f| f.layout_job(job))
    };
    let mut edit = TextEdit::multiline(text)
        .id(edit_id)
        .hint_text(hint)
        .frame(egui::Frame::NONE)
        .font(FontId::proportional(AREA_FONT))
        .text_color(ink())
        .desired_rows(1)
        .min_size(inner.size())
        .desired_width(inner.width());
    if rich {
        edit = edit.layouter(&mut layouter);
    }
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
    // Inside a scrolled box the field must stay clipped by it too.
    child.set_clip_rect(inner.expand(2.0).intersect(ui.clip_rect()));
    let clip = child.clip_rect();
    let resp = egui::ScrollArea::vertical()
        .id_salt(("area-scroll", hint))
        .max_height(inner.height())
        .stick_to_bottom(true)
        .show(&mut child, |ui| edit.show(ui))
        .inner;
    if rich {
        let sel = resp.cursor_range.filter(|r| !r.is_empty()).map(|r| {
            let [a, b] = r.sorted_cursors();
            let (a, b) = (resp.galley.pos_from_cursor(a), resp.galley.pos_from_cursor(b));
            a.union(b).translate(resp.galley_pos.to_vec2())
        });
        ui.data_mut(|d| d.insert_temp(edit_id.with("selection"), sel));
    }
    if rich && text.contains("tg://emoji?id=") {
        let (spans, _) = crate::format::markup_ranges(text);
        crate::app::custom_emoji::paint_in_field(&ui.painter().with_clip_rect(clip), &resp.galley, resp.galley_pos, text, &spans);
    }
    if let Some(marks) = misspelled.filter(|m| !m.is_empty()) {
        // The galley is this frame's text; ranges found before an edit may run past its end.
        let n = resp.galley.text().chars().count();
        let marks: Vec<_> = marks.iter().filter(|r| r.end <= n).cloned().collect();
        wavy_underlines(&ui.painter().with_clip_rect(clip), &resp.galley, resp.galley_pos, &marks);
    }
    let mut at = None;
    if rich
        && resp.response.response.secondary_clicked()
        && let Some(p) = resp.response.response.interact_pointer_pos()
    {
        at = Some(resp.galley.cursor_from_pos(p - resp.galley_pos).index.0);
    }
    (resp.response.response, submitted, at)
}

const PALETTE: [(Color32, Color32); 7] = [
    (Color32::from_rgb(255, 120, 120), Color32::from_rgb(220, 60, 110)),
    (Color32::from_rgb(255, 190, 90), Color32::from_rgb(240, 120, 40)),
    (Color32::from_rgb(170, 130, 255), Color32::from_rgb(110, 70, 230)),
    (Color32::from_rgb(110, 225, 140), Color32::from_rgb(40, 170, 110)),
    (Color32::from_rgb(100, 210, 255), Color32::from_rgb(40, 130, 240)),
    (Color32::from_rgb(255, 130, 200), Color32::from_rgb(210, 70, 170)),
    (Color32::from_rgb(90, 230, 220), Color32::from_rgb(30, 160, 180)),
];

pub fn name_color(seed: i64) -> Color32 {
    let (light, deep) = PALETTE[seed.unsigned_abs() as usize % PALETTE.len()];
    // On white bubbles the light half of the gradient is pale, so use a darker one.
    if is_light() { mix(deep, Color32::BLACK, 0.15) } else { light }
}

pub fn initials(name: &str) -> String {
    name.split_whitespace()
        .filter_map(|w| w.chars().find(|c| c.is_alphanumeric()))
        .take(2)
        .flat_map(char::to_uppercase)
        .collect()
}

/// Image clipped to a rounded rectangle (UV mesh instead of a clip).
pub fn image_rounded(p: &Painter, rect: Rect, r: f32, tex: TextureId, tex_size: Vec2) {
    // "cover" mode: fill the rectangle, cropping the excess.
    let scale = (rect.width() / tex_size.x).max(rect.height() / tex_size.y);
    let uv_size = vec2(rect.width() / (tex_size.x * scale), rect.height() / (tex_size.y * scale));
    let uv_min = (Vec2::splat(1.0) - uv_size) / 2.0;
    let uv = |q: Pos2| {
        let t = (q - rect.min) / rect.size();
        pos2(uv_min.x + t.x * uv_size.x, uv_min.y + t.y * uv_size.y)
    };
    let ppp = p.pixels_per_point();
    let pts = rounded_points(rect, r, ppp);
    p.add(Shape::mesh(aa_fan(&pts, rect.center(), ppp, tex, |q| (Color32::WHITE, uv(q)))));
}

/// Image fitted into a rectangle preserving aspect ratio (for stickers).
pub fn image_contain(p: &Painter, rect: Rect, tex: &TextureHandle) {
    let s = tex.size_vec2();
    let k = (rect.width() / s.x).min(rect.height() / s.y);
    let r = Rect::from_center_size(rect.center(), s * k);
    p.image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
}

/// Round avatar: photo or gradient with initials, with a glass rim.
pub fn avatar(p: &Painter, center: Pos2, radius: f32, name: &str, seed: i64, icon: Option<Icon>, tex: Option<&TextureHandle>) {
    let rect = Rect::from_center_size(center, Vec2::splat(radius * 2.0));
    match tex {
        Some(t) => image_rounded(p, rect, radius, t.id(), t.size_vec2()),
        None => {
            let (a, b) = PALETTE[seed.unsigned_abs() as usize % PALETTE.len()];
            let ppp = p.pixels_per_point();
            p.add(Shape::mesh(fan(&rounded_points(rect, radius, ppp), center, ppp, |q| {
                mix(a, b, (q.y - rect.top()) / rect.height())
            })));
            match icon {
                Some(icon) => icons::draw(p, Rect::from_center_size(center, Vec2::splat(radius * 1.05)), icon, Color32::WHITE),
                None => {
                    p.text(center, egui::Align2::CENTER_CENTER, initials(name), FontId::proportional(radius * 0.78), Color32::WHITE);
                }
            }
        }
    }
    glass(p, rect, Glass { shine: 0.5, ..Glass::tinted(radius, Color32::WHITE, 0) });
}

/// QR code on a white glass backing.
pub fn qr(p: &Painter, rect: Rect, data: &str) {
    glass(p, rect, Glass::tinted(24.0, Color32::WHITE, 235).with_shadow());
    let Ok(code) = qrcode::QrCode::new(data.as_bytes()) else { return };
    let n = code.width();
    let colors = code.to_colors();
    let area = rect.shrink(18.0);
    let cell = area.width() / n as f32;
    let ink = Color32::from_rgb(16, 20, 44);
    for (i, c) in colors.iter().enumerate() {
        if *c == qrcode::Color::Dark {
            let (x, y) = ((i % n) as f32, (i / n) as f32);
            let r = Rect::from_min_size(area.min + vec2(x, y) * cell, Vec2::splat(cell)).expand(0.25);
            p.rect_filled(r, 0.0, ink);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounded_points_scale_with_density() {
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(200.0, 40.0));
        let lo = rounded_points(rect, 20.0, 1.0);
        let hi = rounded_points(rect, 20.0, 2.0);
        assert!(hi.len() > lo.len());
        // Capsule: arc joints are not duplicated.
        for w in hi.windows(2) {
            assert!(w[0].distance(w[1]) > 1e-3);
        }
        assert_eq!(rounded_points(rect, 0.0, 1.0).len(), 4);
    }

    #[test]
    fn aa_fan_has_transparent_rim() {
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(50.0, 50.0));
        let pts = rounded_points(rect, 10.0, 1.0);
        let mesh = fan(&pts, rect.center(), 1.0, |_| Color32::WHITE);
        assert_eq!(mesh.vertices.len(), 1 + 2 * pts.len());
        // The outer ring lies outside the contour and is transparent.
        let outer = &mesh.vertices[2];
        assert_eq!(outer.color, Color32::TRANSPARENT);
        assert!(!rect.shrink(0.1).contains(outer.pos));
    }
}
