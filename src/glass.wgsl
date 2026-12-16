// “Liquid glass” shaders: procedural background, Gaussian blur, glass panels with refraction.
// All colours are in gamma space (egui renders to a non-sRGB surface).

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

// Fullscreen triangle; uv is in texture coordinates (v=0 at the top).
@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> VsOut {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var o: VsOut;
    o.pos = vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
    o.uv = vec2<f32>(p.x, 1.0 - p.y);
    return o;
}

// ───────────── Background ─────────────

struct BgU {
    size: vec2<f32>,
    time: f32,
    light: f32,
};
@group(0) @binding(0) var<uniform> bg: BgU;

fn blob(uv: vec2<f32>, aspect: f32, c: vec2<f32>, r: f32) -> f32 {
    let d = (uv - c) * vec2<f32>(aspect / 1.15, 1.0);
    return exp(-dot(d, d) / (r * r) * 2.2);
}

@fragment
fn fs_bg(in: VsOut) -> @location(0) vec4<f32> {
    let uv = in.uv;
    let aspect = bg.size.x / bg.size.y;
    let t = bg.time;
    let dark = mix(vec3<f32>(0.063, 0.071, 0.173), vec3<f32>(0.024, 0.031, 0.086), uv.y);
    let light = mix(vec3<f32>(0.933, 0.945, 1.0), vec3<f32>(0.84, 0.866, 0.973), uv.y);
    var col = mix(dark, light, bg.light);
    // On a light background the blobs are more pastel.
    let strength = mix(0.6, 0.38, bg.light);

    let cols = array<vec3<f32>, 5>(
        vec3<f32>(0.47, 0.31, 1.0), vec3<f32>(0.0, 0.75, 1.0), vec3<f32>(1.0, 0.27, 0.63),
        vec3<f32>(1.0, 0.59, 0.24), vec3<f32>(0.16, 0.9, 0.7));
    let sizes = array<f32, 5>(0.62, 0.55, 0.48, 0.36, 0.40);
    let speeds = array<f32, 5>(0.07, 0.05, 0.06, 0.08, 0.045);
    let phases = array<f32, 5>(0.0, 2.1, 4.0, 5.3, 1.2);
    let s = min(1.0, 1.0 / aspect);

    var field = 0.0;
    for (var i = 0; i < 5; i++) {
        let c = vec2<f32>(0.5 + sin(t * speeds[i] + phases[i]) * 0.38,
                          0.5 + cos(t * speeds[i] * 0.8 + phases[i] * 1.7) * 0.34);
        let r = sizes[i] * s * (1.0 + 0.08 * sin(t * speeds[i] * 3.0 + phases[i]));
        let k = blob(uv, aspect, c, r);
        field += k;
        col = mix(col, cols[i], k * strength);
    }

    // Thin “topographic” lines: fine detail that makes blur and refraction visible.
    let f = field * 7.0 + t * 0.05;
    let line = 1.0 - smoothstep(0.0, 0.06, abs(fract(f) - 0.5));
    col += line * mix(0.10, -0.05, bg.light) * (0.4 + field);
    return vec4<f32>(col, 1.0);
}

// ───────────── Copy and blur ─────────────

@group(0) @binding(1) var src_tex: texture_2d<f32>;
@group(0) @binding(2) var src_smp: sampler;

struct BlurU {
    dir: vec2<f32>,
    _pad: vec2<f32>,
};
@group(0) @binding(3) var<uniform> blur: BlurU;

@fragment
fn fs_copy(in: VsOut) -> @location(0) vec4<f32> {
    return textureSample(src_tex, src_smp, in.uv);
}

@fragment
fn fs_blur(in: VsOut) -> @location(0) vec4<f32> {
    let uv = in.uv;
    let w = array<f32, 5>(0.2270270, 0.1945946, 0.1216216, 0.0540540, 0.0162162);
    var acc = textureSample(src_tex, src_smp, uv).rgb * w[0];
    for (var i = 1; i < 5; i++) {
        let o = blur.dir * f32(i) * 1.6;
        acc += textureSample(src_tex, src_smp, uv + o).rgb * w[i];
        acc += textureSample(src_tex, src_smp, uv - o).rgb * w[i];
    }
    return vec4<f32>(acc, 1.0);
}

// ───────────── Glass panel ─────────────
// A slab of glass with a rounded rim, as in Apple's Liquid Glass: the flat top magnifies a little,
// the rim works as a lens that squeezes in what lies just outside, the light runs along the edge,
// and the glass keeps the text on it legible by leaning darker or lighter against what's under it.

struct PanelU {
    rect: vec4<f32>,      // min.x, min.y, max.x, max.y in pixels
    screen: vec2<f32>,
    radius: f32,
    opacity: f32,
    refract: f32,
    ppp: f32,
    clear: f32,           // 1: the clear variant, 0: regular (frosted)
    light: f32,           // 1 in the light theme (dark text)
    tint: vec4<f32>,      // straight alpha
    adapt: f32,
    edge: f32,            // a scroll edge: 1 fades out downward, -1 upward, 0 a panel
    light_dir: vec2<f32>, // where the light comes from (normalised, y down); tilts with the pointer
};
@group(0) @binding(4) var blur_tex: texture_2d<f32>;
@group(0) @binding(5) var blur_smp: sampler;
@group(0) @binding(6) var<uniform> panel: PanelU;
@group(0) @binding(10) var sharp_tex: texture_2d<f32>;
@group(0) @binding(11) var sharp_smp: sampler;
@group(0) @binding(13) var mid_tex: texture_2d<f32>;
@group(0) @binding(14) var mid_smp: sampler;

