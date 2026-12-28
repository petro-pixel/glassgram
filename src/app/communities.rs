//! The "Communities" box from the ✎ menu: the communities we are in, and under each one its
//! description, linked groups, channels and bots (with visibility toggles), join requests and a
//! participant/bans tool. Their rows in the chat list are in `communities_list`, creating, linking
//! and confirmations in `communities_edit`.

use std::collections::HashSet;

use super::communities_edit::Editor;
use super::*;
use crate::backend::{Community, CommunityDialogs, CommunityLinkRequest, CommunityLinkedChat, PinnedSlot};

/// State of the Participants / Bans picker inside an unfolded community.
#[derive(Default)]
struct MembersTool {
    open: bool,
    lookup_busy: bool,
    resolved: Vec<ChatInfo>,
    selected: Option<ChatInfo>,
}

#[derive(Default)]
pub(super) struct Communities {
    open: bool,
    /// `None` — waiting for the server.
    list: Option<Vec<Community>>,
    /// The unfolded community.
    unfolded: Option<i64>,
    /// Description and linked chats of the communities asked about.
    pub(super) chats: HashMap<i64, (String, Vec<CommunityLinkedChat>)>,
    /// Server-reported pending request count per community.
    pending_counts: HashMap<i64, i32>,
    /// Loaded join requests per community.
    requests: HashMap<i64, Vec<CommunityLinkRequest>>,
    /// Community chats joined by a specific participant.
    joined_chats: HashMap<(i64, PeerId), Vec<ChatInfo>>,
    /// Participants / Bans panel state.
    members: MembersTool,
    /// Rows of the chat list; outlives the box.
    pub(super) dialogs: CommunityDialogs,
    /// Creating a community, changing a link or confirming a ban/unlink.
    pub(super) editor: Option<Editor>,
}

/// Deferred UI actions collected while drawing the scroll area.
enum PendingAction {
    Fold(Community),
    Open(ChatInfo),
    Link(Community),
    Unlink(Community, ChatInfo),
    ToggleVisible(Community, PeerId, bool),
    HandleRequest(Community, PeerId, bool),
    HandleAllRequests(Community, bool),
    ToggleMembers,
    FindMember(String),
    SelectMember(Community, ChatInfo),
    AskBan(Community, ChatInfo, bool),
}

impl App {
    pub(super) fn open_communities(&mut self) {
        let c = &mut self.communities;
        (c.open, c.list, c.unfolded) = (true, None, None);
        c.chats.clear();
        c.pending_counts.clear();
        c.requests.clear();
        c.joined_chats.clear();
        c.members = MembersTool::default();
        self.send(Cmd::LoadCommunities);
    }

    /// The box with one community already unfolded.
    pub(super) fn open_community(&mut self, id: i64) {
        self.open_communities();
        let Some(r) = self.communities.dialogs.rows.iter().find(|r| r.community.id == id) else { return };
        let access_hash = r.community.access_hash;
        self.communities.unfolded = Some(id);
        self.send(Cmd::LoadCommunityChats { id, access_hash });
    }

    pub(super) fn community_event(&mut self, ev: Ev) {
        match ev {
            Ev::Communities(list) => self.communities.list = Some(list),
            Ev::CommunityChats { id, about, chats, pending_requests } => self.on_community_chats(id, about, chats, pending_requests),
            Ev::CommunityRequests { id, requests } => {
                self.communities.pending_counts.insert(id, requests.len() as i32);
                self.communities.requests.insert(id, requests);
            }
            Ev::CommunityJoinedChats { id, participant, chats } => {
                self.communities.joined_chats.insert((id, participant), chats);
            }
            Ev::CommunityDialogs(d) => self.communities.dialogs = d,
            Ev::CommunityCollapsed { id, collapsed } => {
                if let Some(r) = self.communities.dialogs.rows.iter_mut().find(|r| r.community.id == id) {
                    r.collapsed = collapsed;
                }
            }
            Ev::CommunityPinned { id, pinned } => self.on_community_pinned(id, pinned),
            Ev::CommunityMuted { id, muted } => self.on_community_muted(id, muted),
            Ev::CommunityChanged(id) => self.on_community_changed(id),
            Ev::CommunityCandidates(list) => self.on_community_candidates(list),
            Ev::CommunityCandidateFound(res) => self.on_community_candidate_found(res),
            Ev::CommunityEdited(result) => self.on_community_edited(result),
            _ => {}
        }
    }

