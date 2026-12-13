//! A bot's preview media in its profile (Telegram Desktop 7.4.6): a "Preview" tab with the
//! screenshots and clips its owner put up.

use super::*;
use crate::backend::BotPreview;

impl App {
    pub(super) fn on_bot_previews(&mut self, peer: PeerId, previews: Vec<BotPreview>) {
        if let Some(info) = self.info.as_mut().filter(|i| i.peer == peer) {
            info.previews = previews;
        }
    }

    /// Upright tiles, three in a row, as the bot's mini app looks on a phone.
    pub(super) fn bot_preview_grid(&self, ui: &mut Ui, previews: &[BotPreview]) {
        const COLS: usize = 3;
        const GAP: f32 = 4.0;
        let w = ui.available_width();
        let side = ((w - GAP * (COLS as f32 - 1.0)) / COLS as f32).floor();
        let h = (side * 16.0 / 9.0).round();
        for row in previews.chunks(COLS) {
            let (r, _) = ui.allocate_exact_size(vec2(w, h + GAP), Sense::hover());
            for (i, b) in row.iter().enumerate() {
                let cell = Rect::from_min_size(pos2(r.left() + i as f32 * (side + GAP), r.top()), vec2(side, h));
                let p = ui.painter();
                match self.textures.get(&ImgKey::Page(b.id)) {
                    Some(t) => glass::image_rounded(p, cell, 10.0, t.id(), t.size_vec2()),
                    None => {
                        p.rect_filled(cell, 10.0, glass::veil(22));
                        icons::draw(p, Rect::from_center_size(cell.center(), vec2(24.0, 24.0)), if b.video { Icon::Play } else { Icon::Image }, ink_dim());
                    }
                }
                // A clip's cover gets a play mark on a dark disc, readable over any picture.
                if b.video {
                    let c = Rect::from_center_size(cell.center(), vec2(36.0, 36.0));
                    p.circle_filled(c.center(), 18.0, Color32::from_black_alpha(130));
                    icons::draw(p, c.shrink(9.0), Icon::Play, glass::ON_DARK);
                }
            }
        }
    }
}
