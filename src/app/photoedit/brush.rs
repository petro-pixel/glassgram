//! The drawing tools beyond the pen: an eraser that cuts strokes where it passes, and the blur
//! brush's preview, a mesh that shows the blurred picture along the stroke.

use super::*;
use eframe::egui::epaint::{Mesh, Vertex};

/// Cuts everything within `radius` of `at` out of the strokes. `aspect` turns the picture's
/// fractions into one scale, so the eraser is round on a non-square photo.
pub(super) fn erase(strokes: &mut Vec<Stroke>, at: [f32; 2], radius: f32, aspect: [f32; 2]) {
    let dist = |p: [f32; 2]| ((p[0] - at[0]) * aspect[0]).hypot((p[1] - at[1]) * aspect[1]);
    let mut out = Vec::with_capacity(strokes.len());
    for s in strokes.drain(..) {
        let reach = radius + s.width / 2.0;
        let dense = densify(&s.points, reach / 2.0, aspect);
        if dense.iter().all(|p| dist(*p) > reach) {
            out.push(s);
            continue;
        }
        // What survives on either side of the eraser goes on as separate strokes.
        for run in dense.split(|p| dist(*p) <= reach).filter(|r| r.len() > 1) {
            out.push(Stroke { points: run.to_vec(), ..s.clone() });
        }
    }
    *strokes = out;
}

/// Adds points along long segments: a fast stroke has few, and the eraser could slip between them.
fn densify(points: &[[f32; 2]], step: f32, aspect: [f32; 2]) -> Vec<[f32; 2]> {
    let mut out = Vec::with_capacity(points.len());
    for pair in points.windows(2) {
        let [a, b] = [pair[0], pair[1]];
        let len = ((b[0] - a[0]) * aspect[0]).hypot((b[1] - a[1]) * aspect[1]);
        let n = ((len / step.max(1e-4)).ceil() as usize).clamp(1, 256);
        out.extend((0..n).map(|k| {
            let f = k as f32 / n as f32;
            [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f]
        }));
    }
    out.extend(points.last());
    out
}

/// The shown part of the picture, straightened: one quad whose corners sample the turned texture.
pub(super) fn picture_mesh(tex: egui::TextureId, view: &View, size: Vec2, angle: f32) -> Mesh {
    let mut mesh = Mesh::with_texture(tex);
    let r = view.rect;
    for pos in [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()] {
        let uv = render::straight_uv(view.to_norm(pos), [size.x, size.y], angle);
        mesh.vertices.push(Vertex { pos, uv: pos2(uv[0], uv[1]), color: Color32::WHITE });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    mesh
}

/// The blur strokes as a mesh over the blurred texture: discs at the points, quads between them.
pub(super) fn blur_mesh(tex: egui::TextureId, strokes: &[Stroke], view: &View, size: Vec2, angle: f32) -> Mesh {
    let mut mesh = Mesh::with_texture(tex);
    let long = view.long();
    let vertex = |pos: Pos2| {
        let uv = render::straight_uv(view.to_norm(pos), [size.x, size.y], angle);
        Vertex { pos, uv: pos2(uv[0], uv[1]), color: Color32::WHITE }
    };
    for s in strokes.iter().filter(|s| s.blur) {
        let r = (s.width * long / 2.0).max(1.0);
        let pts: Vec<Pos2> = s.points.iter().map(|q| view.to_screen(*q)).collect();
        for c in &pts {
            let base = mesh.vertices.len() as u32;
            mesh.vertices.push(vertex(*c));
            const SIDES: u32 = 16;
            for k in 0..SIDES {
                let a = k as f32 / SIDES as f32 * std::f32::consts::TAU;
                mesh.vertices.push(vertex(*c + vec2(a.cos(), a.sin()) * r));
                mesh.add_triangle(base, base + 1 + k, base + 1 + (k + 1) % SIDES);
            }
        }
        for w in pts.windows(2) {
            let d = (w[1] - w[0]).normalized();
            let n = vec2(-d.y, d.x) * r;
            let base = mesh.vertices.len() as u32;
            for q in [w[0] + n, w[0] - n, w[1] - n, w[1] + n] {
                mesh.vertices.push(vertex(q));
            }
            mesh.add_triangle(base, base + 1, base + 2);
            mesh.add_triangle(base, base + 2, base + 3);
        }
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line() -> Stroke {
        Stroke { points: vec![[0.0, 0.5], [1.0, 0.5]], color: [255, 0, 0], width: 0.01, blur: false }
    }

    #[test]
    fn eraser_splits_a_stroke_even_between_its_points() {
        let mut strokes = vec![line()];
        erase(&mut strokes, [0.5, 0.5], 0.05, [1.0, 1.0]);
        assert_eq!(strokes.len(), 2);
        assert!(strokes[0].points.iter().all(|p| p[0] < 0.46));
        assert!(strokes[1].points.iter().all(|p| p[0] > 0.54));
    }

    #[test]
    fn eraser_leaves_what_it_misses_untouched() {
        let mut strokes = vec![line()];
        erase(&mut strokes, [0.5, 0.9], 0.05, [1.0, 1.0]);
        assert_eq!(strokes[0].points.len(), 2);
    }

    #[test]
    fn eraser_removes_a_dot() {
        let mut strokes = vec![Stroke { points: vec![[0.5, 0.5]], ..line() }];
        erase(&mut strokes, [0.5, 0.5], 0.05, [1.0, 1.0]);
        assert!(strokes.is_empty());
    }
}