    fn on_community_chats(&mut self, id: i64, about: String, chats: Vec<CommunityLinkedChat>, pending_requests: i32) {
        self.communities.chats.insert(id, (about, chats));
        self.communities.pending_counts.insert(id, pending_requests);
        if pending_requests > 0
            && !self.communities.requests.contains_key(&id)
            && let Some(com) = self.known_community(id)
            && com.can_manage
        {
            self.send(Cmd::LoadCommunityRequests { id, access_hash: com.access_hash });
        }
    }

    pub(super) fn on_community_pinned(&mut self, id: i64, pinned: bool) {
        let Some(r) = self.communities.dialogs.rows.iter_mut().find(|r| r.community.id == id) else { return };
        let changed = r.pinned != pinned;
        r.pinned = pinned;
        if changed {
            self.communities.dialogs.pinned_order.retain(|s| *s != PinnedSlot::Community(id));
            if pinned {
                self.communities.dialogs.pinned_order.insert(0, PinnedSlot::Community(id));
            }
        }
    }

    pub(super) fn on_community_muted(&mut self, id: i64, muted: bool) {
        if let Some(r) = self.communities.dialogs.rows.iter_mut().find(|r| r.community.id == id) {
            r.muted = muted;
        }
    }

    /// Keeps main-list pinned order accurate when a regular chat is pinned or unpinned locally.
    pub(super) fn sync_community_pin_chat(&mut self, peer: PeerId, pinned: bool) {
        self.communities.dialogs.pinned_order.retain(|s| *s != PinnedSlot::Chat(peer));
        if pinned {
            self.communities.dialogs.pinned_order.insert(0, PinnedSlot::Chat(peer));
        }
    }

    /// Reorders `PinnedSlot::Chat` positions in place without disturbing pinned communities between them.
    pub(super) fn sync_community_reorder_chats(&mut self, order: &[PeerId]) {
        let slots: Vec<usize> = self
            .communities
            .dialogs
            .pinned_order
            .iter()
            .enumerate()
            .filter_map(|(i, s)| match s {
                PinnedSlot::Chat(p) if order.contains(p) => Some(i),
                _ => None,
            })
            .collect();
        if slots.len() != order.len() {
            return;
        }
        for (idx, peer) in slots.into_iter().zip(order.iter().copied()) {
            self.communities.dialogs.pinned_order[idx] = PinnedSlot::Chat(peer);
        }
    }

    fn on_community_changed(&mut self, id: Option<i64>) {
        let relevant = match id {
            None => true,
            Some(_) if self.communities.open => true,
            Some(cid) => {
                let peer = PeerId::channel_unchecked(cid);
                self.communities.dialogs.rows.iter().any(|r| r.community.id == cid)
                    || self.communities.list.iter().flatten().any(|c| c.id == cid)
                    || self.communities.dialogs.links.iter().any(|(p, _)| *p == peer)
            }
        };
        if relevant {
            self.refresh_communities();
        }
    }

    fn on_community_candidate_found(&mut self, result: Result<ChatInfo, String>) {
        if self.communities.editor.as_ref().is_some_and(|e| e.lookup_busy) {
            self.on_editor_candidate_found(result);
            return;
        }
        self.communities.members.lookup_busy = false;
        match result {
            Ok(user) if matches!(user.kind, ChatKind::User) => {
                if !self.communities.members.resolved.iter().any(|u| u.id == user.id) {
                    self.communities.members.resolved.insert(0, user.clone());
                }
                let unfolded = self.communities.unfolded;
                if let Some(com) = unfolded.and_then(|id| self.known_community(id)) {
                    let participant = user.id;
                    self.communities.members.selected = Some(user);
                    self.send(Cmd::LoadCommunityJoinedChats { id: com.id, access_hash: com.access_hash, participant });
                }
            }
            Ok(_) => self.toast = Some((l!("Введіть @username користувача", "Enter a user's @username").into(), 0.0, true)),
            Err(err) => {
                crate::errlog::record(&err);
                self.toast = Some((err, 0.0, true));
            }
        }
    }

