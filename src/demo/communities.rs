//! Two demo communities in the chat list: one unfolded, one folded with an unread total. Creating
//! one and linking chats change this made-up state only.

use std::cell::RefCell;

use super::*;
use crate::backend::{Community, CommunityDialog, CommunityDialogs};

struct Entry {
    row: CommunityDialog,
    about: String,
    chats: Vec<PeerId>,
}

fn entry(id: i64, title: &str, about: &str, collapsed: bool, chats: Vec<PeerId>) -> Entry {
    let community = Community { id, access_hash: 1, title: title.into(), can_manage: true };
    Entry { row: CommunityDialog { community, pinned: false, muted: false, collapsed }, about: about.into(), chats }
}

thread_local! {
    static STATE: RefCell<Vec<Entry>> = RefCell::new(vec![
        entry(70, "Rust Ukraine Community", "Everything about Rust in Ukraine: the team chat, news and a helper bot.", false, vec![PeerId::user_unchecked(2), PeerId::user_unchecked(4), PeerId::user_unchecked(HELPER_BOT)]),
        entry(71, "Design Guild", "Designers and their weather-obsessed bot.", true, vec![PeerId::user_unchecked(6), PeerId::user_unchecked(7)]),
    ]);
}

/// The chat list's view of the communities.
pub fn dialogs() -> CommunityDialogs {
    STATE.with_borrow(|s| CommunityDialogs {
        rows: s.iter().map(|e| e.row.clone()).collect(),
        links: s.iter().flat_map(|e| e.chats.iter().map(|p| (*p, e.row.community.id))).collect(),
    })
}

fn joined() -> Vec<Community> {
    STATE.with_borrow(|s| s.iter().map(|e| e.row.community.clone()).collect())
}

/// A chat belongs to one community at most.
fn link(s: &mut [Entry], id: i64, peer: PeerId) {
    for e in s.iter_mut() {
        e.chats.retain(|p| *p != peer);
    }
    if let Some(e) = s.iter_mut().find(|e| e.row.community.id == id) {
        e.chats.push(peer);
    }
}

fn changed(app: &mut App) {
    app.push_event(Ev::CommunityDialogs(dialogs()));
    app.push_event(Ev::Communities(joined()));
    app.push_event(Ev::CommunityEdited(Ok(())));
}

pub(super) fn handle(app: &mut App, cmd: Cmd) {
    match cmd {
        Cmd::LoadCommunities => app.push_event(Ev::Communities(joined())),
        Cmd::LoadCommunityChats { id, .. } => {
            let (about, peers) = STATE.with_borrow(|s| s.iter().find(|e| e.row.community.id == id).map(|e| (e.about.clone(), e.chats.clone())).unwrap_or_default());
            let chats = peers.iter().filter_map(|p| app.demo_chat(*p).cloned()).collect();
            app.push_event(Ev::CommunityChats { id, about, chats });
        }
        Cmd::ToggleCommunityCollapsed { id, collapsed, .. } => STATE.with_borrow_mut(|s| {
            if let Some(e) = s.iter_mut().find(|e| e.row.community.id == id) {
                e.row.collapsed = collapsed;
            }
        }),
        Cmd::LoadCommunityCandidates => {
            let list = app.demo_chats().iter().filter(|c| matches!(c.kind, ChatKind::Group | ChatKind::Channel) && !c.archived).cloned().collect();
            app.push_event(Ev::CommunityCandidates(list));
        }
        Cmd::CreateCommunity { title, about, peer } => {
            STATE.with_borrow_mut(|s| {
                let id = s.iter().map(|e| e.row.community.id).max().unwrap_or(69) + 1;
                s.push(entry(id, &title, &about, false, Vec::new()));
                link(s, id, peer);
            });
            changed(app);
        }
        Cmd::SetCommunityLink { id, peer, linked, .. } => {
            STATE.with_borrow_mut(|s| {
                if linked {
                    link(s, id, peer);
                } else if let Some(e) = s.iter_mut().find(|e| e.row.community.id == id) {
                    e.chats.retain(|p| *p != peer);
                }
            });
            changed(app);
        }
        _ => {}
    }
}
