//! A small "Telegram Premium" offer box, shown where a feature needs Premium instead of a bare
//! toast, as in Telegram Desktop. Any site sets it with `offer_premium(<what needs Premium>)`.

use super::*;

/// Where "Subscribe" leads; the bot opens the in-app Premium offer.
const PREMIUM_URL: &str = "https://t.me/PremiumBot";

impl App {
    /// Offer Premium for `feature` (a short sentence naming what needs it).
    pub(super) fn offer_premium(&mut self, feature: &str) {
        self.premium_offer = Some(feature.to_owned());
    }

    pub(super) fn premium_view(&mut self, ui: &mut Ui) {
        let Some(feature) = self.premium_offer.clone() else { return };
        let screen = ui.max_rect();
        ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(90));
        ui.interact(screen, ui.scope_id().with("premium-bg"), Sense::CLICK);

        let w = 380.0;
        let text_w = w - 36.0;
        let body_g = ui.painter().layout(feature, FontId::proportional(14.0), ink_dim(), text_w);
        let h = 18.0 + 28.0 + 10.0 + body_g.size().y + 20.0 + 34.0 + 18.0;
        let rect = Rect::from_center_size(screen.center(), vec2(w, h));
        glass::glass(ui.painter(), rect, Glass::panel(24.0).with_shadow());
        let inner = rect.shrink(18.0);

        // Title with a star, as Telegram marks Premium.
        icons::draw(ui.painter(), Rect::from_min_size(inner.left_top(), vec2(22.0, 22.0)), Icon::Star, glass::ACCENT);
        ui.painter().text(pos2(inner.left() + 28.0, inner.top() + 11.0), Align2::LEFT_CENTER, "Telegram Premium", FontId::proportional(17.0), ink());
        let mut y = inner.top() + 38.0;
        let body_h = body_g.size().y;
        ui.painter().galley(pos2(inner.left(), y), body_g, ink_dim());
        y += body_h + 20.0;

        let half = (inner.width() - 8.0) / 2.0;
        let cancel = glass::button(ui, Rect::from_min_size(pos2(inner.left(), y), vec2(half, 34.0)), "premium-cancel", l!("Не зараз", "Not now"), false, true).clicked();
        let subscribe = glass::button(ui, Rect::from_min_size(pos2(inner.right() - half, y), vec2(half, 34.0)), "premium-ok", l!("Підписатися", "Subscribe"), true, true).clicked();
        let esc = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        if subscribe {
            self.open_link(PREMIUM_URL);
        }
        if cancel || subscribe || esc {
            self.premium_offer = None;
        }
    }
}