    fn known_community(&self, id: i64) -> Option<Community> {
        self.communities
            .list
            .iter()
            .flatten()
            .chain(self.communities.dialogs.rows.iter().map(|r| &r.community))
            .find(|c| c.id == id)
            .cloned()
    }

    /// After a change: the list, the unfolded community and the chat list's rows.
    pub(super) fn refresh_communities(&mut self) {
        self.communities.chats.clear();
        self.communities.pending_counts.clear();
        self.communities.requests.clear();
        self.communities.joined_chats.clear();
        if self.communities.open {
            self.send(Cmd::LoadCommunities);
            if let Some(com) = self.communities.unfolded.and_then(|id| self.known_community(id)) {
                self.send(Cmd::LoadCommunityChats { id: com.id, access_hash: com.access_hash });
                if let Some(user) = self.communities.members.selected.clone() {
                    self.send(Cmd::LoadCommunityJoinedChats { id: com.id, access_hash: com.access_hash, participant: user.id });
                }
            }
        }
        if !self.demo {
            self.send(Cmd::ReloadDialogs);
        }
    }

    fn known_users(&self) -> Vec<ChatInfo> {
        let mut seen = HashSet::new();
        let mut users = Vec::new();
        for u in self.communities.members.resolved.iter().chain(self.chats.iter()).chain(self.contacts.iter()) {
            if matches!(u.kind, ChatKind::User) && seen.insert(u.id) {
                users.push(u.clone());
            }
        }
        users
    }

    pub(super) fn communities_view(&mut self, ui: &mut Ui) {
        self.communities_box(ui);
        self.community_editor(ui);
    }

