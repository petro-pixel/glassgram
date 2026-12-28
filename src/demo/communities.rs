//! Two demo communities in the chat list: one unfolded (with a hidden bot link and pending link
//! requests), one folded with an unread total. Creating, linking, visibility toggles, requests,
//! pinning, muting, bans and `@username` lookups update this made-up state only.

use std::cell::RefCell;

use super::*;
use crate::backend::{Community, CommunityDialog, CommunityDialogs, CommunityLinkRequest, CommunityLinkedChat, PinnedSlot};

struct DemoRequest {
    peer: PeerId,
    visible: bool,
    requested_by: String,
    date: i32,
}

struct Entry {
    row: CommunityDialog,
    about: String,
    /// `(peer_id, visible)`.
    chats: Vec<(PeerId, bool)>,
    requests: Vec<DemoRequest>,
    banned: Vec<PeerId>,
}

struct DemoState {
    entries: Vec<Entry>,
    pinned_order: Vec<PinnedSlot>,
}

fn entry(id: i64, title: &str, about: &str, collapsed: bool, chats: Vec<(PeerId, bool)>, requests: Vec<DemoRequest>) -> Entry {
    let community = Community { id, access_hash: 1, title: title.into(), can_manage: true };
    Entry { row: CommunityDialog { community, pinned: false, muted: false, collapsed }, about: about.into(), chats, requests, banned: Vec::new() }
}

fn initial_state() -> DemoState {
    let now = jiff::Timestamp::now().as_second() as i32;
    DemoState {
        entries: vec![
            entry(
                70,
                "Rust Ukraine Community",
                "Everything about Rust in Ukraine: the team chat, news and a helper bot.",
                false,
                vec![(PeerId::user_unchecked(2), true), (PeerId::user_unchecked(4), true), (PeerId::user_unchecked(HELPER_BOT), false)],
                vec![
                    DemoRequest { peer: PeerId::user_unchecked(6), visible: true, requested_by: "Andriy".into(), date: now - 3600 },
                    DemoRequest { peer: PeerId::channel_unchecked(FORUM), visible: false, requested_by: "Olena Koval".into(), date: now - 7200 },
                ],
            ),
            entry(
                71,
                "Design Guild",
                "Designers and their weather-obsessed bot.",
                true,
                vec![(PeerId::user_unchecked(6), true), (PeerId::user_unchecked(7), true)],
                Vec::new(),
            ),
        ],
        pinned_order: Vec::new(),
    }
}

thread_local! {
    static STATE: RefCell<DemoState> = RefCell::new(initial_state());
}

/// The chat list's view of the communities.
pub fn dialogs() -> CommunityDialogs {
    STATE.with_borrow(|s| CommunityDialogs {
        rows: s.entries.iter().map(|e| e.row.clone()).collect(),
        links: s.entries.iter().flat_map(|e| e.chats.iter().map(|(p, _)| (*p, e.row.community.id))).collect(),
        pinned_order: s.pinned_order.clone(),
    })
}

fn joined() -> Vec<Community> {
    STATE.with_borrow(|s| s.entries.iter().map(|e| e.row.community.clone()).collect())
}

/// A chat belongs to one community at most.
fn link(s: &mut [Entry], id: i64, peer: PeerId, visible: bool) {
    for e in s.iter_mut() {
        e.chats.retain(|(p, _)| *p != peer);
    }
    if let Some(e) = s.iter_mut().find(|e| e.row.community.id == id) {
        e.chats.push((peer, visible));
    }
}

fn changed(app: &mut App) {
    app.push_event(Ev::CommunityDialogs(dialogs()));
    app.push_event(Ev::Communities(joined()));
    app.push_event(Ev::CommunityEdited(Ok(())));
}

