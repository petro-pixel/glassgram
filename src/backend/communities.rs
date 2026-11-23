//! Communities (2026): groups, channels and bots joined into one structure. The communities we
//! are in (`communities.getJoinedCommunities`), their rows in the chat list (`dialogCommunity`,
//! folded with `collapsed_in_dialogs`), the chats each one links (`communityFull.linked_peers`),
//! creating one and linking or unlinking chats.

use grammers_client::peer::{Dialog, Peer};
use grammers_client::session::types::PeerId;
use grammers_client::tl;

use super::stories::peers_by_id;
use super::{ChatInfo, Cmd, Ev, NotifyState, Worker, found_chat};
use crate::i18n::lf;

/// A community we are in.
#[derive(Debug, Clone)]
pub struct Community {
    pub id: i64,
    pub access_hash: i64,
    pub title: String,
    /// Owner or admin: may link and unlink chats.
    pub can_manage: bool,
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

/// What the dialog list says about communities.
#[derive(Debug, Clone, Default)]
pub struct CommunityDialogs {
    pub rows: Vec<CommunityDialog>,
    /// Which community each chat of the list belongs to.
    pub links: Vec<(PeerId, i64)>,
}

impl CommunityDialogs {
    /// Takes in one dialog. `true` means it is a community row and not a chat: it has no history.
    pub(super) fn add(&mut self, d: &Dialog) -> bool {
        let tl::enums::Dialog::Community(x) = &d.raw else {
            if let Some(id) = linked_community(d.peer()) {
                self.links.push((d.peer().id(), id));
            }
            return false;
        };
        if let Peer::Community(c) = d.peer()
            && !c.raw.left
            && let Some(access_hash) = c.raw.access_hash
        {
            let community = Community { id: x.community_id, access_hash, title: c.raw.title.clone(), can_manage: can_manage(&c.raw) };
            let muted = NotifyState::from_raw(&x.notify_settings).muted();
            self.rows.push(CommunityDialog { community, pinned: x.pinned, muted, collapsed: c.raw.collapsed_in_dialogs });
        }
        true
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

fn err(e: grammers_client::InvocationError) -> String {
    lf!("Спільноти: {e}", "Communities: {e}")
}

fn input(id: i64, access_hash: i64) -> tl::enums::InputChannel {
    tl::types::InputChannel { channel_id: id, access_hash }.into()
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
                let mut chats: Vec<ChatInfo> = Vec::new();
                for tl::enums::CommunityPeer::Peer(p) in &c.linked_peers {
                    let Some(peer) = peers.get(&PeerId::from(&p.peer)) else { continue };
                    // Remembered so that opening it works like any found chat.
                    if self.remember(peer).await {
                        chats.push(found_chat(peer, String::new()));
                    }
                }
                self.out.send(Ev::CommunityChats { id, about: c.about, chats });
            }
            Cmd::ToggleCommunityCollapsed { id, access_hash, collapsed } => {
                let req = tl::functions::communities::ToggleCommunityCollapsedInDialogs { collapsed, community: input(id, access_hash) };
                if let Err(e) = client.invoke(&req).await {
                    // The row already moved: put it back.
                    self.out.send(Ev::CommunityCollapsed { id, collapsed: !collapsed });
                    return Err(err(e));
                }
            }
            Cmd::LoadCommunityCandidates => {
                let req = tl::functions::channels::GetAdminedPublicChannels { by_location: false, check_limit: false, for_personal: false, for_community_peer: true };
                let chats = match client.invoke(&req).await.map_err(err)? {
                    tl::enums::messages::Chats::Chats(c) => c.chats,
                    tl::enums::messages::Chats::Slice(c) => c.chats,
                };
                let peers = peers_by_id(&client, Vec::new(), chats);
                let mut list = Vec::new();
                for peer in peers.values() {
                    if self.remember(peer).await {
                        list.push(found_chat(peer, String::new()));
                    }
                }
                list.sort_by_key(|c: &ChatInfo| c.title.to_lowercase());
                self.out.send(Ev::CommunityCandidates(list));
            }
            Cmd::CreateCommunity { title, about, peer } => {
                let result = match self.peer_ref(peer) {
                    Ok(r) => {
                        let about = (!about.is_empty()).then_some(about);
                        let req = tl::functions::communities::Create { hidden: false, title, about, peer: r.into() };
                        client.invoke(&req).await.map(|_| ()).map_err(err)
                    }
                    Err(e) => Err(e),
                };
                self.out.send(Ev::CommunityEdited(result));
            }
            Cmd::SetCommunityLink { id, access_hash, peer, linked } => {
                let result = match self.peer_ref(peer) {
                    Ok(r) => {
                        let req = tl::functions::communities::TogglePeerLink { visible: linked, hidden: false, deleted: !linked, community: input(id, access_hash), peer: r.into() };
                        client.invoke(&req).await.map(|_| ()).map_err(err)
                    }
                    Err(e) => Err(e),
                };
                self.out.send(Ev::CommunityEdited(result));
            }
            _ => {}
        }
        Ok(())
    }
}
