//! Communities in the chat list: a row with the unread total that folds its linked chats, kept
//! on the server. "All chats" interleaves pinned chats and communities in server order; folders
//! and the archive include only communities that have at least one linked chat there.

use std::collections::HashMap;

use super::chatlist::{Reorder, RowsOut};
use super::*;
use crate::backend::{CommunityDialog, CommunityDialogs, PinnedSlot};

/// How far linked chats sit in from their community.
const INDENT: f32 = 16.0;

/// A stretch of the chat list.
pub(super) enum Block<'a> {
    Chats { rows: Vec<&'a ChatInfo>, pinned: usize },
    Community { row: &'a CommunityDialog, chats: Vec<&'a ChatInfo> },
}

/// What was asked of a community row.
pub(super) enum Pick {
    Toggle(i64),
    About(i64),
    Link(i64),
    Pin(i64),
    Mute(i64),
}

/// Groups chats into community blocks in "All chats", keeping empty communities visible.
#[cfg(test)]
pub(super) fn blocks<'a>(rows: &[&'a ChatInfo], pinned: usize, d: &'a CommunityDialogs) -> Vec<Block<'a>> {
    blocks_in(rows, pinned, d, false)
}

/// Groups chats by community. When `filter_empty` is set (folders and the archive), only
/// communities with at least one unpinned chat in `rows` appear, and folder pins stay on top.
pub(super) fn blocks_in<'a>(rows: &[&'a ChatInfo], pinned: usize, d: &'a CommunityDialogs, filter_empty: bool) -> Vec<Block<'a>> {
    let link: HashMap<PeerId, i64> = d.links.iter().copied().collect();
    let owner = |c: &ChatInfo| link.get(&c.id).and_then(|id| d.rows.iter().position(|r| r.community.id == *id));
    let pinned_chats = &rows[..pinned];
    let unpinned_chats = &rows[pinned..];
    let mut members: Vec<Vec<&ChatInfo>> = vec![Vec::new(); d.rows.len()];
    for c in unpinned_chats {
        if let Some(i) = owner(c) {
            members[i].push(c);
        }
    }
    let mut out = Vec::new();
    let mut placed = vec![false; d.rows.len()];
    if filter_empty {
        if pinned > 0 {
            out.push(Block::Chats { rows: pinned_chats.to_vec(), pinned });
        }
    } else {
        push_interleaved_pins(&mut out, pinned_chats, d, &mut members, &mut placed);
    }
    let mut run = Vec::new();
    for c in unpinned_chats {
        match owner(c) {
            Some(i) if placed[i] => {}
            Some(i) => {
                placed[i] = true;
                if !run.is_empty() {
                    out.push(Block::Chats { rows: std::mem::take(&mut run), pinned: 0 });
                }
                out.push(Block::Community { row: &d.rows[i], chats: std::mem::take(&mut members[i]) });
            }
            None => run.push(*c),
        }
    }
    if !run.is_empty() {
        out.push(Block::Chats { rows: run, pinned: 0 });
    }
    if !filter_empty {
        // None of its chats are loaded: the row itself is still a dialog in "All chats".
        for (i, r) in d.rows.iter().enumerate().filter(|(i, _)| !placed[*i]) {
            out.push(Block::Community { row: r, chats: std::mem::take(&mut members[i]) });
        }
    }
    out
}

