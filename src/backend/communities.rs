//! Communities (2026): groups, channels and bots joined into one structure. The communities we
//! are in (`communities.getJoinedCommunities`), their rows in the chat list (`dialogCommunity`,
//! folded with `collapsed_in_dialogs`), the chats each one links (`communityFull.linked_peers`),
//! join requests, bans, member joined chats, visibility flags, pinning, muting and live updates.

use std::collections::HashSet;

use grammers_client::message::Message;
use grammers_client::peer::{Dialog, Peer};
use grammers_client::session::types::PeerId;
use grammers_client::tl;

use super::stories::peers_by_id;
use super::{ChatInfo, Cmd, Ev, NotifyState, Worker, found_chat};
use crate::i18n::{l, lf};

/// How many pending peer link requests are loaded at once.
const REQUESTS_LIMIT: i32 = 50;

/// A community we are in.
#[derive(Debug, Clone)]
pub struct Community {
    pub id: i64,
    pub access_hash: i64,
    pub title: String,
    /// Owner or admin: may link, unlink, handle requests and ban participants.
    pub can_manage: bool,
}

/// A linked chat inside a community, along with whether it is shown publicly.
#[derive(Debug, Clone)]
pub struct CommunityLinkedChat {
    pub chat: ChatInfo,
    pub visible: bool,
}

/// A pending request to link a chat or bot to a community.
#[derive(Debug, Clone)]
pub struct CommunityLinkRequest {
    pub chat: ChatInfo,
    pub visible: bool,
    pub requested_by: String,
    pub date: i32,
}

/// A community's row in the chat list.
#[derive(Debug, Clone)]
pub struct CommunityDialog {
    pub community: Community,
    pub pinned: bool,
    pub muted: bool,
    /// Its linked chats are folded under the row; kept on the server.
    pub collapsed: bool,
}

/// One slot in the server's pinned order for "All chats".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinnedSlot {
    Chat(PeerId),
    Community(i64),
}

/// What the dialog list says about communities.
#[derive(Debug, Clone, Default)]
pub struct CommunityDialogs {
    pub rows: Vec<CommunityDialog>,
    /// Which community each chat of the list belongs to.
    pub links: Vec<(PeerId, i64)>,
    /// Exact server order of pinned main-list chats and pinned communities.
    pub pinned_order: Vec<PinnedSlot>,
}

impl CommunityDialogs {
    /// Takes in one dialog. `true` means it is a community row and not a chat: it has no history.
    pub(super) fn add(&mut self, d: &Dialog) -> bool {
        match &d.raw {
            tl::enums::Dialog::Community(x) => {
                if let Peer::Community(c) = d.peer()
                    && !c.raw.left
                    && let Some(access_hash) = c.raw.access_hash
                {
                    let community = Community { id: x.community_id, access_hash, title: c.raw.title.clone(), can_manage: can_manage(&c.raw) };
                    let muted = NotifyState::from_raw(&x.notify_settings).muted();
                    self.rows.push(CommunityDialog { community, pinned: x.pinned, muted, collapsed: c.raw.collapsed_in_dialogs });
                    if x.pinned {
                        self.pinned_order.push(PinnedSlot::Community(x.community_id));
                    }
                }
                true
            }
            tl::enums::Dialog::Dialog(x) => {
                if x.pinned && x.folder_id != Some(1) {
                    self.pinned_order.push(PinnedSlot::Chat(d.peer().id()));
                }
                if let Some(id) = linked_community(d.peer()) {
                    self.links.push((d.peer().id(), id));
                }
                false
            }
            _ => {
                if let Some(id) = linked_community(d.peer()) {
                    self.links.push((d.peer().id(), id));
                }
                false
            }
        }
    }
}

fn can_manage(c: &tl::types::Community) -> bool {
    c.creator || c.admin_rights.is_some()
}

fn linked_community(peer: &Peer) -> Option<i64> {
    match peer {
        Peer::User(u) => match &u.raw {
            tl::enums::User::User(x) => x.linked_community_id,
            _ => None,
        },
        Peer::Channel(c) => c.raw.linked_community_id,
        Peer::Group(g) => match &g.raw {
            tl::enums::Chat::Channel(x) => x.linked_community_id,
            _ => None,
        },
        _ => None,
    }
}

