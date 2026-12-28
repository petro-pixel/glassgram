//! Creating a community, linking or unlinking chats/bots, and banning/unbanning participants.
//! Every action that changes what other people see ends in a separate confirmation step.

use super::*;
use crate::backend::Community;

pub(super) enum Mode {
    Create,
    Link(Community),
    Unlink(Community, ChatInfo),
    Ban(Community, ChatInfo, bool),
}

/// The box above "Communities".
pub(super) struct Editor {
    mode: Mode,
    title: String,
    about: String,
    query: String,
    lookup: String,
    pub(super) lookup_busy: bool,
    hidden: bool,
    /// `None` — waiting for the server.
    candidates: Option<Vec<ChatInfo>>,
    picked: Option<ChatInfo>,
    confirming: bool,
    busy: bool,
}

impl Editor {
    fn new(mode: Mode) -> Self {
        let confirming = matches!(mode, Mode::Unlink(..) | Mode::Ban(..));
        Self {
            mode,
            title: String::new(),
            about: String::new(),
            query: String::new(),
            lookup: String::new(),
            lookup_busy: false,
            hidden: false,
            candidates: None,
            picked: None,
            confirming,
            busy: false,
        }
    }

    fn ready(&self) -> bool {
        self.picked.is_some() && (!matches!(self.mode, Mode::Create) || !self.title.trim().is_empty())
    }

    fn is_direct_confirm(&self) -> bool {
        matches!(self.mode, Mode::Unlink(..) | Mode::Ban(..))
    }

    /// The question and the button that answers it.
    fn question(&self) -> (String, &'static str) {
        let chat = self.picked.as_ref().map_or("", |c| c.title.as_str());
        match &self.mode {
            Mode::Create => {
                let title = self.title.trim();
                (
                    lf!("Створити спільноту «{title}» і прив'язати до неї «{chat}»? Чат показуватиметься як частина спільноти.", "Create the community “{title}” and link “{chat}” to it? The chat will be shown as part of the community."),
                    l!("Створити", "Create"),
                )
            }
            Mode::Link(com) => {
                let title = &com.title;
                (lf!("Прив'язати «{chat}» до спільноти «{title}»? Чат показуватиметься як її частина.", "Link “{chat}” to the community “{title}”? The chat will be shown as part of it."), l!("Прив'язати", "Link"))
            }
            Mode::Unlink(com, c) => {
                let (title, chat) = (&com.title, &c.title);
                (lf!("Відв'язати «{chat}» від спільноти «{title}»? Сам чат залишиться.", "Unlink “{chat}” from the community “{title}”? The chat itself stays."), l!("Відв'язати", "Unlink"))
            }
            Mode::Ban(com, user, false) => {
                let (title, name) = (&com.title, &user.title);
                (
                    lf!("Заблокувати «{name}» у спільноті «{title}»? Учасник втратить доступ до чатів спільноти.", "Ban “{name}” in the community “{title}”? The participant will lose access to the community's chats."),
                    l!("Заблокувати", "Ban"),
                )
            }
            Mode::Ban(com, user, true) => {
                let (title, name) = (&com.title, &user.title);
                (lf!("Розблокувати «{name}» у спільноті «{title}»?", "Unban “{name}” in the community “{title}”?"), l!("Розблокувати", "Unban"))
            }
        }
    }

    fn command(&self) -> Option<Cmd> {
        Some(match &self.mode {
            Mode::Create => Cmd::CreateCommunity { title: self.title.trim().to_owned(), about: self.about.trim().to_owned(), peer: self.picked.as_ref()?.id, hidden: self.hidden },
            Mode::Link(c) => Cmd::SetCommunityLink { id: c.id, access_hash: c.access_hash, peer: self.picked.as_ref()?.id, linked: true, hidden: self.hidden },
            Mode::Unlink(c, chat) => Cmd::SetCommunityLink { id: c.id, access_hash: c.access_hash, peer: chat.id, linked: false, hidden: false },
            Mode::Ban(c, user, unban) => Cmd::SetCommunityBan { id: c.id, access_hash: c.access_hash, participant: user.id, unban: *unban },
        })
    }
}

