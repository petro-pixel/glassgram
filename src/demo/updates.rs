//! Demo update: a made-up newer release with notes, so the update bar shows without the network.
//! It has no installer, so "Update" opens the release page even on Windows.

use crate::selfupdate::Release;

pub fn release() -> Release {
    let version = "1.0.0".to_owned();
    let notes = "## What's new\n\n- **Updates**: Glassgram tells you when a new version is out\n- Faster chat list scrolling\n- Fixed: voice messages on Windows\n\nFull list on the release page.".to_owned();
    Release { page: crate::RELEASES_URL.to_owned(), version, notes, installer: None, sums: None }
}