fn find_demo_candidate(app: &App, query: &str) -> Result<ChatInfo, String> {
    let needle = query.trim().trim_start_matches('@').to_lowercase();
    if needle.is_empty() {
        return Err(l!("Введіть @username", "Enter a @username").to_owned());
    }
    if let Some(chat) = app.demo_chats().iter().find(|c| c.title.to_lowercase().contains(&needle)) {
        return Ok(chat.clone());
    }
    for (id, name, username) in GLOBAL_PEOPLE {
        if username.eq_ignore_ascii_case(&needle) || name.to_lowercase().contains(&needle) {
            let mut info = person(id, name, &format!("@{username}"), Presence::Recently);
            if username == "rustweekly" {
                info.kind = ChatKind::Channel;
                info.contact = false;
            }
            return Ok(info);
        }
    }
    for (id, name, username, bot) in MENTIONABLE {
        if (!username.is_empty() && username.eq_ignore_ascii_case(&needle)) || name.to_lowercase().contains(&needle) {
            let sub = if username.is_empty() { String::new() } else { format!("@{username}") };
            let mut info = person(id, name, &sub, Presence::Recently);
            if bot {
                info.kind = ChatKind::Bot;
                info.contact = false;
            }
            return Ok(info);
        }
    }
    Err(lf!("@{needle} не знайдено", "@{needle} not found"))
}