impl App {
    pub(super) fn open_community_create(&mut self) {
        self.communities.editor = Some(Editor::new(Mode::Create));
        self.send(Cmd::LoadCommunityCandidates);
    }

    pub(super) fn open_community_link(&mut self, com: Community) {
        self.communities.editor = Some(Editor::new(Mode::Link(com)));
        self.send(Cmd::LoadCommunityCandidates);
    }

    pub(super) fn ask_community_unlink(&mut self, com: Community, chat: ChatInfo) {
        self.communities.editor = Some(Editor::new(Mode::Unlink(com, chat)));
    }

    pub(super) fn ask_community_ban(&mut self, com: Community, user: ChatInfo, unban: bool) {
        self.communities.editor = Some(Editor::new(Mode::Ban(com, user, unban)));
    }

    pub(super) fn on_community_candidates(&mut self, list: Vec<ChatInfo>) {
        if let Some(e) = &mut self.communities.editor {
            e.candidates = Some(list);
        }
    }

    pub(super) fn on_editor_candidate_found(&mut self, result: Result<ChatInfo, String>) {
        let Some(e) = &mut self.communities.editor else { return };
        e.lookup_busy = false;
        match result {
            Ok(chat) => {
                if matches!(chat.kind, ChatKind::Group | ChatKind::Channel | ChatKind::Bot) {
                    let list = e.candidates.get_or_insert_with(Vec::new);
                    if !list.iter().any(|c| c.id == chat.id) {
                        list.insert(0, chat.clone());
                    }
                    e.picked = Some(chat);
                    e.lookup.clear();
                    e.query.clear();
                } else {
                    self.toast = Some((l!("Можна прив'язати лише групу, канал або бота", "Only a group, channel or bot can be linked").into(), 0.0, true));
                }
            }
            Err(err) => {
                crate::errlog::record(&err);
                self.toast = Some((err, 0.0, true));
            }
        }
    }

    pub(super) fn on_community_edited(&mut self, result: Result<(), String>) {
        match result {
            Ok(()) => {
                self.communities.editor = None;
                self.toast = Some((l!("Спільноту оновлено", "Community updated").into(), 0.0, false));
                self.refresh_communities();
            }
            Err(e) => {
                if let Some(ed) = &mut self.communities.editor {
                    ed.busy = false;
                }
                crate::errlog::record(&e);
                self.toast = Some((e, 0.0, true));
            }
        }
    }