struct PanelOut {
    @builtin(position) pos: vec4<f32>,
    // Mean brightness of what lies under the whole panel.
    @location(0) @interpolate(flat) area: f32,
};

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.299, 0.587, 0.114));
}

@vertex
fn vs_panel(@builtin(vertex_index) i: u32) -> PanelOut {
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0));
    let c = corners[i];
    let px = mix(panel.rect.xy - 1.0, panel.rect.zw + 1.0, c);
    var o: PanelOut;
    o.pos = vec4<f32>(px.x / panel.screen.x * 2.0 - 1.0, 1.0 - px.y / panel.screen.y * 2.0, 0.0, 1.0);
    // A few taps of the blurred background, once per vertex rather than per pixel.
    let k = (panel.rect.zw - panel.rect.xy) * 0.5 / panel.screen * 0.55;
    let pc = (panel.rect.xy + panel.rect.zw) * 0.5 / panel.screen;
    o.area = 0.25 * (luma(textureSampleLevel(blur_tex, blur_smp, pc + vec2<f32>(-k.x, -k.y), 0.0).rgb)
        + luma(textureSampleLevel(blur_tex, blur_smp, pc + vec2<f32>(k.x, -k.y), 0.0).rgb)
        + luma(textureSampleLevel(blur_tex, blur_smp, pc + vec2<f32>(-k.x, k.y), 0.0).rgb)
        + luma(textureSampleLevel(blur_tex, blur_smp, pc + vec2<f32>(k.x, k.y), 0.0).rgb));
    return o;
}

@fragment
fn fs_panel(in: PanelOut) -> @location(0) vec4<f32> {
    let p = in.pos.xy;
    let c = (panel.rect.xy + panel.rect.zw) * 0.5;
    let b = (panel.rect.zw - panel.rect.xy) * 0.5;
    let r = min(panel.radius, min(b.x, b.y));
    let rel = p - c;
    let q = abs(rel) - b + r;
    let d = length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
    let mask = clamp(0.5 - d, 0.0, 1.0);
    if (mask <= 0.0) {
        discard;
    }

    // A scroll edge: no slab, just the frost under the floating bars, fading out toward the content,
    // so what scrolls under them softens instead of meeting a hard line.
    if (panel.edge != 0.0) {
        let uv = p / panel.screen;
        let soft = mix(textureSample(mid_tex, mid_smp, uv).rgb, textureSample(blur_tex, blur_smp, uv).rgb, 0.6);
        let t = clamp((p.y - panel.rect.y) / max(panel.rect.w - panel.rect.y, 1.0), 0.0, 1.0);
        let f = select(t, 1.0 - t, panel.edge > 0.0);
        let ea = f * f * (3.0 - 2.0 * f) * panel.opacity * mask;
        let ec = mix(soft, panel.tint.rgb, panel.tint.a);
        return vec4<f32>(ec * ea, ea);
    }

    // Normal to the rounded rectangle's edge.
    var n: vec2<f32>;
    if (q.x > 0.0 && q.y > 0.0) {
        n = normalize(q) * sign(rel);
    } else if (q.x > q.y) {
        n = vec2<f32>(sign(rel.x), 0.0);
    } else {
        n = vec2<f32>(0.0, sign(rel.y));
    }

    // The rim in profile is a quarter circle `band` wide: `x` runs from 0 where it leaves the flat
    // top to 1 at the edge, `h` is its height. Small capsules are all rim, like a drop.
    let band = max(min(r, 26.0 * panel.ppp), 1.0);
    let x = clamp(1.0 + d / band, 0.0, 1.0);
    let h = sqrt(max(1.0 - x * x, 0.0));
    // How far a ray is bent grows fast toward the edge, where the rim is steepest.
    let lens = 1.0 - h;
    let bend = lens * panel.refract * 2.0 * panel.ppp;
    // The flat top magnifies a little; the rim pulls in what lies just outside the glass.
    let base = (c + rel * 0.96) / panel.screen;
    let off = n * bend / panel.screen;
    // Dispersion grows with the bend: colour fringes only on the rim, as in real glass.
    let disp = 0.16 * lens;
    // Fringes would be lost in the frost: only the sharp layer splits the colours.
    let heavy = textureSample(blur_tex, blur_smp, base + off).rgb;
    let mid = textureSample(mid_tex, mid_smp, base + off).rgb;
    let sharp = vec3<f32>(
        textureSample(sharp_tex, sharp_smp, base + off * (1.0 + disp)).r,
        textureSample(sharp_tex, sharp_smp, base + off).g,
        textureSample(sharp_tex, sharp_smp, base + off * (1.0 - disp)).b);
    // Regular glass is frosted; clear glass only softens. Toward the edge both turn clear, so the
    // lensed content reads through the rim.
    let frost = mix(mix(mid, heavy, 0.65), mix(sharp, mid, 0.55), panel.clear);
    var col = mix(frost, sharp, smoothstep(0.06, 0.55, lens) * 0.85);

    // "Vibrancy": glass lifts the colour of what's under it a little.
    col = clamp(mix(vec3<f32>(luma(col)), col, 1.25), vec3<f32>(0.0), vec3<f32>(1.0));

    // Legibility: the glass weighs what lies under the whole panel and under this pixel, and leans
    // away from it — darker under light text, lighter under dark text — so the theme's text stays
    // readable on any content.
    let under = mix(luma(heavy), in.area, 0.5);
    let adapt = clamp(panel.adapt, 0.0, 1.0);
    if (panel.light > 0.5) {
        // Dark text: keep the glass at least this light.
        let lo = 0.74;
        let lack = max(lo - under, 0.0) / max(1.0 - under, 0.05);
        col = 1.0 - (1.0 - col) * (1.0 - lack * adapt);
    } else {
        // Light text: keep the glass at most this light.
        let hi = 0.30;
        let excess = max(under - hi, 0.0) / max(under, 0.05);
        // Dark glass still catches a little light: a faint sheen sets it off from the background.
        col = col * (1.0 - excess * adapt) + vec3<f32>(0.035);
    }
    // The tint: the glass's own colour.
    col = mix(col, panel.tint.rgb, panel.tint.a);

    // Light from the top left and a little in front. A thin line along the very edge catches it
    // where the rim faces the light, and the opposite side lights up from inside the slab; just
    // inside the edge the glass curves away, so a soft glow follows the rim and the far side falls
    // into a shade — the slab's depth.
    let l2 = normalize(panel.light_dir);
    let facing = dot(n, l2);
    let front = pow(max(facing, 0.0), 1.6);
    let back = pow(max(-facing, 0.0), 2.0);
    let line = clamp(1.0 + d / (1.4 * panel.ppp), 0.0, 1.0);
    let glow = pow(x, 3.0);
    let spec = line * line * (0.14 + 0.70 * front + 0.40 * back) + glow * (0.18 * front + 0.08 * back);
    let shade = glow * (0.02 + 0.12 * back) + panel.light * pow(x, 2.0) * 0.06;
    col = col * (1.0 - shade) + vec3<f32>(spec);
    col = clamp(col, vec3<f32>(0.0), vec3<f32>(1.0));
    let a = mask * panel.opacity;
    return vec4<f32>(col * a, a);
}

