//! Emoji on the photo: a picker over the editor. An emoji is a text item in the colour font, so it
//! moves, scales, undoes and renders like any other text.

use super::*;

/// Only emoji that are one glyph: the rest (flags, families, skin tones) need a text shaper to
/// find their glyph, and the editor draws glyphs directly.
fn drawable() -> impl Iterator<Item = &'static str> {
    crate::emoji::categories().iter().flat_map(|c| c.items.iter()).map(|i| i.emoji).filter(|e| render::emoji_glyph(e).is_some())
}

impl PhotoEditor {
    /// The picker above the bar; a click on an emoji puts it in the middle of the frame.
    pub(super) fn emoji_picker(&mut self, ui: &mut Ui, bar: Rect) {
        const CELL: f32 = 40.0;
        let size = vec2((CELL * 9.0 + 28.0).min(bar.width()), 280.0);
        let frame = Rect::from_min_size(pos2(bar.center().x - size.x / 2.0, bar.top() - size.y - 12.0), size);
        let mut picked = None;
        let area = egui::Area::new(ui.scope_id().with("photo-editor-emoji")).order(egui::Order::Foreground).fixed_pos(frame.min).show(ui.ctx(), |ui| {
            let (r, _) = ui.allocate_exact_size(size, Sense::click());
            glass::glass(ui.painter(), r, Glass::tinted(24.0, glass::chrome(), 235).with_shadow());
            let inner = r.shrink(10.0);
            let mut child = ui.new_child(UiBuilder::new().max_rect(inner));
            child.set_clip_rect(inner);
            egui::ScrollArea::vertical().id_salt("photo-editor-emoji-grid").auto_shrink(false).show(&mut child, |ui| {
                let cols = ((inner.width() / CELL).floor() as usize).max(1);
                let all: Vec<&str> = drawable().collect();
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                for row in all.chunks(cols) {
                    ui.horizontal(|ui| {
                        for e in row {
                            let (c, resp) = ui.allocate_exact_size(Vec2::splat(CELL), Sense::click());
                            // Each colour glyph is rendered once, on first sight.
                            if !ui.is_rect_visible(c) {
                                continue;
                            }
                            if resp.hovered() {
                                ui.painter().rect_filled(c, 10.0, glass::veil(22));
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            ui.painter().text(c.center(), Align2::CENTER_CENTER, *e, FontId::proportional(25.0), ink());
                            if resp.clicked() {
                                picked = Some((*e).to_owned());
                            }
                        }
                    });
                }
            });
        });
        if let Some(e) = picked {
            self.emoji_open = false;
            self.add_emoji(e);
        // A press on the bar is left to its smile button, which toggles the picker itself.
        } else if ui.input(|i| i.pointer.any_pressed() && !i.pointer.interact_pos().is_some_and(|p| bar.contains(p))) && !area.response.contains_pointer() {
            self.emoji_open = false;
        }
    }

    fn add_emoji(&mut self, emoji: String) {
        self.drop_empty();
        self.push_undo();
        let [x0, y0, x1, y1] = self.edit.crop;
        self.edit.texts.push(TextItem { text: emoji, pos: [(x0 + x1) / 2.0, (y0 + y1) / 2.0], size: 0.14, color: self.color, style: TextStyle::Plain, font: Font::Emoji });
        self.selected = Some(self.edit.texts.len() - 1);
    }
}