/// Emits pinned chats and pinned communities in exact server order, appending any unrecorded pins after.
fn push_interleaved_pins<'a>(
    out: &mut Vec<Block<'a>>,
    pinned_chats: &[&'a ChatInfo],
    d: &'a CommunityDialogs,
    members: &mut [Vec<&'a ChatInfo>],
    placed: &mut [bool],
) {
    let mut emitted_chats = vec![false; pinned_chats.len()];
    let mut pin_run: Vec<&'a ChatInfo> = Vec::new();
    let flush = |out: &mut Vec<Block<'a>>, run: &mut Vec<&'a ChatInfo>| {
        if !run.is_empty() {
            let n = run.len();
            out.push(Block::Chats { rows: std::mem::take(run), pinned: n });
        }
    };
    for slot in &d.pinned_order {
        match *slot {
            PinnedSlot::Chat(pid) => {
                if let Some(j) = pinned_chats.iter().position(|c| c.id == pid)
                    && !emitted_chats[j]
                {
                    emitted_chats[j] = true;
                    pin_run.push(pinned_chats[j]);
                }
            }
            PinnedSlot::Community(cid) => {
                if let Some(i) = d.rows.iter().position(|r| r.community.id == cid && r.pinned)
                    && !placed[i]
                {
                    flush(out, &mut pin_run);
                    placed[i] = true;
                    out.push(Block::Community { row: &d.rows[i], chats: std::mem::take(&mut members[i]) });
                }
            }
        }
    }
    for (j, c) in pinned_chats.iter().enumerate() {
        if !emitted_chats[j] {
            pin_run.push(*c);
        }
    }
    flush(out, &mut pin_run);
    for i in 0..d.rows.len() {
        if d.rows[i].pinned && !placed[i] {
            placed[i] = true;
            out.push(Block::Community { row: &d.rows[i], chats: std::mem::take(&mut members[i]) });
        }
    }
}

/// Unread messages of the linked chats: those that notify, and the muted rest.
pub(super) fn totals(chats: &[&ChatInfo], muted: bool) -> (i32, i32) {
    let (mut loud, mut quiet) = (0i32, 0i32);
    for c in chats {
        let n = c.unread.max(c.unread_mark as i32);
        if muted || c.muted {
            quiet = quiet.saturating_add(n);
        } else {
            loud = loud.saturating_add(n);
        }
    }
    (loud, quiet)
}

/// The community's row: names of its chats as the preview, as the archive row does.
fn community_row(ui: &mut Ui, row: &CommunityDialog, chats: &[&ChatInfo], tex: Option<&TextureHandle>, density: settings::Density) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), density.row_h()), Sense::click());
    let title = &row.community.title;
    let open = !row.collapsed;
    let (loud, quiet) = totals(chats, row.muted);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, title));
    let hover = ui.ctx().animate_bool(resp.id, resp.hovered());
    let p = ui.painter();
    if open {
        p.rect_filled(rect, 20.0, glass::veil(10));
    }
    if hover > 0.0 {
        p.rect_filled(rect, 20.0, glass::veil((hover * 14.0) as u8));
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let (above, below) = density.lines();
    let mid = rect.center().y;
    let r = density.avatar_r();
    glass::avatar(p, pos2(rect.left() + 10.0 + r, mid), r, title, row.community.id, Some(Icon::Users), tex);
    let x = rect.left() + 20.0 + r * 2.0;
    let chevron = Rect::from_center_size(pos2(rect.right() - 20.0, mid - above + 9.0), vec2(16.0, 16.0));
    icons::draw(p, chevron, if open { Icon::ChevronDown } else { Icon::ChevronRight }, ink_dim());
    let newest = chats.iter().max_by_key(|c| c.last_ts).map_or("", |c| c.last_time.as_str());
    let time = elided(ui, newest, 12.0, ink_dim(), 80.0);
    let time_w = time.size().x;
    p.galley(pos2(chevron.left() - 4.0 - time_w, mid - above + 2.0), time, ink_dim());
    let mute_w = if row.muted { 18.0 } else { 0.0 };
    let name = elided(ui, title, 15.0, ink(), chevron.left() - x - time_w - 12.0 - mute_w);
    let name_w = name.size().x;
    p.galley(pos2(x, mid - above), name, ink());
    if row.muted {
        icons::draw(p, Rect::from_center_size(pos2(x + name_w + 11.0, mid - above + 9.0), vec2(13.0, 13.0)), Icon::Muted, ink_dim());
    }
    let shown = if loud > 0 { loud } else { quiet };
    let badge_w = if shown > 0 {
        let label = if shown > 999 { "999+".to_owned() } else { shown.to_string() };
        let g = elided(ui, &label, 12.0, glass::ON_DARK, 60.0);
        let bw = (g.size().x + 14.0).max(22.0);
        let b = Rect::from_min_size(pos2(rect.right() - 12.0 - bw, mid + below - 2.0), vec2(bw, 22.0));
        // Grey when only muted chats have something new, as on a chat row.
        let (tint, alpha) = if loud > 0 { (ACCENT, 230) } else { (Color32::from_rgb(150, 158, 190), 120) };
        glass::glass(p, b, Glass::tinted(11.0, tint, alpha));
        p.galley(b.center() - g.size() / 2.0, g, glass::ON_DARK);
        bw + 8.0
    } else {
        0.0
    };
    let pin_w = if row.pinned {
        let pin_rect = Rect::from_center_size(pos2(rect.right() - 20.0 - badge_w, mid + below + 9.0), vec2(14.0, 14.0));
        icons::draw(p, pin_rect, Icon::Pin, ink_dim());
        20.0
    } else {
        0.0
    };
    let names = chats.iter().map(|c| c.title.as_str()).collect::<Vec<_>>().join(", ");
    let preview = if names.is_empty() { l!("Немає чатів у вашому списку", "No chats in your list").to_owned() } else { names };
    p.galley(pos2(x, mid + below), elided(ui, &preview, 13.5, ink_dim(), rect.right() - x - badge_w - pin_w - 14.0), ink_dim());
    resp
}