/// Community peer visibility defaults to visible when omitted by the server.
pub(super) fn peer_link_visibility(p: &tl::types::CommunityPeer) -> bool {
    p.visible.unwrap_or(true)
}

fn err(e: grammers_client::InvocationError) -> String {
    lf!("Спільноти: {e}", "Communities: {e}")
}

fn input(id: i64, access_hash: i64) -> tl::enums::InputChannel {
    tl::types::InputChannel { channel_id: id, access_hash }.into()
}

fn toggle_peer_link_req(id: i64, access_hash: i64, peer: tl::enums::InputPeer, linked: bool, hidden: bool) -> tl::functions::communities::TogglePeerLink {
    tl::functions::communities::TogglePeerLink {
        visible: linked && !hidden,
        hidden: linked && hidden,
        deleted: !linked,
        community: input(id, access_hash),
        peer,
    }
}

fn get_peer_link_requests_req(id: i64, access_hash: i64) -> tl::functions::communities::GetPeerLinkRequests {
    tl::functions::communities::GetPeerLinkRequests {
        community: input(id, access_hash),
        offset: String::new(),
        limit: REQUESTS_LIMIT,
    }
}

fn toggle_request_req(id: i64, access_hash: i64, peer: tl::enums::InputPeer, approve: bool) -> tl::functions::communities::TogglePeerLinkRequestApproval {
    tl::functions::communities::TogglePeerLinkRequestApproval {
        reject: !approve,
        community: input(id, access_hash),
        peer,
    }
}

fn toggle_all_requests_req(id: i64, access_hash: i64, approve: bool) -> tl::functions::communities::ToggleAllPeerLinkRequestApproval {
    tl::functions::communities::ToggleAllPeerLinkRequestApproval {
        reject: !approve,
        community: input(id, access_hash),
    }
}

fn toggle_ban_req(id: i64, access_hash: i64, participant: tl::enums::InputPeer, unban: bool) -> tl::functions::communities::ToggleParticipantBanned {
    tl::functions::communities::ToggleParticipantBanned {
        unban,
        community: input(id, access_hash),
        participant,
    }
}

fn get_joined_chats_req(id: i64, access_hash: i64, participant: tl::enums::InputPeer) -> tl::functions::communities::GetParticipantJoinedChats {
    tl::functions::communities::GetParticipantJoinedChats {
        community: input(id, access_hash),
        participant,
    }
}

fn set_pinned_req(id: i64, access_hash: i64, pinned: bool) -> tl::functions::messages::ToggleDialogPin {
    tl::functions::messages::ToggleDialogPin {
        pinned,
        peer: tl::types::InputDialogPeerCommunity { community: input(id, access_hash) }.into(),
    }
}

fn set_muted_req(id: i64, access_hash: i64, muted: bool) -> tl::functions::account::UpdateNotifySettings {
    tl::functions::account::UpdateNotifySettings {
        peer: tl::types::InputNotifyCommunity { community: input(id, access_hash) }.into(),
        settings: tl::types::InputPeerNotifySettings {
            show_previews: None,
            silent: None,
            mute_until: Some(if muted { i32::MAX } else { 0 }),
            sound: None,
            stories_muted: None,
            stories_hide_sender: None,
            stories_sound: None,
        }
        .into(),
    }
}

fn classify_joined_role(bare_id: i64, creator_ids: &[i64], joined_ids: &[i64]) -> Option<&'static str> {
    if creator_ids.contains(&bare_id) {
        Some(l!("власник", "creator"))
    } else if joined_ids.contains(&bare_id) {
        Some(l!("учасник", "member"))
    } else {
        None
    }
}

/// Live updates touching communities, pins, mute state or dialog folders.
pub(super) fn update_event(u: &tl::enums::Update) -> Option<Ev> {
    use tl::enums::Update as U;
    match u {
        U::DialogPinned(p) => match &p.peer {
            tl::enums::DialogPeer::Community(c) => Some(Ev::CommunityPinned { id: c.community_id, pinned: p.pinned }),
            _ => None,
        },
        U::NotifySettings(n) => match &n.peer {
            tl::enums::NotifyPeer::NotifyCommunity(c) => {
                let muted = NotifyState::from_raw(&n.notify_settings).muted();
                Some(Ev::CommunityMuted { id: c.community_id, muted })
            }
            _ => None,
        },
        U::Channel(c) => Some(Ev::CommunityChanged(Some(c.channel_id))),
        U::FolderPeers(_) => Some(Ev::CommunityChanged(None)),
        _ => None,
    }
}