    fn communities_box(&mut self, ui: &mut Ui) {
        if !self.communities.open {
            return;
        }
        let screen = ui.max_rect();
        ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(90));
        let editing = self.communities.editor.is_some();
        if ui.interact(screen, ui.scope_id().with("communities-bg"), Sense::CLICK).clicked() && !editing {
            self.communities.open = false;
            return;
        }
        let rect = Rect::from_center_size(screen.center(), vec2(screen.width().min(440.0) - 20.0, (screen.height() - 60.0).min(640.0)));
        glass::glass(ui.painter(), rect, Glass::panel(26.0).with_shadow());
        ui.interact(rect, ui.scope_id().with("communities-panel"), Sense::click());
        let inner = rect.shrink(18.0);
        ui.painter().text(inner.left_top() + vec2(0.0, 12.0), Align2::LEFT_CENTER, l!("Спільноти", "Communities"), FontId::proportional(17.0), ink());
        let close = Rect::from_min_size(pos2(inner.right() - 32.0, inner.top() - 4.0), vec2(32.0, 32.0));
        let esc = !editing && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        let add = Rect::from_min_size(pos2(close.left() - 36.0, close.top()), vec2(32.0, 32.0));
        if glass::icon_button(ui, add, "communities-new", Icon::Plus, false, true).on_hover_text(l!("Нова спільнота", "New community")).clicked() {
            self.open_community_create();
        }
        if glass::icon_button(ui, close, "communities-close", Icon::Close, false, true).clicked() || esc {
            self.communities.open = false;
            return;
        }
        let body = Rect::from_min_max(pos2(inner.left() - 6.0, inner.top() + 40.0), pos2(inner.right() + 6.0, inner.bottom()));
        let users = if self.communities.members.open { self.known_users() } else { Vec::new() };
        let mut child = ui.new_child(UiBuilder::new().max_rect(body));
        child.set_clip_rect(body);
        let mut action = None;
        egui::ScrollArea::vertical().id_salt("communities").auto_shrink(false).show(&mut child, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let Some(list) = &self.communities.list else {
                ui.add(egui::Spinner::new().color(ink_dim()));
                return;
            };
            if list.is_empty() {
                empty_communities_hint(ui);
                return;
            }
            for com in list {
                let unfolded = self.communities.unfolded == Some(com.id);
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::click());
                let p = ui.painter();
                if resp.hovered() || unfolded {
                    p.rect_filled(r, 14.0, glass::veil(if unfolded { 20 } else { 14 }));
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                glass::avatar(p, pos2(r.left() + 30.0, r.center().y), 19.0, &com.title, com.id, Some(Icon::Users), None);
                p.galley(pos2(r.left() + 58.0, r.center().y - 9.0), elided(ui, &com.title, 14.5, ink(), r.width() - 100.0), ink());
                icons::draw(p, Rect::from_center_size(pos2(r.right() - 20.0, r.center().y), vec2(18.0, 18.0)), if unfolded { Icon::ChevronDown } else { Icon::ChevronRight }, ink_dim());
                if resp.clicked() {
                    action = Some(PendingAction::Fold(com.clone()));
                }
                if unfolded {
                    self.draw_expanded(ui, com, &users, &mut action);
                    ui.add_space(6.0);
                }
            }
        });
        if let Some(a) = action {
            self.run_community_action(a);
        }
    }

    fn draw_expanded(&self, ui: &mut Ui, com: &Community, users: &[ChatInfo], action: &mut Option<PendingAction>) {
        let Some((about, chats)) = self.communities.chats.get(&com.id) else {
            ui.add(egui::Spinner::new().color(ink_dim()));
            return;
        };
        if !about.is_empty() {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                ui.add(egui::Label::new(egui::RichText::new(about).color(ink_dim()).size(13.0)).wrap());
            });
            ui.add_space(4.0);
        }
        for entry in chats {
            let chat = &entry.chat;
            let row = linked_row(ui, chat, entry.visible, self.textures.get(&ImgKey::Avatar(chat.id)), com.can_manage);
            if com.can_manage {
                let cross = Rect::from_center_size(pos2(row.rect.right() - 22.0, row.rect.center().y), vec2(32.0, 32.0));
                let vis_btn = Rect::from_center_size(pos2(cross.left() - 18.0, row.rect.center().y), vec2(32.0, 32.0));
                let (vis_icon, vis_tip) = if entry.visible { (Icon::EyeOff, l!("Приховати", "Hide")) } else { (Icon::Eye, l!("Показати", "Show")) };
                let vis_clicked = glass::icon_button(ui, vis_btn, ("community-vis", chat.id), vis_icon, false, true).on_hover_text(vis_tip).clicked();
                let unlink_clicked = glass::icon_button(ui, cross, ("community-unlink", chat.id), Icon::Close, false, true).on_hover_text(l!("Відв'язати", "Unlink")).clicked();
                if vis_clicked {
                    *action = Some(PendingAction::ToggleVisible(com.clone(), chat.id, entry.visible));
                } else if unlink_clicked {
                    *action = Some(PendingAction::Unlink(com.clone(), chat.clone()));
                } else if row.clicked() {
                    *action = Some(PendingAction::Open(chat.clone()));
                }
            } else if row.clicked() {
                *action = Some(PendingAction::Open(chat.clone()));
            }
        }
        if com.can_manage {
            self.draw_manager_tools(ui, com, users, action);
        }
    }

    fn draw_manager_tools(&self, ui: &mut Ui, com: &Community, users: &[ChatInfo], action: &mut Option<PendingAction>) {
        ui.add_space(4.0);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
        if glass::button(ui, r.shrink2(vec2(12.0, 0.0)), ("community-link", com.id), l!("Прив'язати чат", "Link a chat"), false, true).clicked() {
            *action = Some(PendingAction::Link(com.clone()));
        }
        let pending = self.communities.pending_counts.get(&com.id).copied().unwrap_or(0);
        let reqs = self.communities.requests.get(&com.id);
        if pending > 0 || reqs.is_some_and(|r| !r.is_empty()) {
            draw_requests_section(ui, com, pending, reqs, &self.textures, action);
        }
        ui.add_space(6.0);
        let (mr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
        let label = l!("Учасники й блокування", "Participants / Bans");
        if glass::button(ui, mr.shrink2(vec2(12.0, 0.0)), ("community-members-btn", com.id), label, false, true).clicked() {
            *action = Some(PendingAction::ToggleMembers);
        }
        if self.communities.members.open {
            draw_members_section(ui, com, &self.communities.members, &self.communities.joined_chats, users, &self.textures, action);
        }
    }

    fn run_community_action(&mut self, action: PendingAction) {
        match action {
            PendingAction::Fold(com) => {
                if self.communities.unfolded == Some(com.id) {
                    self.communities.unfolded = None;
                } else {
                    self.communities.unfolded = Some(com.id);
                    self.communities.members.selected = None;
                    if !self.communities.chats.contains_key(&com.id) {
                        self.send(Cmd::LoadCommunityChats { id: com.id, access_hash: com.access_hash });
                    }
                }
            }
            PendingAction::Open(chat) => {
                self.communities.open = false;
                self.open_found_chat(chat);
            }
            PendingAction::Link(com) => self.open_community_link(com),
            PendingAction::Unlink(com, chat) => self.ask_community_unlink(com, chat),
            PendingAction::ToggleVisible(com, peer, currently_visible) => {
                self.send(Cmd::SetCommunityLink { id: com.id, access_hash: com.access_hash, peer, linked: true, hidden: currently_visible });
            }
            PendingAction::HandleRequest(com, peer, approve) => {
                self.send(Cmd::HandleCommunityRequest { id: com.id, access_hash: com.access_hash, peer, approve });
            }
            PendingAction::HandleAllRequests(com, approve) => {
                self.send(Cmd::HandleAllCommunityRequests { id: com.id, access_hash: com.access_hash, approve });
            }
            PendingAction::ToggleMembers => {
                self.communities.members.open = !self.communities.members.open;
            }
            PendingAction::FindMember(query) => {
                self.communities.members.lookup_busy = true;
                self.send(Cmd::FindCommunityCandidate(query));
            }
            PendingAction::SelectMember(com, user) => {
                let participant = user.id;
                self.communities.members.selected = Some(user);
                self.send(Cmd::LoadCommunityJoinedChats { id: com.id, access_hash: com.access_hash, participant });
            }
            PendingAction::AskBan(com, user, unban) => self.ask_community_ban(com, user, unban),
        }
    }
}