impl App {
    /// The chat rows grouped by communities (search stays flat).
    pub(super) fn chat_blocks(&self, ui: &mut Ui, rows: &[&ChatInfo], pinned: usize, query: &str, drag: &mut Option<(Option<i32>, Reorder<PeerId>)>, pick: &mut Option<Pick>) -> RowsOut {
        let d = &self.communities.dialogs;
        if !query.is_empty() || d.rows.is_empty() {
            return self.chat_rows(ui, rows, pinned, drag);
        }
        let mut out = RowsOut::default();
        for block in blocks_in(rows, pinned, d, self.folder.is_some()) {
            let part = match block {
                Block::Chats { rows, pinned } => self.chat_rows(ui, &rows, pinned, drag),
                Block::Community { row, chats } => self.community_block(ui, row, &chats, drag, pick),
            };
            out.clicked = out.clicked.or(part.clicked);
            out.menu = out.menu.or(part.menu);
            out.dropped = out.dropped.or(part.dropped);
        }
        out
    }

    fn community_block(&self, ui: &mut Ui, row: &CommunityDialog, chats: &[&ChatInfo], drag: &mut Option<(Option<i32>, Reorder<PeerId>)>, pick: &mut Option<Pick>) -> RowsOut {
        let density = self.settings.density;
        let id = row.community.id;
        let tex = self.textures.get(&ImgKey::Avatar(PeerId::channel_unchecked(id)));
        let resp = community_row(ui, row, chats, tex, density);
        if resp.clicked() {
            *pick = Some(Pick::Toggle(id));
        }
        resp.context_menu(|ui| {
            ui.set_min_width(210.0);
            let (icon, label) = if row.collapsed { (Icon::ChevronDown, l!("Розгорнути", "Expand")) } else { (Icon::ChevronUp, l!("Згорнути", "Collapse")) };
            if glass::menu_button(ui, icon, label).clicked() {
                *pick = Some(Pick::Toggle(id));
            }
            if glass::menu_button(ui, Icon::Users, l!("Про спільноту", "About community")).clicked() {
                *pick = Some(Pick::About(id));
            }
            if row.community.can_manage && glass::menu_button(ui, Icon::Link, l!("Прив'язати чат", "Link a chat")).clicked() {
                *pick = Some(Pick::Link(id));
            }
            let (pin_icon, pin_label) = if row.pinned { (Icon::PinOff, l!("Відкріпити", "Unpin")) } else { (Icon::Pin, l!("Закріпити", "Pin")) };
            if glass::menu_button(ui, pin_icon, pin_label).clicked() {
                *pick = Some(Pick::Pin(id));
            }
            let (mute_icon, mute_label) = if row.muted { (Icon::Bell, l!("Увімкнути сповіщення", "Unmute")) } else { (Icon::BellOff, l!("Вимкнути сповіщення", "Mute")) };
            if glass::menu_button(ui, mute_icon, mute_label).clicked() {
                *pick = Some(Pick::Mute(id));
            }
        });
        // A folded community keeps the open chat in sight.
        let open: Vec<&ChatInfo> = chats.iter().copied().filter(|c| self.selected == Some(c.id)).collect();
        let time = if glass::calm() { 0.0 } else { 0.18 };
        let t = ui.ctx().animate_bool_with_time(ui.scope_id().with(("community-fold", id)), !row.collapsed, time);
        let step = density.row_h() + ui.spacing().item_spacing.y;
        let height = |n: usize| (n as f32 * step - ui.spacing().item_spacing.y).max(0.0);
        let h = egui::lerp(height(open.len())..=height(chats.len()), t);
        let shown: &[&ChatInfo] = if t > 0.0 { chats } else { &open };
        if shown.is_empty() || h <= 0.0 {
            return RowsOut::default();
        }
        let (slot, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
        let area = Rect::from_min_max(pos2(slot.left() + INDENT, slot.top()), slot.max);
        let mut child = ui.new_child(UiBuilder::new().max_rect(area).id_salt(("community-chats", id)));
        child.set_clip_rect(area.intersect(ui.clip_rect()));
        self.chat_rows(&mut child, shown, 0, drag)
    }

    /// Acts on a community row after the list is drawn.
    pub(super) fn community_pick(&mut self, pick: Pick) {
        match pick {
            Pick::Toggle(id) => {
                let Some(r) = self.communities.dialogs.rows.iter_mut().find(|r| r.community.id == id) else { return };
                r.collapsed = !r.collapsed;
                let cmd = Cmd::ToggleCommunityCollapsed { id, access_hash: r.community.access_hash, collapsed: r.collapsed };
                self.send(cmd);
            }
            Pick::About(id) => self.open_community(id),
            Pick::Link(id) => {
                if let Some(r) = self.communities.dialogs.rows.iter().find(|r| r.community.id == id) {
                    let com = r.community.clone();
                    self.open_community_link(com);
                }
            }
            Pick::Pin(id) => {
                let Some((access_hash, next)) = self.communities.dialogs.rows.iter().find(|r| r.community.id == id).map(|r| (r.community.access_hash, !r.pinned)) else {
                    return;
                };
                self.on_community_pinned(id, next);
                self.send(Cmd::SetCommunityPinned { id, access_hash, pinned: next });
            }
            Pick::Mute(id) => {
                let Some((access_hash, next)) = self.communities.dialogs.rows.iter().find(|r| r.community.id == id).map(|r| (r.community.access_hash, !r.muted)) else {
                    return;
                };
                self.on_community_muted(id, next);
                self.send(Cmd::SetCommunityMuted { id, access_hash, muted: next });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{Community, Presence};

    fn chat(id: i64, unread: i32, muted: bool) -> ChatInfo {
        ChatInfo {
            id: PeerId::user_unchecked(id),
            title: id.to_string(),
            kind: ChatKind::Group,
            last_text: String::new(),
            last_spans: Vec::new(),
            last_time: String::new(),
            last_ts: 0,
            unread,
            pinned: false,
            contact: false,
            muted,
            archived: false,
            unread_mark: false,
            draft: String::new(),
            presence: Presence::None,
            forum: false,
            joined: true,
            can_post: true,
            read_out: 0,
            read_in: 0,
            unread_mentions: 0,
            unread_reactions: 0,
            noforwards: false,
            can_pin: false,
            restricted: None,
            emoji_status: None,
            emoji_until: None,
            paid_stars: None,
            bot_verification_icon: None,
        }
    }

    fn row(id: i64, pinned: bool) -> CommunityDialog {
        CommunityDialog { community: Community { id, access_hash: 0, title: String::new(), can_manage: false }, pinned, muted: false, collapsed: false }
    }

    /// Each block as ids: chats as they are, a community as its negative id, then its chats.
    fn shape(b: &[Block]) -> Vec<Vec<i64>> {
        let ids = |c: &[&ChatInfo]| c.iter().map(|c| c.id.bot_api_dialog_id_unchecked()).collect::<Vec<_>>();
        b.iter()
            .map(|b| match b {
                Block::Chats { rows, .. } => ids(rows),
                Block::Community { row, chats } => std::iter::once(-row.community.id).chain(ids(chats)).collect(),
            })
            .collect()
    }

    #[test]
    fn a_community_stands_where_its_newest_chat_was() {
        let c: Vec<ChatInfo> = (1..=5).map(|i| chat(i, 0, false)).collect();
        let rows: Vec<&ChatInfo> = c.iter().collect();
        let d = CommunityDialogs { rows: vec![row(70, false)], links: vec![(c[2].id, 70), (c[4].id, 70), (c[0].id, 70)], pinned_order: Vec::new() };
        // The first chat is pinned: it stays on top even though it is linked.
        assert_eq!(shape(&blocks(&rows, 1, &d)), vec![vec![1], vec![2], vec![-70, 3, 5], vec![4]]);
    }

    #[test]
    fn pinned_and_empty_communities_keep_a_row() {
        let c: Vec<ChatInfo> = (1..=2).map(|i| chat(i, 0, false)).collect();
        let rows: Vec<&ChatInfo> = c.iter().collect();
        let d = CommunityDialogs { rows: vec![row(70, false), row(71, true)], links: vec![(c[1].id, 71)], pinned_order: Vec::new() };
        assert_eq!(shape(&blocks(&rows, 0, &d)), vec![vec![-71, 2], vec![1], vec![-70]]);
    }

    #[test]
    fn pinned_order_interleaves_chats_and_communities() {
        let c: Vec<ChatInfo> = (1..=4).map(|i| chat(i, 0, false)).collect();
        let rows: Vec<&ChatInfo> = c.iter().collect();
        let d = CommunityDialogs {
            rows: vec![row(70, true), row(71, true)],
            links: vec![(c[3].id, 70)],
            pinned_order: vec![
                PinnedSlot::Community(71),
                PinnedSlot::Chat(c[0].id),
                PinnedSlot::Community(70),
                PinnedSlot::Chat(c[1].id),
            ],
        };
        assert_eq!(shape(&blocks(&rows, 2, &d)), vec![vec![-71], vec![1], vec![-70, 4], vec![2], vec![3]]);
    }

    #[test]
    fn folder_grouping_omits_empty_and_unrelated_communities() {
        let c: Vec<ChatInfo> = (1..=4).map(|i| chat(i, 0, false)).collect();
        let rows: Vec<&ChatInfo> = c.iter().collect();
        let d = CommunityDialogs {
            rows: vec![row(70, true), row(71, false), row(72, false)],
            links: vec![(c[0].id, 70), (c[2].id, 71), (c[3].id, 71)],
            pinned_order: vec![PinnedSlot::Community(70)],
        };
        // Chat 1 is pinned in the folder so community 70 has no unpinned chats left; 72 has no links here.
        assert_eq!(shape(&blocks_in(&rows, 1, &d, true)), vec![vec![1], vec![2], vec![-71, 3, 4]]);
    }

    #[test]
    fn totals_split_muted_chats() {
        let (a, b, m) = (chat(1, 2, false), chat(2, 5, true), ChatInfo { unread_mark: true, ..chat(3, 0, false) });
        assert_eq!(totals(&[&a, &b, &m], false), (3, 5));
        assert_eq!(totals(&[&a, &b, &m], true), (0, 8));
    }
}
