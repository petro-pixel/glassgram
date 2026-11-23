//! Creating a community and linking or unlinking chats. These change what other people see, so
//! every one of them ends in a separate confirmation step.

use super::*;
use crate::backend::Community;

pub(super) enum Mode {
    Create,
    Link(Community),
    Unlink(Community, ChatInfo),
}

/// The box above "Communities".
pub(super) struct Editor {
    mode: Mode,
    title: String,
    about: String,
    query: String,
    /// `None` — waiting for the server.
    candidates: Option<Vec<ChatInfo>>,
    picked: Option<ChatInfo>,
    confirming: bool,
    busy: bool,
}

impl Editor {
    fn new(mode: Mode) -> Self {
        let confirming = matches!(mode, Mode::Unlink(..));
        Self { mode, title: String::new(), about: String::new(), query: String::new(), candidates: None, picked: None, confirming, busy: false }
    }

    fn ready(&self) -> bool {
        self.picked.is_some() && (!matches!(self.mode, Mode::Create) || !self.title.trim().is_empty())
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
        }
    }

    fn command(&self) -> Option<Cmd> {
        Some(match &self.mode {
            Mode::Create => Cmd::CreateCommunity { title: self.title.trim().to_owned(), about: self.about.trim().to_owned(), peer: self.picked.as_ref()?.id },
            Mode::Link(c) => Cmd::SetCommunityLink { id: c.id, access_hash: c.access_hash, peer: self.picked.as_ref()?.id, linked: true },
            Mode::Unlink(c, chat) => Cmd::SetCommunityLink { id: c.id, access_hash: c.access_hash, peer: chat.id, linked: false },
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

    pub(super) fn on_community_candidates(&mut self, list: Vec<ChatInfo>) {
        if let Some(e) = &mut self.communities.editor {
            e.candidates = Some(list);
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
        let size = vec2(screen.width().min(420.0) - 20.0, if tall { (screen.height() - 60.0).min(560.0) } else { 210.0 });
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
        let mut cmd = None;
        if e.confirming {
            let (text, action) = e.question();
            let g = ui.painter().layout(text, FontId::proportional(14.0), ink_dim(), inner.width());
            ui.painter().galley(inner.left_top() + vec2(0.0, 36.0), g, ink_dim());
            let back = if matches!(e.mode, Mode::Unlink(..)) { l!("Скасувати", "Cancel") } else { l!("Назад", "Back") };
            if glass::button(ui, left, "community-back", back, false, !e.busy).clicked() {
                if matches!(e.mode, Mode::Unlink(..)) {
                    close = true;
                } else {
                    e.confirming = false;
                }
            }
            if glass::button(ui, right, "community-confirm", action, true, !e.busy).clicked() && !e.busy {
                cmd = e.command();
                e.busy = cmd.is_some();
            }
        } else {
            let mut top = inner.top() + 36.0;
            if matches!(e.mode, Mode::Create) {
                let f = Rect::from_min_size(pos2(inner.left(), top), vec2(inner.width(), 40.0));
                glass::text_field(ui, f, &mut e.title, l!("Назва спільноти", "Community name"), false);
                let f = f.translate(vec2(0.0, 48.0));
                glass::text_field(ui, f, &mut e.about, l!("Опис (необов'язково)", "Description (optional)"), false);
                top = f.bottom() + 12.0;
            }
            ui.painter().text(pos2(inner.left() + 4.0, top), Align2::LEFT_TOP, l!("Чат, яким ви керуєте", "A chat you manage"), FontId::proportional(12.5), ink_dim());
            let f = Rect::from_min_size(pos2(inner.left(), top + 22.0), vec2(inner.width(), 38.0));
            glass::search_field(ui, f, &mut e.query, l!("Пошук", "Search"));
            let body = Rect::from_min_max(pos2(inner.left() - 6.0, f.bottom() + 8.0), pos2(inner.right() + 6.0, buttons.top() - 10.0));
            let linked = match &e.mode {
                Mode::Link(c) => self.communities.chats.get(&c.id).map(|(_, l)| l.iter().map(|x| x.id).collect::<Vec<_>>()).unwrap_or_default(),
                _ => Vec::new(),
            };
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
                for c in list.iter().filter(|c| !linked.contains(&c.id) && c.title.to_lowercase().contains(&q)) {
                    any = true;
                    let on = picked.as_ref().is_some_and(|p| p.id == c.id);
                    if candidate_row(ui, c, on, self.textures.get(&ImgKey::Avatar(c.id))).clicked() {
                        *picked = if on { None } else { Some(c.clone()) };
                    }
                }
                if !any {
                    ui.add_space(16.0);
                    ui.vertical_centered(|ui| ui.label(egui::RichText::new(l!("Немає чатів, які можна прив'язати", "No chats that can be linked")).color(ink_dim()).size(13.5)));
                }
            });
            if glass::button(ui, left, "community-cancel", l!("Скасувати", "Cancel"), false, true).clicked() {
                close = true;
            }
            let ready = e.ready();
            if glass::button(ui, right, "community-next", l!("Далі", "Next"), true, ready).clicked() && ready {
                e.confirming = true;
            }
        }
        if let Some(cmd) = cmd {
            self.send(cmd);
        } else if close && !self.communities.editor.as_ref().is_some_and(|e| e.busy) {
            self.communities.editor = None;
        }
    }
}

fn candidate_row(ui: &mut Ui, c: &ChatInfo, on: bool, tex: Option<&TextureHandle>) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(r, 12.0, glass::veil(14));
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    glass::avatar(p, pos2(r.left() + 26.0, r.center().y), 16.0, &c.title, c.id.bot_api_dialog_id_unchecked(), kind_icon(c.kind), tex);
    p.galley(pos2(r.left() + 52.0, r.center().y - 9.0), elided(ui, &c.title, 14.0, ink(), r.width() - 92.0), ink());
    let mark = Rect::from_center_size(pos2(r.right() - 22.0, r.center().y), vec2(22.0, 22.0));
    if on {
        p.circle_filled(mark.center(), 11.0, ACCENT);
        icons::draw(p, mark.shrink(4.0), Icon::Check, glass::ON_DARK);
    } else {
        p.circle_stroke(mark.center(), 10.0, egui::Stroke::new(1.5, ink_dim()));
    }
    resp
}
