//! Bot games, beyond "Play": the high scores of a game message in a box, and sharing the game
//! (a forward of its message, as Telegram Desktop's "Share").

use super::*;
use crate::backend::GameScore;

#[derive(Default)]
pub(super) struct GameBox {
    /// The game message asked about; `None` when closed.
    open: Option<(PeerId, i32)>,
    /// `None` — waiting for the server.
    scores: Option<Result<Vec<GameScore>, String>>,
}

impl App {
    pub(super) fn open_game_scores(&mut self, peer: PeerId, id: i32) {
        self.game = GameBox { open: Some((peer, id)), scores: None };
        self.send(Cmd::GameScores { peer, id });
    }

    pub(super) fn on_game_scores(&mut self, peer: PeerId, id: i32, result: Result<Vec<GameScore>, String>) {
        if self.game.open == Some((peer, id)) {
            self.game.scores = Some(result);
        }
    }

    pub(super) fn game_scores_view(&mut self, ui: &mut Ui, peer: PeerId, rect: Rect) {
        let Some((at, _)) = self.game.open else { return };
        if at != peer {
            self.game.open = None;
            return;
        }
        const ROW: f32 = 30.0;
        let w = rect.width().min(360.0) - 16.0;
        let rows = match &self.game.scores {
            Some(Ok(s)) => s.len().max(1) as f32 * ROW,
            _ => 44.0,
        };
        let h = 56.0 + rows.min(300.0) + 18.0 + 50.0;
        let panel = Rect::from_center_size(rect.center(), vec2(w, h));
        glass::glass(ui.painter(), panel, Glass::panel(24.0).with_shadow());
        ui.interact(panel, ui.scope_id().with("game-bg"), Sense::CLICK);
        ui.painter().text(pos2(panel.left() + 18.0, panel.top() + 28.0), Align2::LEFT_CENTER, l!("Таблиця рекордів", "High scores"), FontId::proportional(17.0), ink());
        let body = Rect::from_min_size(pos2(panel.left() + 18.0, panel.top() + 52.0), vec2(w - 36.0, rows.min(300.0)));
        let p = ui.painter().clone();
        match &self.game.scores {
            None => {
                ui.put(Rect::from_center_size(body.center(), vec2(22.0, 22.0)), egui::Spinner::new().size(22.0).color(ink()));
            }
            Some(Err(e)) => {
                p.text(body.left_center(), Align2::LEFT_CENTER, e, FontId::proportional(14.0), glass::danger());
            }
            Some(Ok(list)) if list.is_empty() => {
                p.text(body.left_center(), Align2::LEFT_CENTER, l!("Рекордів ще немає", "No scores yet"), FontId::proportional(14.0), ink_dim());
            }
            Some(Ok(list)) => {
                for (k, s) in list.iter().take(10).enumerate() {
                    let y = body.top() + k as f32 * ROW + ROW / 2.0;
                    let color = if s.me { ACCENT } else { ink() };
                    p.text(pos2(body.left(), y), Align2::LEFT_CENTER, format!("{}.", s.pos), FontId::proportional(14.0), ink_dim());
                    p.text(pos2(body.left() + 30.0, y), Align2::LEFT_CENTER, elided_text(&s.name, 26), FontId::proportional(14.0), color);
                    p.text(pos2(body.right(), y), Align2::RIGHT_CENTER, s.score.to_string(), FontId::proportional(14.0), color);
                }
            }
        }
        let ok = Rect::from_min_size(pos2(panel.left() + 18.0, panel.bottom() - 52.0), vec2(w - 36.0, 36.0));
        let esc = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        if glass::button(ui, ok, "game-ok", l!("Закрити", "Close"), true, true).clicked() || esc {
            self.game.open = None;
        }
    }
}

/// A name cut to `max` characters with "…".
fn elided_text(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.to_owned() } else { format!("{}…", s.chars().take(max - 1).collect::<String>()) }
}
