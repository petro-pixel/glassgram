//! Demo game high scores: the Cloud Catcher scoreboard in WeatherBot's chat.

use super::*;
use crate::backend::GameScore;

pub(super) fn scores(app: &mut App, peer: PeerId, id: i32) {
    let list = [("Olena Koval", 4210, false), ("Demo User", 3880, true), ("Andriy", 2950, false), ("Taras Bondar", 1760, false), ("Maria Shevchenko", 940, false)]
        .into_iter()
        .enumerate()
        .map(|(k, (name, score, me))| GameScore { pos: k as i32 + 1, name: name.into(), score, me })
        .collect();
    app.push_event(Ev::GameScores { peer, id, result: Ok(list) });
}
