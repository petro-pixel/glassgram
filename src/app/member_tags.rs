//! Member tags (2026): "Add tag" / "Edit tag" in a member's menu in the info panel opens a small
//! box; admins who may manage tags set anyone's, members their own unless the group forbids it.
//! A changed tag, ours or a live update, goes into the members list and the loaded history.

use super::*;
use crate::backend::{ChatDetails, Member, MemberRole, TAG_MAX};

#[derive(Default)]
pub(super) struct MemberTags {
    editor: Option<Editor>,
}

/// A tag being written for a member.
struct Editor {
    peer: PeerId,
    user: PeerId,
    name: String,
    tag: String,
}

/// We may tag this row: ordinary members only (admins carry their title instead); anyone for
/// admins who manage tags, our own row (shown as Saved Messages) unless the group forbids it.
pub(super) fn may_tag(m: &Member, d: &ChatDetails) -> bool {
    m.role == MemberRole::Member && (d.my_rights.is_some_and(|r| r.manage_ranks) || (m.chat.kind == ChatKind::Saved && d.tag_self))
}

/// "Add tag" / "Edit tag" in a member's menu.
pub(super) fn tag_menu(ui: &mut Ui, m: &Member) -> bool {
    let label = if m.rank.is_empty() { l!("Додати тег", "Add tag") } else { l!("Змінити тег", "Edit tag") };
    glass::menu_button(ui, Icon::Tag, label).clicked()
}

impl App {
    pub(super) fn open_member_tag(&mut self, peer: PeerId, m: &Member) {
        self.member_tags.editor = Some(Editor { peer, user: m.chat.id, name: m.chat.title.clone(), tag: m.rank.clone() });
    }

    pub(super) fn member_tag_open(&self) -> bool {
        self.member_tags.editor.is_some()
    }

    /// The box: whose tag, the field with what is left of the limit, Cancel and Save.
    pub(super) fn member_tag_view(&mut self, ui: &mut Ui) {
        if self.member_tags.editor.is_none() {
            return;
        }
        let inner = super::polls::modal(ui, "member-tag", 400.0, 190.0);
        let Some(e) = &mut self.member_tags.editor else { return };
        let p = ui.painter().clone();
        p.text(inner.left_top(), Align2::LEFT_TOP, l!("Тег учасника", "Member tag"), FontId::proportional(17.0), ink());
        let about = lf!("Тег видно біля імені {} у групі.", "The tag is shown next to {}'s name in the group.", e.name);
        let about = p.layout(about, FontId::proportional(12.5), ink_dim(), inner.width());
        let about_h = about.size().y;
        p.galley(pos2(inner.left(), inner.top() + 28.0), about, ink_dim());
        let field = Rect::from_min_size(pos2(inner.left(), inner.top() + 36.0 + about_h), vec2(inner.width(), 38.0));
        let resp = glass::text_field(ui, field, &mut e.tag, l!("Тег", "Tag"), false);
        if !resp.has_focus() && e.tag.is_empty() {
            resp.request_focus();
        }
        if e.tag.chars().count() > TAG_MAX {
            e.tag = e.tag.chars().take(TAG_MAX).collect();
        }
        let left = TAG_MAX - e.tag.chars().count();
        p.text(pos2(field.right() - 14.0, field.center().y), Align2::RIGHT_CENTER, left.to_string(), FontId::proportional(12.5), ink_dim());
        let buttons = Rect::from_min_max(pos2(inner.left(), inner.bottom() - 36.0), inner.max);
        let half = (buttons.width() - 8.0) / 2.0;
        let esc = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let cancel = glass::button(ui, Rect::from_min_size(buttons.min, vec2(half, buttons.height())), "member-tag-cancel", l!("Скасувати", "Cancel"), false, true).clicked();
        let save = glass::button(ui, Rect::from_min_size(pos2(buttons.right() - half, buttons.top()), vec2(half, buttons.height())), "member-tag-save", l!("Зберегти", "Save"), true, true).clicked();
        if save || enter {
            // An empty tag takes it off.
            let cmd = Cmd::SetMemberTag { peer: e.peer, user: e.user, tag: e.tag.trim().to_owned() };
            self.member_tags.editor = None;
            self.send(cmd);
        } else if cancel || esc {
            self.member_tags.editor = None;
        }
    }

    /// Someone's tag changed: the members list, and their messages by name (they carry no sender id).
    pub(super) fn on_member_tag(&mut self, chat: PeerId, user: PeerId, name: &str, tag: String) {
        if let Some(info) = self.info.as_mut().filter(|i| i.peer == chat) {
            let _ = info;
            self.retag_member(user, &tag);
        }
        if name.is_empty() {
            return;
        }
        let rank = (!tag.trim().is_empty()).then_some(tag);
        for m in self.history.get_mut(&chat).into_iter().flatten().filter(|m| !m.out && m.sender == name) {
            m.rank = rank.clone();
        }
    }
}