fn empty_communities_hint(ui: &mut Ui) {
    ui.add_space(24.0);
    ui.vertical_centered(|ui| {
        icons::draw(ui.painter(), Rect::from_center_size(ui.cursor().center_top() + vec2(0.0, 18.0), vec2(36.0, 36.0)), Icon::Users, ink_dim());
        ui.add_space(44.0);
        let text = l!(
            "Ви ще не в жодній спільноті. Спільнота об'єднує групи, канали й ботів в одне ціле.",
            "You aren't in any community yet. A community joins groups, channels and bots into one."
        );
        ui.add(egui::Label::new(egui::RichText::new(text).color(ink_dim()).size(13.5)).wrap());
    });
}

fn draw_requests_section(
    ui: &mut Ui,
    com: &Community,
    pending: i32,
    reqs: Option<&Vec<CommunityLinkRequest>>,
    textures: &textures::Textures,
    action: &mut Option<PendingAction>,
) {
    ui.add_space(8.0);
    let n = reqs.map_or(pending, |r| r.len() as i32);
    let title = lp!(n, ["{n} заявка на прив'язку", "{n} заявки на прив'язку", "{n} заявок на прив'язку"], ["{n} link request", "{n} link requests"]);
    ui.horizontal(|ui| {
        ui.add_space(12.0);
        ui.label(egui::RichText::new(title).color(ink_dim()).size(12.5));
    });
    let (btns, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
    let inner = btns.shrink2(vec2(12.0, 0.0));
    let w = (inner.width() - 6.0) / 2.0;
    let approve_all = Rect::from_min_size(inner.min, vec2(w, inner.height()));
    let reject_all = Rect::from_min_size(pos2(inner.right() - w, inner.top()), vec2(w, inner.height()));
    if glass::button(ui, approve_all, ("community-req-all-ok", com.id), l!("Схвалити всі", "Approve all"), true, n > 0).clicked() {
        *action = Some(PendingAction::HandleAllRequests(com.clone(), true));
    }
    if glass::button(ui, reject_all, ("community-req-all-no", com.id), l!("Відхилити всі", "Reject all"), false, n > 0).clicked() {
        *action = Some(PendingAction::HandleAllRequests(com.clone(), false));
    }
    let Some(list) = reqs else {
        ui.add(egui::Spinner::new().color(ink_dim()));
        return;
    };
    for req in list {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
        let p = ui.painter();
        glass::avatar(p, pos2(r.left() + 36.0, r.center().y), 14.0, &req.chat.title, req.chat.id.bot_api_dialog_id_unchecked(), kind_icon(req.chat.kind), textures.get(&ImgKey::Avatar(req.chat.id)));
        p.galley(pos2(r.left() + 58.0, r.top() + 5.0), elided(ui, &req.chat.title, 13.5, ink(), r.width() - 134.0), ink());
        let mut base = if req.requested_by.is_empty() {
            l!("Запит", "Request").to_owned()
        } else {
            let who = &req.requested_by;
            lf!("від {who}", "from {who}")
        };
        if let Some(when) = format_request_date(req.date) {
            base = format!("{base} · {when}");
        }
        let sub = if req.visible { base } else { format!("{base} · {}", l!("приховано", "hidden")) };
        let g = elided(ui, &sub, 12.0, ink_dim(), r.width() - 150.0);
        let sub_w = g.size().x;
        p.galley(pos2(r.left() + 58.0, r.bottom() - 18.0), g, ink_dim());
        if !req.visible {
            icons::draw(p, Rect::from_center_size(pos2(r.left() + 58.0 + sub_w + 10.0, r.bottom() - 11.0), vec2(12.0, 12.0)), Icon::EyeOff, ink_dim());
        }
        let no = Rect::from_center_size(pos2(r.right() - 22.0, r.center().y), vec2(32.0, 32.0));
        let ok = Rect::from_center_size(pos2(no.left() - 18.0, r.center().y), vec2(32.0, 32.0));
        let ok_clicked = glass::icon_button(ui, ok, ("community-req-ok", req.chat.id), Icon::Check, true, true).on_hover_text(l!("Схвалити", "Approve")).clicked();
        let no_clicked = glass::icon_button(ui, no, ("community-req-no", req.chat.id), Icon::Close, false, true).on_hover_text(l!("Відхилити", "Reject")).clicked();
        if ok_clicked {
            *action = Some(PendingAction::HandleRequest(com.clone(), req.chat.id, true));
        } else if no_clicked {
            *action = Some(PendingAction::HandleRequest(com.clone(), req.chat.id, false));
        }
    }
}

fn format_request_date(date: i32) -> Option<String> {
    if date <= 0 {
        return None;
    }
    let ts = jiff::Timestamp::from_second(date as i64).ok()?;
    Some(ts.to_zoned(jiff::tz::TimeZone::system()).strftime("%d.%m %H:%M").to_string())
}

fn draw_members_section(
    ui: &mut Ui,
    com: &Community,
    members: &MembersTool,
    joined_chats: &HashMap<(i64, PeerId), Vec<ChatInfo>>,
    users: &[ChatInfo],
    textures: &textures::Textures,
    action: &mut Option<PendingAction>,
) {
    ui.add_space(6.0);
    // Use egui temp state because `members` is borrowed immutably while drawing the scroll area.
    let field_id = ui.scope_id().with(("community-member-query", com.id));
    let mut draft = ui.ctx().data_mut(|d| d.get_temp::<String>(field_id).unwrap_or_default());
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    let inner = row.shrink2(vec2(12.0, 0.0));
    let find_w = 78.0;
    let tf = Rect::from_min_size(inner.min, vec2(inner.width() - find_w - 6.0, 34.0));
    let resp = glass::text_field(ui, tf, &mut draft, l!("@username учасника", "Participant @username"), false);
    ui.ctx().data_mut(|d| d.insert_temp(field_id, draft.clone()));
    let find_r = Rect::from_min_size(pos2(tf.right() + 6.0, tf.top()), vec2(find_w, 34.0));
    let can_find = !draft.trim().is_empty() && !members.lookup_busy;
    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    if (glass::button(ui, find_r, ("community-member-find", com.id), l!("Знайти", "Find"), false, can_find).clicked() || enter) && can_find {
        ui.ctx().data_mut(|d| d.insert_temp(field_id, String::new()));
        *action = Some(PendingAction::FindMember(draft.trim().to_owned()));
    }
    ui.add_space(4.0);
    for user in users.iter().take(6) {
        let selected = members.selected.as_ref().is_some_and(|s| s.id == user.id);
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
        let p = ui.painter();
        if selected || resp.hovered() {
            p.rect_filled(r.shrink2(vec2(12.0, 0.0)), 10.0, glass::veil(if selected { 22 } else { 14 }));
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        glass::avatar(p, pos2(r.left() + 34.0, r.center().y), 13.0, &user.title, user.id.bot_api_dialog_id_unchecked(), Some(Icon::User), textures.get(&ImgKey::Avatar(user.id)));
        p.galley(pos2(r.left() + 54.0, r.center().y - 8.0), elided(ui, &user.title, 13.5, ink(), r.width() - 80.0), ink());
        if resp.clicked() {
            *action = Some(PendingAction::SelectMember(com.clone(), user.clone()));
        }
    }
    let Some(sel) = &members.selected else { return };
    ui.add_space(6.0);
    let name = &sel.title;
    ui.horizontal(|ui| {
        ui.add_space(12.0);
        ui.label(egui::RichText::new(lf!("Чати учасника: {name}", "Joined chats: {name}")).color(ink_dim()).size(12.5));
    });
    match joined_chats.get(&(com.id, sel.id)) {
        None => {
            ui.add(egui::Spinner::new().color(ink_dim()));
        }
        Some(list) if list.is_empty() => {
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                ui.label(egui::RichText::new(l!("Немає приєднаних чатів у цій спільноті", "No joined chats in this community")).color(ink_dim()).size(12.5));
            });
        }
        Some(list) => {
            for chat in list {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
                let p = ui.painter();
                glass::avatar(p, pos2(r.left() + 42.0, r.center().y), 12.0, &chat.title, chat.id.bot_api_dialog_id_unchecked(), kind_icon(chat.kind), textures.get(&ImgKey::Avatar(chat.id)));
                let label = if chat.last_text.is_empty() { chat.title.clone() } else { format!("{} · {}", chat.title, chat.last_text) };
                p.galley(pos2(r.left() + 62.0, r.center().y - 8.0), elided(ui, &label, 12.5, ink(), r.width() - 84.0), ink());
            }
        }
    }
    let (br, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
    let inner = br.shrink2(vec2(12.0, 0.0));
    let w = (inner.width() - 6.0) / 2.0;
    let ban_r = Rect::from_min_size(inner.min, vec2(w, inner.height()));
    let unban_r = Rect::from_min_size(pos2(inner.right() - w, inner.top()), vec2(w, inner.height()));
    if glass::button(ui, ban_r, ("community-ban", com.id, sel.id), l!("Заблокувати", "Ban"), false, true).clicked() {
        *action = Some(PendingAction::AskBan(com.clone(), sel.clone(), false));
    }
    if glass::button(ui, unban_r, ("community-unban", com.id, sel.id), l!("Розблокувати", "Unban"), false, true).clicked() {
        *action = Some(PendingAction::AskBan(com.clone(), sel.clone(), true));
    }
}

/// A linked chat under its community, indented, with its kind and optional hidden badge.
fn linked_row(ui: &mut Ui, c: &ChatInfo, visible: bool, tex: Option<&TextureHandle>, can_manage: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(r, 12.0, glass::veil(14));
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    glass::avatar(p, pos2(r.left() + 44.0, r.center().y), 15.0, &c.title, c.id.bot_api_dialog_id_unchecked(), kind_icon(c.kind), tex);
    let right_pad = if can_manage { 148.0 } else if !visible { 104.0 } else { 80.0 };
    p.galley(pos2(r.left() + 68.0, r.top() + 5.0), elided(ui, &c.title, 14.0, ink(), r.width() - right_pad), ink());
    let kind = match c.kind {
        ChatKind::Channel => l!("канал", "channel"),
        ChatKind::Bot => l!("бот", "bot"),
        ChatKind::Group => l!("група", "group"),
        _ => l!("чат", "chat"),
    };
    let sub = if visible { kind.to_owned() } else { format!("{kind} · {}", l!("приховано", "hidden")) };
    let g = elided(ui, &sub, 12.5, ink_dim(), r.width() - right_pad);
    let sub_w = g.size().x;
    p.galley(pos2(r.left() + 68.0, r.bottom() - 19.0), g, ink_dim());
    if !visible {
        icons::draw(p, Rect::from_center_size(pos2(r.left() + 68.0 + sub_w + 11.0, r.bottom() - 11.0), vec2(13.0, 13.0)), Icon::EyeOff, ink_dim());
    }
    resp
}