    pub(super) fn community_editor(&mut self, ui: &mut Ui) {
        let Some(e) = &mut self.communities.editor else { return };
        let screen = ui.max_rect();
        ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(90));
        ui.interact(screen, ui.scope_id().with("community-edit-bg"), Sense::CLICK);
        let tall = !e.confirming;
        let size = vec2(screen.width().min(420.0) - 20.0, if tall { (screen.height() - 60.0).min(640.0) } else { 225.0 });
        let rect = Rect::from_center_size(screen.center(), size);
        glass::glass(ui.painter(), rect, Glass::panel(26.0).with_shadow());
        ui.interact(rect, ui.scope_id().with("community-edit-panel"), Sense::click());
        let inner = rect.shrink(18.0);
        let heading = match (&e.mode, e.confirming) {
            (Mode::Create, false) => l!("Нова спільнота", "New community"),
            (Mode::Link(_), false) => l!("Прив'язати чат", "Link a chat"),
            _ => l!("Підтвердження", "Confirmation"),
        };
        ui.painter().text(inner.left_top(), Align2::LEFT_TOP, heading, FontId::proportional(17.0), ink());
        let buttons = Rect::from_min_max(pos2(inner.left(), inner.bottom() - 36.0), inner.max);
        let w = (buttons.width() - 8.0) / 2.0;
        let left = Rect::from_min_size(buttons.min, vec2(w, buttons.height()));
        let right = Rect::from_min_size(pos2(buttons.right() - w, buttons.top()), vec2(w, buttons.height()));
        let mut close = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        let mut send_cmd = None;
        if e.confirming {
            let (text, action) = e.question();
            let g = ui.painter().layout(text, FontId::proportional(14.0), ink_dim(), inner.width());
            let y = inner.top() + 36.0 + g.size().y;
            ui.painter().galley(inner.left_top() + vec2(0.0, 36.0), g, ink_dim());
            if e.hidden && matches!(e.mode, Mode::Create | Mode::Link(_)) {
                ui.painter().text(pos2(inner.left(), y + 8.0), Align2::LEFT_TOP, l!("Буде приховано", "Will be hidden"), FontId::proportional(12.5), ink_dim());
            }
            let direct = e.is_direct_confirm();
            let back = if direct { l!("Скасувати", "Cancel") } else { l!("Назад", "Back") };
            if glass::button(ui, left, "community-back", back, false, !e.busy).clicked() {
                if direct {
                    close = true;
                } else {
                    e.confirming = false;
                }
            }
            if glass::button(ui, right, "community-confirm", action, true, !e.busy).clicked() && !e.busy {
                send_cmd = e.command();
                e.busy = send_cmd.is_some();
            }
        } else {
            let linked = match &e.mode {
                Mode::Link(c) => self.communities.chats.get(&c.id).map(|(_, l)| l.iter().map(|x| x.chat.id).collect::<Vec<_>>()).unwrap_or_default(),
                _ => Vec::new(),
            };
            let (cancel, lookup_cmd) = editor_form(ui, inner, buttons, e, &linked, &self.textures);
            if cancel {
                close = true;
            }
            send_cmd = lookup_cmd;
        }
        if let Some(cmd) = send_cmd {
            self.send(cmd);
        } else if close && !self.communities.editor.as_ref().is_some_and(|e| e.busy) {
            self.communities.editor = None;
        }
    }
}