pub(super) fn handle(app: &mut App, cmd: Cmd) {
    match cmd {
        Cmd::LoadCommunities => app.push_event(Ev::Communities(joined())),
        Cmd::LoadCommunityChats { id, .. } => {
            let (about, peers, pending_requests) = STATE.with_borrow(|s| {
                s.entries
                    .iter()
                    .find(|e| e.row.community.id == id)
                    .map(|e| (e.about.clone(), e.chats.clone(), e.requests.len() as i32))
                    .unwrap_or_default()
            });
            let chats = peers.iter().filter_map(|(p, visible)| app.demo_chat(*p).cloned().map(|chat| CommunityLinkedChat { chat, visible: *visible })).collect();
            app.push_event(Ev::CommunityChats { id, about, chats, pending_requests });
        }
        Cmd::LoadCommunityRequests { id, .. } => {
            let raw: Vec<(PeerId, bool, String, i32)> = STATE.with_borrow(|s| {
                s.entries
                    .iter()
                    .find(|e| e.row.community.id == id)
                    .map(|e| e.requests.iter().map(|r| (r.peer, r.visible, r.requested_by.clone(), r.date)).collect())
                    .unwrap_or_default()
            });
            let requests = raw
                .into_iter()
                .filter_map(|(peer, visible, requested_by, date)| {
                    app.demo_chat(peer).cloned().map(|chat| CommunityLinkRequest { chat, visible, requested_by, date })
                })
                .collect();
            app.push_event(Ev::CommunityRequests { id, requests });
        }
        Cmd::HandleCommunityRequest { id, peer, approve, .. } => {
            STATE.with_borrow_mut(|s| {
                let mut approved = None;
                if let Some(e) = s.entries.iter_mut().find(|e| e.row.community.id == id)
                    && let Some(pos) = e.requests.iter().position(|r| r.peer == peer)
                {
                    let req = e.requests.remove(pos);
                    if approve {
                        approved = Some((req.peer, req.visible));
                    }
                }
                if let Some((p, visible)) = approved {
                    link(&mut s.entries, id, p, visible);
                }
            });
            changed(app);
        }
        Cmd::HandleAllCommunityRequests { id, approve, .. } => {
            STATE.with_borrow_mut(|s| {
                let drained: Vec<(PeerId, bool)> = s
                    .entries
                    .iter_mut()
                    .find(|e| e.row.community.id == id)
                    .map(|e| e.requests.drain(..).map(|r| (r.peer, r.visible)).collect())
                    .unwrap_or_default();
                if approve {
                    for (p, visible) in drained {
                        link(&mut s.entries, id, p, visible);
                    }
                }
            });
            changed(app);
        }
        Cmd::SetCommunityBan { id, participant, unban, .. } => {
            STATE.with_borrow_mut(|s| {
                if let Some(e) = s.entries.iter_mut().find(|e| e.row.community.id == id) {
                    if unban {
                        e.banned.retain(|p| *p != participant);
                    } else if !e.banned.contains(&participant) {
                        e.banned.push(participant);
                    }
                }
            });
            app.push_event(Ev::CommunityEdited(Ok(())));
        }
        Cmd::LoadCommunityJoinedChats { id, participant, .. } => {
            let peers = STATE.with_borrow(|s| {
                s.entries
                    .iter()
                    .find(|e| e.row.community.id == id)
                    .map(|e| e.chats.iter().map(|(p, _)| *p).collect::<Vec<_>>())
                    .unwrap_or_default()
            });
            let chats: Vec<ChatInfo> = match participant.bare_id_unchecked() {
                1 | 5 => peers
                    .into_iter()
                    .take(2)
                    .enumerate()
                    .filter_map(|(i, p)| {
                        let mut c = app.demo_chat(p)?.clone();
                        c.last_text = if i == 0 { l!("власник", "creator").to_owned() } else { l!("учасник", "member").to_owned() };
                        Some(c)
                    })
                    .collect(),
                8 => Vec::new(),
                _ => peers
                    .into_iter()
                    .take(1)
                    .filter_map(|p| {
                        let mut c = app.demo_chat(p)?.clone();
                        c.last_text = l!("учасник", "member").to_owned();
                        Some(c)
                    })
                    .collect(),
            };
            app.push_event(Ev::CommunityJoinedChats { id, participant, chats });
        }
        Cmd::ToggleCommunityCollapsed { id, collapsed, .. } => STATE.with_borrow_mut(|s| {
            if let Some(e) = s.entries.iter_mut().find(|e| e.row.community.id == id) {
                e.row.collapsed = collapsed;
            }
        }),
        Cmd::SetCommunityPinned { id, pinned, .. } => {
            STATE.with_borrow_mut(|s| {
                if let Some(e) = s.entries.iter_mut().find(|e| e.row.community.id == id) {
                    e.row.pinned = pinned;
                }
                s.pinned_order.retain(|slot| *slot != PinnedSlot::Community(id));
                if pinned {
                    s.pinned_order.insert(0, PinnedSlot::Community(id));
                }
            });
            app.push_event(Ev::CommunityPinned { id, pinned });
        }
        Cmd::SetCommunityMuted { id, muted, .. } => {
            STATE.with_borrow_mut(|s| {
                if let Some(e) = s.entries.iter_mut().find(|e| e.row.community.id == id) {
                    e.row.muted = muted;
                }
            });
            app.push_event(Ev::CommunityMuted { id, muted });
        }
        Cmd::LoadCommunityCandidates => {
            let list = app.demo_chats().iter().filter(|c| matches!(c.kind, ChatKind::Group | ChatKind::Channel | ChatKind::Bot) && !c.archived).cloned().collect();
            app.push_event(Ev::CommunityCandidates(list));
        }
        Cmd::FindCommunityCandidate(query) => {
            let result = find_demo_candidate(app, &query);
            app.push_event(Ev::CommunityCandidateFound(result));
        }
        Cmd::CreateCommunity { title, about, peer, hidden } => {
            STATE.with_borrow_mut(|s| {
                let id = s.entries.iter().map(|e| e.row.community.id).max().unwrap_or(69) + 1;
                s.entries.push(entry(id, &title, &about, false, Vec::new(), Vec::new()));
                link(&mut s.entries, id, peer, !hidden);
            });
            changed(app);
        }
        Cmd::SetCommunityLink { id, peer, linked, hidden, .. } => {
            STATE.with_borrow_mut(|s| {
                if linked {
                    link(&mut s.entries, id, peer, !hidden);
                } else if let Some(e) = s.entries.iter_mut().find(|e| e.row.community.id == id) {
                    e.chats.retain(|(p, _)| *p != peer);
                }
            });
            changed(app);
        }
        _ => {}
    }
}
