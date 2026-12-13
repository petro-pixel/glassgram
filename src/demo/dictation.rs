//! Demo dictation: whatever was said comes back as the same sentence, first in part as the server
//! does while it is still working.

use std::path::Path;

use grammers_client::session::types::PeerId;

use crate::app::App;
use crate::backend::{Ev, Transcript};
use crate::i18n::l;

pub(super) fn dictate(app: &mut App, path: &Path) {
    let _ = std::fs::remove_file(path);
    let text = l!("Буду за десять хвилин, замов мені капучино.", "I'll be there in ten minutes, order me a cappuccino.");
    let half = text.split_inclusive(' ').take(4).collect::<String>();
    app.push_event(Ev::Dictated(Ok((1, Transcript { pending: true, text: half, id: 1, trial: None }))));
    app.push_event(Ev::Dictated(Ok((1, Transcript { pending: false, text: text.into(), id: 1, trial: None }))));
}

/// What the server lists for an ordinary account.
pub(super) fn langs(app: &mut App, peer: Option<PeerId>) {
    let langs = ["en", "uk", "de", "es", "fr", "it", "pl", "pt", "ru"].map(String::from).to_vec();
    app.push_event(Ev::DictationLangs { peer, langs: Ok(langs) });
}