/// Renders the create/link form fields, `@username` lookup row, hidden checkbox, and candidate list.
fn editor_form(ui: &mut Ui, inner: Rect, buttons: Rect, e: &mut Editor, linked: &[PeerId], textures: &textures::Textures) -> (bool, Option<Cmd>) {
    let mut top = inner.top() + 36.0;
    if matches!(e.mode, Mode::Create) {
        let f = Rect::from_min_size(pos2(inner.left(), top), vec2(inner.width(), 40.0));
        glass::text_field(ui, f, &mut e.title, l!("Назва спільноти", "Community name"), false);
        let f = f.translate(vec2(0.0, 48.0));
        glass::text_field(ui, f, &mut e.about, l!("Опис (необов'язково)", "Description (optional)"), false);
        top = f.bottom() + 8.0;
    }
    let check_label = if matches!(e.mode, Mode::Create) {
        l!("Прихована спільнота", "Hidden community")
    } else {
        l!("Прихована прив'язка", "Hidden link")
    };
    let check_rect = Rect::from_min_size(pos2(inner.left(), top), vec2(inner.width(), 24.0));
    ui.scope_builder(UiBuilder::new().max_rect(check_rect), |ui| ui.checkbox(&mut e.hidden, check_label));
    top = check_rect.bottom() + 8.0;

    ui.painter().text(pos2(inner.left() + 4.0, top), Align2::LEFT_TOP, l!("Чат, яким ви керуєте", "A chat you manage"), FontId::proportional(12.5), ink_dim());
    let f = Rect::from_min_size(pos2(inner.left(), top + 20.0), vec2(inner.width(), 36.0));
    glass::search_field(ui, f, &mut e.query, l!("Пошук", "Search"));

    let find_w = 82.0;
    let lookup_rect = Rect::from_min_size(pos2(inner.left(), f.bottom() + 8.0), vec2(inner.width() - find_w - 6.0, 36.0));
    let lookup_resp = glass::text_field(ui, lookup_rect, &mut e.lookup, l!("Знайти за @username", "Find by @username"), false);
    let find_rect = Rect::from_min_size(pos2(lookup_rect.right() + 6.0, lookup_rect.top()), vec2(find_w, 36.0));
    let can_find = !e.lookup.trim().is_empty() && !e.lookup_busy;
    let enter = lookup_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    let mut lookup_cmd = None;
    if (glass::button(ui, find_rect, "community-find", l!("Знайти", "Find"), false, can_find).clicked() || enter) && can_find {
        e.lookup_busy = true;
        lookup_cmd = Some(Cmd::FindCommunityCandidate(e.lookup.trim().to_owned()));
    }

    let body = Rect::from_min_max(pos2(inner.left() - 6.0, lookup_rect.bottom() + 8.0), pos2(inner.right() + 6.0, buttons.top() - 10.0));
    let q = e.query.trim().to_lowercase();
    let mut child = ui.new_child(UiBuilder::new().max_rect(body));
    child.set_clip_rect(body);
    let (candidates, picked) = (&e.candidates, &mut e.picked);
    egui::ScrollArea::vertical().id_salt("community-candidates").auto_shrink(false).show(&mut child, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        let Some(list) = candidates else {
            ui.add(egui::Spinner::new().color(ink_dim()));
            return;
        };
        let mut any = false;
        for c in list.iter().filter(|c| !linked.contains(&c.id) && (c.title.to_lowercase().contains(&q) || c.last_text.to_lowercase().contains(&q))) {
            any = true;
            let on = picked.as_ref().is_some_and(|p| p.id == c.id);
            if candidate_row(ui, c, on, textures.get(&ImgKey::Avatar(c.id))).clicked() {
                *picked = if on { None } else { Some(c.clone()) };
            }
        }
        if !any {
            ui.add_space(16.0);
            ui.vertical_centered(|ui| ui.label(egui::RichText::new(l!("Немає чатів, які можна прив'язати", "No chats that can be linked")).color(ink_dim()).size(13.5)));
        }
    });
    let w = (buttons.width() - 8.0) / 2.0;
    let left = Rect::from_min_size(buttons.min, vec2(w, buttons.height()));
    let right = Rect::from_min_size(pos2(buttons.right() - w, buttons.top()), vec2(w, buttons.height()));
    let cancel = glass::button(ui, left, "community-cancel", l!("Скасувати", "Cancel"), false, true).clicked();
    let ready = e.ready();
    if glass::button(ui, right, "community-next", l!("Далі", "Next"), true, ready).clicked() && ready {
        e.confirming = true;
    }
    (cancel, lookup_cmd)
}

fn candidate_row(ui: &mut Ui, c: &ChatInfo, on: bool, tex: Option<&TextureHandle>) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(r, 12.0, glass::veil(14));
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    glass::avatar(p, pos2(r.left() + 26.0, r.center().y), 16.0, &c.title, c.id.bot_api_dialog_id_unchecked(), kind_icon(c.kind), tex);
    p.galley(pos2(r.left() + 52.0, r.top() + 5.0), elided(ui, &c.title, 14.0, ink(), r.width() - 92.0), ink());
    let kind = match c.kind {
        ChatKind::Channel => l!("канал", "channel"),
        ChatKind::Bot => l!("бот", "bot"),
        ChatKind::Group => l!("група", "group"),
        _ => l!("чат", "chat"),
    };
    let sub = if c.last_text.is_empty() { kind.to_owned() } else { format!("{kind} · {}", c.last_text) };
    p.galley(pos2(r.left() + 52.0, r.bottom() - 19.0), elided(ui, &sub, 12.0, ink_dim(), r.width() - 92.0), ink_dim());
    let mark = Rect::from_center_size(pos2(r.right() - 22.0, r.center().y), vec2(22.0, 22.0));
    if on {
        p.circle_filled(mark.center(), 11.0, ACCENT);
        icons::draw(p, mark.shrink(4.0), Icon::Check, glass::ON_DARK);
    } else {
        p.circle_stroke(mark.center(), 10.0, egui::Stroke::new(1.5, ink_dim()));
    }
    resp
}
