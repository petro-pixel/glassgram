//! The photo editor's small controls and the crop frame.

use super::*;

impl PhotoEditor {
    /// Free-angle straightening, above the bar in the Crop tab.
    pub(super) fn angle_bar(&mut self, ui: &mut Ui, rect: Rect) {
        glass::glass(ui.painter(), rect, Glass::panel(rect.height() / 2.0).with_shadow());
        let inner = rect.shrink2(vec2(16.0, 2.0));
        let mut child = ui.new_child(UiBuilder::new().max_rect(inner).layout(egui::Layout::left_to_right(Align::Center)));
        child.spacing_mut().item_spacing.x = 8.0;
        let mut a = self.edit.angle;
        if slider(&mut child, &mut a, (-ANGLE, ANGLE), inner.width() - 60.0) {
            if !self.angling {
                self.angling = true;
                self.push_undo();
            }
            // The middle is sticky: a level picture is what people aim for.
            self.edit.angle = if a.abs() < 0.4 { 0.0 } else { a };
        }
        if !ui.input(|i| i.pointer.any_down()) {
            self.angling = false;
        }
        let (r, resp) = child.allocate_exact_size(vec2(52.0, 36.0), Sense::click());
        child.painter().text(r.center(), Align2::CENTER_CENTER, format!("{:.1}°", self.edit.angle), FontId::proportional(13.5), ink());
        if resp.on_hover_text(l!("Рівень: клік скидає", "Angle: click to reset")).clicked() && self.edit.angle != 0.0 {
            self.push_undo();
            self.edit.angle = 0.0;
        }
    }

    pub(super) fn swatches(&mut self, ui: &mut Ui) {
        for c in PALETTE {
            let (r, resp) = ui.allocate_exact_size(vec2(28.0, 40.0), Sense::click());
            let p = ui.painter();
            if self.color == c {
                p.circle_stroke(r.center(), 13.0, egui::Stroke::new(2.0, ink()));
            }
            // A thin ring keeps white and black visible on either theme's glass.
            p.circle_filled(r.center(), 9.5, Color32::from_rgb(c[0], c[1], c[2]));
            p.circle_stroke(r.center(), 9.5, egui::Stroke::new(1.0, glass::veil(60)));
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() {
                self.set_color(c);
            }
        }
    }
}

/// Darkens what the crop cuts off and draws the frame: thirds, edges and corner handles.
pub(super) fn crop_frame(p: &egui::Painter, view: &View, crop: Rect) {
    let r = Rect::from_min_max(view.to_screen([crop.min.x, crop.min.y]), view.to_screen([crop.max.x, crop.max.y]));
    let full = view.rect;
    let shade = Color32::from_black_alpha(150);
    for s in [
        Rect::from_min_max(full.min, pos2(full.right(), r.top())),
        Rect::from_min_max(pos2(full.left(), r.bottom()), full.max),
        Rect::from_min_max(pos2(full.left(), r.top()), pos2(r.left(), r.bottom())),
        Rect::from_min_max(pos2(r.right(), r.top()), pos2(full.right(), r.bottom())),
    ] {
        p.rect_filled(s, 0.0, shade);
    }
    let thin = egui::Stroke::new(1.0, rgba(glass::ON_DARK, 90));
    for k in 1..3 {
        let f = k as f32 / 3.0;
        p.line_segment([pos2(r.left() + r.width() * f, r.top()), pos2(r.left() + r.width() * f, r.bottom())], thin);
        p.line_segment([pos2(r.left(), r.top() + r.height() * f), pos2(r.right(), r.top() + r.height() * f)], thin);
    }
    p.rect_stroke(r, 0.0, egui::Stroke::new(1.5, glass::ON_DARK), egui::StrokeKind::Inside);
    let (len, w) = (20.0_f32.min(r.width() / 2.0).min(r.height() / 2.0), 4.0);
    let thick = egui::Stroke::new(w, glass::ON_DARK);
    for (c, dx, dy) in [(r.left_top(), 1.0, 1.0), (r.right_top(), -1.0, 1.0), (r.left_bottom(), 1.0, -1.0), (r.right_bottom(), -1.0, -1.0)] {
        // Just outside the frame, so they never hide the picture's edge.
        let c = c - vec2(dx, dy) * (w / 2.0);
        p.line_segment([c - vec2(dx * w / 2.0, 0.0), c + vec2(dx * len, 0.0)], thick);
        p.line_segment([c, c + vec2(0.0, dy * len)], thick);
    }
}

/// A horizontal slider over `range`; returns whether it moved.
pub(super) fn slider(ui: &mut Ui, value: &mut f32, range: (f32, f32), width: f32) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(width, 40.0), Sense::click_and_drag());
    let line = Rect::from_center_size(r.center(), vec2(r.width() - 16.0, 4.0));
    let mut moved = false;
    if let Some(pos) = resp.interact_pointer_pos().filter(|_| resp.dragged() || resp.clicked()) {
        let f = ((pos.x - line.left()) / line.width()).clamp(0.0, 1.0);
        *value = range.0 + (range.1 - range.0) * f;
        moved = true;
    }
    let f = ((*value - range.0) / (range.1 - range.0)).clamp(0.0, 1.0);
    let p = ui.painter();
    p.rect_filled(line, 2.0, glass::veil(40));
    let x = line.left() + line.width() * f;
    p.rect_filled(Rect::from_min_max(line.min, pos2(x, line.bottom())), 2.0, ACCENT);
    p.circle_filled(pos2(x, line.center().y), 8.0, ink());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    moved
}

/// A capsule showing "Aa" in a font.
pub(super) fn font_chip(ui: &mut Ui, font: Font, selected: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(40.0, 32.0), Sense::click());
    let p = ui.painter();
    if selected {
        glass::glass(p, rect, Glass::tinted(16.0, ACCENT, 110));
    } else {
        p.rect_filled(rect, 16.0, glass::veil(if resp.hovered() { 24 } else { 10 }));
    }
    p.text(rect.center(), Align2::CENTER_CENTER, "Aa", FontId::new(14.0, font.family()), ink());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.on_hover_text(match font {
        Font::Bold => l!("Жирний", "Bold"),
        Font::Regular => l!("Звичайний шрифт", "Regular"),
        Font::Italic => l!("Курсив", "Italic"),
        Font::Emoji => "",
    })
}