/// Text for community service messages; other actions return `None`.
pub(super) fn action_text(m: &Message) -> Option<String> {
    raw_action_text(m.action()?, m.outgoing())
}

pub(super) fn raw_action_text(action: &tl::enums::MessageAction, outgoing: bool) -> Option<String> {
    use tl::enums::MessageAction as A;
    Some(match action {
        A::ChangeCommunity(a) if a.community_id.is_some() => l!("Чат прив'язано до спільноти", "Chat linked to a community").to_owned(),
        A::ChangeCommunity(_) => l!("Чат відв'язано від спільноти", "Chat unlinked from the community").to_owned(),
        A::ChatJoinedViaCommunity(_) if outgoing => l!("Ви приєдналися через спільноту", "You joined via community").to_owned(),
        A::ChatJoinedViaCommunity(_) => l!("Учасник приєднався через спільноту", "Joined via community").to_owned(),
        _ => return None,
    })
}

impl Worker {
    pub(super) async fn communities_cmd(&mut self, cmd: Cmd) -> Result<(), String> {
        let client = self.client()?;
        match cmd {
            Cmd::LoadCommunities => {
                let chats = match client.invoke(&tl::functions::communities::GetJoinedCommunities {}).await.map_err(err)? {
                    tl::enums::messages::Chats::Chats(c) => c.chats,
                    tl::enums::messages::Chats::Slice(c) => c.chats,
                };
                let list = chats
                    .into_iter()
                    .filter_map(|c| match c {
                        // Without an access hash it can't be asked about.
                        tl::enums::Chat::Community(c) if !c.left => {
                            let can_manage = can_manage(&c);
                            Some(Community { id: c.id, access_hash: c.access_hash?, title: c.title, can_manage })
                        }
                        _ => None,
                    })
                    .collect();
                self.out.send(Ev::Communities(list));
            }
            Cmd::LoadCommunityChats { id, access_hash } => {
                let req = tl::functions::channels::GetFullChannel { channel: input(id, access_hash) };
                let tl::enums::messages::ChatFull::Full(full) = client.invoke(&req).await.map_err(err)?;
                let tl::enums::ChatFull::CommunityFull(c) = full.full_chat else { return Ok(()) };
                let peers = peers_by_id(&client, full.users, full.chats);
                let mut chats = Vec::new();
                for tl::enums::CommunityPeer::Peer(p) in &c.linked_peers {
                    let Some(peer) = peers.get(&PeerId::from(&p.peer)) else { continue };
                    // Remembered so that opening it works like any found chat.
                    if self.remember(peer).await {
                        chats.push(CommunityLinkedChat { chat: found_chat(peer, String::new()), visible: peer_link_visibility(p) });
                    }
                }
                let pending_requests = c.peer_link_requests_pending.unwrap_or(0);
                self.out.send(Ev::CommunityChats { id, about: c.about, chats, pending_requests });
            }
            Cmd::LoadCommunityRequests { id, access_hash } => {
                let req = get_peer_link_requests_req(id, access_hash);
                let tl::enums::communities::PeerLinkRequests::Requests(res) = client.invoke(&req).await.map_err(err)?;
                let peers = peers_by_id(&client, res.users, res.chats);
                let mut requests = Vec::new();
                for tl::enums::CommunityPeerRequest::Request(r) in res.requests {
                    let Some(peer) = peers.get(&PeerId::from(&r.peer)) else { continue };
                    if !self.remember(peer).await {
                        continue;
                    }
                    let requested_by = PeerId::user(r.requested_by)
                        .and_then(|uid| peers.get(&uid))
                        .map(super::peer_title)
                        .unwrap_or_default();
                    requests.push(CommunityLinkRequest { chat: found_chat(peer, String::new()), visible: r.visible, requested_by, date: r.date });
                }
                self.out.send(Ev::CommunityRequests { id, requests });
            }
            Cmd::HandleCommunityRequest { id, access_hash, peer, approve } => {
                let result = match self.peer_ref(peer) {
                    Ok(r) => client.invoke(&toggle_request_req(id, access_hash, r.into(), approve)).await.map(|_| ()).map_err(err),
                    Err(e) => Err(e),
                };
                self.out.send(Ev::CommunityEdited(result));
            }
            Cmd::HandleAllCommunityRequests { id, access_hash, approve } => {
                let result = client.invoke(&toggle_all_requests_req(id, access_hash, approve)).await.map(|_| ()).map_err(err);
                self.out.send(Ev::CommunityEdited(result));
            }
            Cmd::SetCommunityBan { id, access_hash, participant, unban } => {
                let result = match self.peer_ref(participant) {
                    Ok(r) => client.invoke(&toggle_ban_req(id, access_hash, r.into(), unban)).await.map(|_| ()).map_err(err),
                    Err(e) => Err(e),
                };
                self.out.send(Ev::CommunityEdited(result));
            }
            Cmd::LoadCommunityJoinedChats { id, access_hash, participant } => {
                let r = self.peer_ref(participant)?;
                let tl::enums::communities::ParticipantJoinedChats::Chats(res) =
                    client.invoke(&get_joined_chats_req(id, access_hash, r.into())).await.map_err(err)?;
                let peers = peers_by_id(&client, res.users, res.chats);
                let mut chats = Vec::new();
                for peer in peers.values() {
                    let Some(role) = classify_joined_role(peer.id().bare_id_unchecked(), &res.creator_chat_ids, &res.joined_chat_ids) else {
                        continue;
                    };
                    if self.remember(peer).await {
                        chats.push(found_chat(peer, role.to_owned()));
                    }
                }
                chats.sort_by_key(|c| c.title.to_lowercase());
                self.out.send(Ev::CommunityJoinedChats { id, participant, chats });
            }
            Cmd::ToggleCommunityCollapsed { id, access_hash, collapsed } => {
                let req = tl::functions::communities::ToggleCommunityCollapsedInDialogs { collapsed, community: input(id, access_hash) };
                if let Err(e) = client.invoke(&req).await {
                    // The row already moved: put it back.
                    self.out.send(Ev::CommunityCollapsed { id, collapsed: !collapsed });
                    return Err(err(e));
                }
            }
            Cmd::SetCommunityPinned { id, access_hash, pinned } => {
                if let Err(e) = client.invoke(&set_pinned_req(id, access_hash, pinned)).await {
                    self.out.send(Ev::CommunityPinned { id, pinned: !pinned });
                    return Err(err(e));
                }
                self.out.send(Ev::CommunityPinned { id, pinned });
            }
            Cmd::SetCommunityMuted { id, access_hash, muted } => {
                if let Err(e) = client.invoke(&set_muted_req(id, access_hash, muted)).await {
                    self.out.send(Ev::CommunityMuted { id, muted: !muted });
                    return Err(err(e));
                }
                self.out.send(Ev::CommunityMuted { id, muted });
            }
            Cmd::LoadCommunityCandidates => {
                let req = tl::functions::channels::GetAdminedPublicChannels { by_location: false, check_limit: false, for_personal: false, for_community_peer: true };
                let chats = match client.invoke(&req).await.map_err(err)? {
                    tl::enums::messages::Chats::Chats(c) => c.chats,
                    tl::enums::messages::Chats::Slice(c) => c.chats,
                };
                let mut users = Vec::new();
                // Bot lookup is best-effort so accounts without admined bots still see channels and groups.
                if let Ok(bots) = client.invoke(&tl::functions::bots::GetAdminedBots {}).await {
                    users.extend(bots);
                }
                if let Ok(tl::enums::contacts::Contacts::Contacts(contacts)) = client.invoke(&tl::functions::contacts::GetContacts { hash: 0 }).await {
                    users.extend(contacts.users.into_iter().filter(|u| matches!(u, tl::enums::User::User(x) if x.bot)));
                }
                let peers = peers_by_id(&client, users, chats);
                let mut seen = HashSet::new();
                let mut list = Vec::new();
                for peer in peers.values() {
                    if seen.insert(peer.id()) && self.remember(peer).await {
                        let sub = peer.username().map(|u| format!("@{u}")).unwrap_or_default();
                        list.push(found_chat(peer, sub));
                    }
                }
                list.sort_by_key(|c: &ChatInfo| c.title.to_lowercase());
                self.out.send(Ev::CommunityCandidates(list));
            }
            Cmd::FindCommunityCandidate(query) => {
                let name = query.trim().trim_start_matches('@').to_owned();
                let result = if name.is_empty() {
                    Err(l!("Введіть @username", "Enter a @username").to_owned())
                } else {
                    self.resolve_peer(&name).await.map(|peer| found_chat(&peer, format!("@{name}")))
                };
                self.out.send(Ev::CommunityCandidateFound(result));
            }
            Cmd::CreateCommunity { title, about, peer, hidden } => {
                let result = match self.peer_ref(peer) {
                    Ok(r) => {
                        let about = (!about.is_empty()).then_some(about);
                        let req = tl::functions::communities::Create { hidden, title, about, peer: r.into() };
                        client.invoke(&req).await.map(|_| ()).map_err(err)
                    }
                    Err(e) => Err(e),
                };
                self.out.send(Ev::CommunityEdited(result));
            }
            Cmd::SetCommunityLink { id, access_hash, peer, linked, hidden } => {
                let result = match self.peer_ref(peer) {
                    Ok(r) => client.invoke(&toggle_peer_link_req(id, access_hash, r.into(), linked, hidden)).await.map(|_| ()).map_err(err),
                    Err(e) => Err(e),
                };
                self.out.send(Ev::CommunityEdited(result));
            }
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_peer() -> tl::enums::Peer {
        tl::types::PeerChannel { channel_id: 12 }.into()
    }

    fn sample_input_peer() -> tl::enums::InputPeer {
        tl::types::InputPeerChannel { channel_id: 12, access_hash: 34 }.into()
    }

    #[test]
    fn peer_link_visibility_defaults_to_true() {
        let omitted = tl::types::CommunityPeer { can_view_history: false, visible: None, peer: sample_peer() };
        let shown = tl::types::CommunityPeer { can_view_history: false, visible: Some(true), peer: sample_peer() };
        let hidden = tl::types::CommunityPeer { can_view_history: false, visible: Some(false), peer: sample_peer() };
        assert!(peer_link_visibility(&omitted));
        assert!(peer_link_visibility(&shown));
        assert!(!peer_link_visibility(&hidden));
    }

    #[test]
    fn toggle_peer_link_flags_are_mutually_exclusive() {
        let show = toggle_peer_link_req(7, 8, sample_input_peer(), true, false);
        assert!(show.visible && !show.hidden && !show.deleted);

        let hide = toggle_peer_link_req(7, 8, sample_input_peer(), true, true);
        assert!(!hide.visible && hide.hidden && !hide.deleted);

        let unlink = toggle_peer_link_req(7, 8, sample_input_peer(), false, true);
        assert!(!unlink.visible && !unlink.hidden && unlink.deleted);
    }

    #[test]
    fn request_builders_map_flags_correctly() {
        let r = get_peer_link_requests_req(70, 99);
        assert_eq!(r.limit, REQUESTS_LIMIT);
        assert!(r.offset.is_empty());

        let approve = toggle_request_req(70, 99, sample_input_peer(), true);
        assert!(!approve.reject);
        let reject = toggle_request_req(70, 99, sample_input_peer(), false);
        assert!(reject.reject);

        let approve_all = toggle_all_requests_req(70, 99, true);
        assert!(!approve_all.reject);
        let reject_all = toggle_all_requests_req(70, 99, false);
        assert!(reject_all.reject);

        let ban = toggle_ban_req(70, 99, sample_input_peer(), false);
        assert!(!ban.unban);
        let unban = toggle_ban_req(70, 99, sample_input_peer(), true);
        assert!(unban.unban);

        let joined = get_joined_chats_req(70, 99, sample_input_peer());
        assert!(matches!(joined.community, tl::enums::InputChannel::Channel(c) if c.channel_id == 70 && c.access_hash == 99));

        let pin = set_pinned_req(70, 99, true);
        assert!(pin.pinned);
        assert!(matches!(pin.peer, tl::enums::InputDialogPeer::Community(_)));

        let mute = set_muted_req(70, 99, true);
        assert!(matches!(mute.peer, tl::enums::InputNotifyPeer::InputNotifyCommunity(_)));
        let tl::enums::InputPeerNotifySettings::Settings(s) = mute.settings;
        assert_eq!(s.mute_until, Some(i32::MAX));
        let unmute = set_muted_req(70, 99, false);
        let tl::enums::InputPeerNotifySettings::Settings(s) = unmute.settings;
        assert_eq!(s.mute_until, Some(0));
    }

    #[test]
    fn updates_emit_community_events() {
        let pin = tl::enums::Update::DialogPinned(tl::types::UpdateDialogPinned {
            pinned: true,
            folder_id: None,
            peer: tl::types::DialogPeerCommunity { community_id: 70 }.into(),
        });
        assert!(matches!(update_event(&pin), Some(Ev::CommunityPinned { id: 70, pinned: true })));

        let other_pin = tl::enums::Update::DialogPinned(tl::types::UpdateDialogPinned {
            pinned: true,
            folder_id: None,
            peer: tl::types::DialogPeer { peer: sample_peer() }.into(),
        });
        assert!(update_event(&other_pin).is_none());

        let mute = tl::enums::Update::NotifySettings(tl::types::UpdateNotifySettings {
            peer: tl::types::NotifyCommunity { community_id: 71 }.into(),
            notify_settings: tl::types::PeerNotifySettings {
                show_previews: None,
                silent: None,
                mute_until: Some(i32::MAX),
                ios_sound: None,
                android_sound: None,
                other_sound: None,
                stories_muted: None,
                stories_hide_sender: None,
                stories_ios_sound: None,
                stories_android_sound: None,
                stories_other_sound: None,
            }
            .into(),
        });
        assert!(matches!(update_event(&mute), Some(Ev::CommunityMuted { id: 71, muted: true })));

        let ch = tl::enums::Update::Channel(tl::types::UpdateChannel { channel_id: 70 });
        assert!(matches!(update_event(&ch), Some(Ev::CommunityChanged(Some(70)))));

        let folders = tl::enums::Update::FolderPeers(tl::types::UpdateFolderPeers { folder_peers: Vec::new(), pts: 1, pts_count: 1 });
        assert!(matches!(update_event(&folders), Some(Ev::CommunityChanged(None))));
    }

    #[test]
    fn service_messages_convert_to_text() {
        let linked = tl::enums::MessageAction::ChangeCommunity(tl::types::MessageActionChangeCommunity { community_id: Some(70) });
        assert_eq!(raw_action_text(&linked, false).as_deref(), Some(l!("Чат прив'язано до спільноти", "Chat linked to a community")));

        let unlinked = tl::enums::MessageAction::ChangeCommunity(tl::types::MessageActionChangeCommunity { community_id: None });
        assert_eq!(raw_action_text(&unlinked, false).as_deref(), Some(l!("Чат відв'язано від спільноти", "Chat unlinked from the community")));

        let joined_in = tl::enums::MessageAction::ChatJoinedViaCommunity(tl::types::MessageActionChatJoinedViaCommunity { community_id: 70 });
        assert_eq!(raw_action_text(&joined_in, false).as_deref(), Some(l!("Учасник приєднався через спільноту", "Joined via community")));
        assert_eq!(raw_action_text(&joined_in, true).as_deref(), Some(l!("Ви приєдналися через спільноту", "You joined via community")));

        assert!(raw_action_text(&tl::enums::MessageAction::Empty, false).is_none());
    }

    #[test]
    fn joined_role_prefers_creator_over_member() {
        assert_eq!(classify_joined_role(5, &[5], &[5, 6]), Some(l!("власник", "creator")));
        assert_eq!(classify_joined_role(6, &[5], &[5, 6]), Some(l!("учасник", "member")));
        assert_eq!(classify_joined_role(7, &[5], &[5, 6]), None);
    }
}
