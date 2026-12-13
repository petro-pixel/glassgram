//! Member tags (2026): a short label by a member's name in a group, set by admins who may manage
//! tags (`manage_ranks`) or by members themselves unless the group forbids it (`edit_rank`), with
//! `messages.editChatParticipantRank` and the live `updateChatParticipantRank`. The members list
//! reads them from the raw participants: grammers' iterator keeps titles of admins only.

use grammers_client::session::types::{PeerId, PeerKind, PeerRef};
use grammers_client::{Client, InvocationError, tl};

use super::{Cmd, Ev, MemberRole, Names, Worker};
use crate::i18n::{l, lf};

/// The longest tag, as for admin titles.
pub const TAG_MAX: usize = 16;

/// A member as the raw list gives them: user id, role and tag.
pub(super) type RawMember = (i64, MemberRole, String);

/// Members of a group with their roles and tags, and the users they refer to. Supergroups are
/// searched by the server; basic groups come whole with the full chat.
pub(super) async fn members(client: &Client, r: PeerRef, query: &str, admins: bool, limit: i32) -> Result<(Vec<RawMember>, Vec<tl::enums::User>), InvocationError> {
    let rank = |r: Option<String>| r.unwrap_or_default();
    if r.id.kind() == PeerKind::Channel {
        let filter: tl::enums::ChannelParticipantsFilter = if admins {
            tl::types::ChannelParticipantsAdmins {}.into()
        } else if query.is_empty() {
            tl::types::ChannelParticipantsRecent {}.into()
        } else {
            tl::types::ChannelParticipantsSearch { q: query.to_owned() }.into()
        };
        let req = tl::functions::channels::GetParticipants { channel: r.into(), filter, offset: 0, limit, hash: 0 };
        let tl::enums::channels::ChannelParticipants::Participants(res) = client.invoke(&req).await? else { return Ok(Default::default()) };
        use tl::enums::ChannelParticipant as P;
        let list = res
            .participants
            .into_iter()
            .filter_map(|p| match p {
                P::Creator(c) => Some((c.user_id, MemberRole::Owner, rank(c.rank))),
                P::Admin(a) => Some((a.user_id, MemberRole::Admin, rank(a.rank))),
                P::Participant(x) => Some((x.user_id, MemberRole::Member, rank(x.rank))),
                P::ParticipantSelf(x) => Some((x.user_id, MemberRole::Member, rank(x.rank))),
                P::Banned(_) | P::Left(_) => None,
            })
            .collect();
        return Ok((list, res.users));
    }
    let tl::enums::messages::ChatFull::Full(f) = client.invoke(&tl::functions::messages::GetFullChat { chat_id: r.id.bare_id_unchecked() }).await?;
    let tl::enums::ChatFull::Full(full) = f.full_chat else { return Ok(Default::default()) };
    let tl::enums::ChatParticipants::Participants(parts) = full.participants else { return Ok(Default::default()) };
    use tl::enums::ChatParticipant as P;
    let list = parts
        .participants
        .into_iter()
        .map(|p| match p {
            P::Creator(c) => (c.user_id, MemberRole::Owner, rank(c.rank)),
            P::Admin(a) => (a.user_id, MemberRole::Admin, rank(a.rank)),
            P::Participant(x) => (x.user_id, MemberRole::Member, rank(x.rank)),
        })
        .collect();
    Ok((list, f.users))
}

/// Members may tag themselves unless the group's default rights forbid it.
pub(super) fn may_tag_self(default: Option<&tl::enums::ChatBannedRights>) -> bool {
    !matches!(default, Some(tl::enums::ChatBannedRights::Rights(b)) if b.edit_rank)
}

/// `updateChatParticipantRank`: someone's tag changed. The chat comes as a bare id: a supergroup
/// we know by name, otherwise a basic group. The name finds the member's messages, which carry no
/// sender id.
pub(super) fn update_event(u: &tl::types::UpdateChatParticipantRank, names: &Names) -> Ev {
    let names = names.lock().unwrap();
    let channel = PeerId::channel_unchecked(u.chat_id);
    let chat = if names.contains_key(&channel) { channel } else { PeerId::chat_unchecked(u.chat_id) };
    let user = PeerId::user_unchecked(u.user_id);
    let name = names.get(&user).cloned().unwrap_or_default();
    Ev::MemberTag { chat, user, name, tag: u.rank.clone() }
}

impl Worker {
    pub(super) async fn member_tags_cmd(&mut self, cmd: Cmd) -> Result<(), String> {
        let Cmd::SetMemberTag { peer, user, tag } = cmd else { return Ok(()) };
        let client = self.client()?;
        let tag: String = tag.trim().chars().take(TAG_MAX).collect();
        let req = tl::functions::messages::EditChatParticipantRank { peer: self.peer_ref(peer)?.into(), participant: self.peer_ref(user)?.into(), rank: tag.clone() };
        client.invoke(&req).await.map_err(|e| lf!("Тег не змінено: {e}", "Tag not changed: {e}"))?;
        let name = self.names.lock().unwrap().get(&user).cloned().unwrap_or_default();
        self.out.send(Ev::Notice(if tag.is_empty() { l!("Тег прибрано", "Tag removed") } else { l!("Тег збережено", "Tag saved") }.into()));
        self.out.send(Ev::MemberTag { chat: peer, user, name, tag });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn members_tag_themselves_unless_forbidden() {
        assert!(may_tag_self(None));
        let rights = |edit_rank| {
            let mut r = crate::backend::ChatRights::from_banned(None).banned_until(0);
            let tl::enums::ChatBannedRights::Rights(b) = &mut r;
            b.edit_rank = edit_rank;
            r
        };
        assert!(may_tag_self(Some(&rights(false))));
        assert!(!may_tag_self(Some(&rights(true))));
    }

    #[test]
    fn live_tag_change_names_the_member() {
        let user = PeerId::user_unchecked(5);
        let group = PeerId::channel_unchecked(900);
        let names: Names = std::sync::Arc::new(std::sync::Mutex::new([(user, "Taras".to_owned()), (group, "Rust Team".to_owned())].into()));
        let u = tl::types::UpdateChatParticipantRank { chat_id: 900, user_id: 5, rank: "maintainer".into(), version: 1 };
        let Ev::MemberTag { chat, user: who, name, tag } = update_event(&u, &names) else { panic!("not a tag event") };
        assert_eq!((chat, who, name.as_str(), tag.as_str()), (group, user, "Taras", "maintainer"));
        // An unknown id is a basic group.
        let u = tl::types::UpdateChatParticipantRank { chat_id: 901, ..u };
        assert!(matches!(update_event(&u, &names), Ev::MemberTag { chat, .. } if chat == PeerId::chat_unchecked(901)));
    }
}
