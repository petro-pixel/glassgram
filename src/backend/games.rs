//! Bot games, beyond playing them (that is `inline.rs`): the high scores of a game message
//! (`messages.getGameHighScores`), shown in a box.

use grammers_client::tl;

use super::{Cmd, Ev, Worker};
use crate::i18n::lf;

/// One line of a game's scoreboard.
#[derive(Debug, Clone, PartialEq)]
pub struct GameScore {
    pub pos: i32,
    pub name: String,
    pub score: i32,
    /// It is us.
    pub me: bool,
}

impl Worker {
    pub(super) async fn games_cmd(&mut self, cmd: Cmd) -> Result<(), String> {
        let Cmd::GameScores { peer, id } = cmd else { return Ok(()) };
        let client = self.client()?;
        let req = tl::functions::messages::GetGameHighScores { peer: self.peer_ref(peer)?.into(), id, user_id: tl::enums::InputUser::UserSelf };
        let out = self.out.clone();
        tokio::spawn(async move {
            let result = client.invoke(&req).await.map(scores).map_err(|e| lf!("Рекорди: {e}", "High scores: {e}"));
            out.send(Ev::GameScores { peer, id, result });
        });
        Ok(())
    }
}

fn scores(r: tl::enums::messages::HighScores) -> Vec<GameScore> {
    let tl::enums::messages::HighScores::Scores(r) = r;
    r.scores
        .iter()
        .map(|tl::enums::HighScore::Score(s)| {
            let user = r.users.iter().find_map(|u| match u {
                tl::enums::User::User(u) if u.id == s.user_id => Some(u),
                _ => None,
            });
            let name = user.map(|u| [u.first_name.as_deref(), u.last_name.as_deref()].into_iter().flatten().collect::<Vec<_>>().join(" ")).filter(|n| !n.is_empty()).unwrap_or_else(|| s.user_id.to_string());
            GameScore { pos: s.pos, name, score: s.score, me: user.is_some_and(|u| u.is_self) }
        })
        .collect()
}