// ───────────── Chat wallpaper ─────────────
// Painted into the background texture before the blur, so glass over the chat refracts it.

struct WallU {
    rect: vec4<f32>,      // min.x, min.y, max.x, max.y in pixels
    screen: vec2<f32>,
    radius: f32,
    _pad: f32,
    veil: vec4<f32>,
};
@group(0) @binding(7) var wall_tex: texture_2d<f32>;
@group(0) @binding(8) var wall_smp: sampler;
@group(0) @binding(9) var<uniform> wall: WallU;

@vertex
fn vs_wall(@builtin(vertex_index) i: u32) -> VsOut {
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0));
    let c = corners[i];
    let px = mix(wall.rect.xy, wall.rect.zw, c);
    var o: VsOut;
    o.pos = vec4<f32>(px.x / wall.screen.x * 2.0 - 1.0, 1.0 - px.y / wall.screen.y * 2.0, 0.0, 1.0);
    o.uv = c;
    return o;
}

@fragment
fn fs_wall(in: VsOut) -> @location(0) vec4<f32> {
    let c = (wall.rect.xy + wall.rect.zw) * 0.5;
    let b = (wall.rect.zw - wall.rect.xy) * 0.5;
    let r = min(wall.radius, min(b.x, b.y));
    let q = abs(in.pos.xy - c) - b + r;
    let d = length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
    let mask = clamp(0.5 - d, 0.0, 1.0);
    let col = mix(textureSample(wall_tex, wall_smp, in.uv).rgb, wall.veil.rgb, wall.veil.a);
    return vec4<f32>(col * mask, mask);
}

// ───────────── Chat content under the bars ─────────────
// The history's shapes under a glass bar, tessellated again (blur/content.rs), painted over a copy
// of the background before the blur.

struct ContentU {
    screen: vec2<f32>,    // in points, like the vertices
    _pad: vec2<f32>,
};
@group(0) @binding(12) var<uniform> content: ContentU;

struct ContentOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_content(@location(0) pos: vec2<f32>, @location(1) color: vec4<f32>) -> ContentOut {
    var o: ContentOut;
    o.pos = vec4<f32>(pos.x / content.screen.x * 2.0 - 1.0, 1.0 - pos.y / content.screen.y * 2.0, 0.0, 1.0);
    o.color = color;
    return o;
}

@fragment
fn fs_content(in: ContentOut) -> @location(0) vec4<f32> {
    return in.color;
}
