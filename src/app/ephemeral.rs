//! Bot messages only we can see (2026): a stack of cards over the bottom of the chat, each with
//! "only you can see this", optional media/rich text, Reply/Forward/Close actions and the bot's
//! buttons. They disappear when the bot deletes them or we close them, and never enter history.

use super::*;
use crate::backend::{EphemeralMsg, IvBlock, IvPage, MediaKind};

/// At most this many are shown per chat, the newest at the bottom.
const SHOWN: usize = 3;
const CARD_PAD: f32 = 12.0;
const PHOTO_MAX_H: f32 = 140.0;
const RICH_MAX_BLOCKS: usize = 4;

#[derive(Default)]
pub(super) struct Ephemeral {
    msgs: Vec<EphemeralMsg>,
    /// Groups whose welcome messages were already requested this session.
    welcome_loaded: HashSet<PeerId>,
    /// Open forward picker for an ephemeral message: `(from_peer, id, search_query)`.
    forwarding: Option<(PeerId, i32, String)>,
}

enum CardAction {
    Close(i32, bool),
    Reply(i32),
    Forward(i32),
    Press(i32, ButtonAction),
    OpenUrl(String),
}

impl App {
    pub(super) fn on_ephemeral(&mut self, m: EphemeralMsg) {
        let list = &mut self.ephemeral.msgs;
        match list.iter_mut().find(|x| x.peer == m.peer && x.id == m.id) {
            Some(old) => *old = m,
            None => list.push(m),
        }
    }

    pub(super) fn on_welcome_messages(&mut self, peer: PeerId, msgs: Vec<EphemeralMsg>) {
        self.ephemeral.msgs.retain(|m| !(m.peer == peer && m.welcome));
        self.ephemeral.msgs.extend(msgs);
    }

    pub(super) fn on_ephemeral_gone(&mut self, peer: PeerId, ids: Vec<i32>) {
        self.ephemeral.msgs.retain(|m| m.peer != peer || !ids.contains(&m.id));
    }

    pub(crate) fn find_ephemeral(&self, peer: PeerId, id: i32) -> Option<EphemeralMsg> {
        self.ephemeral.msgs.iter().find(|m| m.peer == peer && m.id == id).cloned()
    }

    /// Asks for a group's welcome messages once per session.
    pub(super) fn open_welcome(&mut self, peer: PeerId) {
        if self.ephemeral.welcome_loaded.insert(peer) {
            self.send(Cmd::LoadWelcomeMessages(peer));
        }
    }

    /// The cards, stacked up from `bottom`.
    pub(super) fn ephemeral_view(&mut self, ui: &mut Ui, peer: PeerId, rect: Rect, bottom: f32) {
        let mine: Vec<EphemeralMsg> = self.ephemeral.msgs.iter().filter(|m| m.peer == peer).rev().take(SHOWN).cloned().collect();
        let w = (rect.width() - 24.0).min(420.0);
        let mut y = bottom;
        let mut action = None;
        for m in &mine {
            let tex = m.photo.then(|| self.textures.get(&backend::ephemeral_photo_key(peer, m.id))).flatten().cloned();
            let (card_h, a) = draw_card(ui, m, rect.left() + 12.0, y, w, tex.as_ref());
            y -= card_h + 8.0;
            if a.is_some() {
                action = a;
            }
        }
        match action {
            Some(CardAction::Close(id, welcome)) => {
                self.on_ephemeral_gone(peer, vec![id]);
                if welcome {
                    self.send(Cmd::DismissWelcomeMessage { peer, id });
                }
            }
            Some(CardAction::Reply(id)) => {
                self.compose = Compose::ReplyEphemeral(id);
                let field_id = ui.scope_id().with(("edit", l!("Повідомлення", "Message")));
                ui.memory_mut(|m| m.request_focus(field_id));
            }
            Some(CardAction::Forward(id)) => {
                self.ephemeral.forwarding = Some((peer, id, String::new()));
            }
            Some(CardAction::Press(id, ButtonAction::Callback(data))) => self.send(Cmd::PressEphemeral { peer, id, data }),
            Some(CardAction::Press(_, ButtonAction::Url(url)) | CardAction::OpenUrl(url)) => self.open_link(&url),
            Some(CardAction::Press(_, ButtonAction::Copy(text))) => {
                self.ctx.copy_text(text);
                self.toast = Some((l!("Скопійовано", "Copied").into(), 0.0, false));
            }
            Some(CardAction::Press(..)) => self.toast = Some((l!("Цей тип кнопки ще не підтримується", "This button type is not supported yet").into(), 0.0, true)),
            None => {}
        }
        if self.ephemeral.msgs.iter().filter(|m| m.peer == peer && m.welcome).count() > 1 {
            let br = Rect::from_min_size(pos2(rect.left() + 12.0, y - 32.0), vec2(132.0, 32.0));
            if glass::button(ui, br, ("ephemeral-dismiss-all", peer), l!("Закрити всі", "Dismiss all"), false, true).clicked() {
                self.ephemeral.msgs.retain(|m| !(m.peer == peer && m.welcome));
                self.send(Cmd::DismissWelcomeMessages(peer));
            }
        }
        self.ephemeral_forward_view(ui, rect);
    }

    /// Chat picker modal for forwarding an ephemeral message.
    fn ephemeral_forward_view(&mut self, ui: &mut Ui, rect: Rect) {
        let Some((_, _, query)) = &mut self.ephemeral.forwarding else { return };
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
            self.ephemeral.forwarding = None;
            return;
        }
        let w = rect.width().min(380.0);
        let modal = Rect::from_center_size(rect.center(), vec2(w, (rect.height() - 120.0).min(480.0)));
        ui.painter().rect_filled(ui.max_rect(), 0.0, Color32::from_black_alpha(90));
        ui.interact(ui.max_rect(), ui.scope_id().with("ephemeral-fw-bg"), Sense::CLICK);
        glass::glass(ui.painter(), modal, Glass::panel(26.0).with_shadow());
        let inner = modal.shrink(16.0);
        ui.painter().text(inner.left_top() + vec2(4.0, 2.0), Align2::LEFT_TOP, l!("Переслати ефемерне", "Forward ephemeral"), FontId::proportional(18.0), ink());
        let close = Rect::from_min_size(pos2(inner.right() - 32.0, inner.top() - 4.0), vec2(32.0, 32.0));
        let mut cancel = glass::icon_button(ui, close, "ephemeral-fw-close", Icon::Close, false, true).clicked();
        let field = Rect::from_min_size(inner.left_top() + vec2(0.0, 38.0), vec2(inner.width(), 38.0));
        let resp = glass::text_field(ui, field, query, l!("Кому переслати…", "Forward to…"), false);
        if !resp.has_focus() && query.is_empty() {
            resp.request_focus();
        }
        let q = query.trim().to_lowercase();
        let list = Rect::from_min_max(pos2(inner.left() - 6.0, field.bottom() + 8.0), pos2(inner.right() + 6.0, inner.bottom()));
        let mut chosen = None;
        let mut child = ui.new_child(UiBuilder::new().max_rect(list));
        child.set_clip_rect(list);
        egui::ScrollArea::vertical().id_salt("ephemeral-fw-list").auto_shrink(false).show(&mut child, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for c in self.chats.iter().filter(|c| c.title.to_lowercase().contains(&q) && c.kind != ChatKind::Channel) {
                let hit = SearchHit { chat: c.title.clone(), kind: c.kind, msg: Msg::placeholder(c.id) };
                if hit_row(ui, &hit, "", self.textures.get(&ImgKey::Avatar(c.id))).clicked() {
                    chosen = Some(c.id);
                }
            }
        });
        if let Some(to) = chosen
            && let Some((from, id, _)) = self.ephemeral.forwarding.take()
        {
            self.send(Cmd::ForwardEphemeral { from, id, to });
            self.open_chat(to);
            cancel = false;
        }
        if cancel {
            self.ephemeral.forwarding = None;
        }
    }
}

fn media_summary(m: &EphemeralMsg) -> Option<String> {
    if let Some(info) = &m.media {
        let kind = match info.kind {
            MediaKind::Gif => l!("GIF", "GIF"),
            MediaKind::Video => l!("Відео", "Video"),
            MediaKind::Round => l!("Відеоповідомлення", "Video message"),
            MediaKind::Audio => l!("Аудіо", "Audio"),
            MediaKind::Voice => l!("Голосове", "Voice message"),
        };
        return Some(if info.title.is_empty() { kind.to_owned() } else { format!("{kind} · {}", info.title) });
    }
    if let Some((name, size)) = &m.file {
        return Some(if size.is_empty() { name.clone() } else { format!("{name} · {size}") });
    }
    None
}

fn rich_preview_lines(ui: &Ui, page: &IvPage, width: f32) -> Vec<std::sync::Arc<egui::Galley>> {
    let mut lines = Vec::new();
    for block in page.blocks.iter().take(RICH_MAX_BLOCKS) {
        let (text, spans, size) = match block {
            IvBlock::Title(t) | IvBlock::Header(t) => (&t.text, &t.spans, 14.5),
            IvBlock::Subtitle(t) | IvBlock::Subheader(t) | IvBlock::Kicker(t) => (&t.text, &t.spans, 13.5),
            IvBlock::Paragraph(t) | IvBlock::Footer(t) => (&t.text, &t.spans, 13.0),
            IvBlock::Blockquote { text, .. } | IvBlock::Pullquote { text, .. } => (&text.text, &text.spans, 13.0),
            IvBlock::Preformatted(code) => {
                lines.push(elided(ui, code, 12.5, ink_dim(), width));
                continue;
            }
            IvBlock::List(items) => {
                for (mark, blocks) in items.iter().take(3) {
                    if let Some(IvBlock::Paragraph(t)) = blocks.first() {
                        lines.push(elided(ui, &format!("{mark} {}", t.text), 13.0, ink(), width));
                    }
                }
                continue;
            }
            IvBlock::Document { name, size, .. } => {
                lines.push(elided(ui, &format!("{name} · {size}"), 12.5, ink_dim(), width));
                continue;
            }
            IvBlock::Audio { info, .. } => {
                lines.push(elided(ui, &format!("♪ {}", info.title), 12.5, ink_dim(), width));
                continue;
            }
            _ => continue,
        };
        if !text.trim().is_empty() {
            lines.push(ui.painter().layout_job(format::layout(text, spans, size, ink(), glass::link(false), width, true)));
        }
    }
    lines
}

fn draw_card(ui: &mut Ui, m: &EphemeralMsg, left: f32, bottom: f32, w: f32, tex: Option<&TextureHandle>) -> (f32, Option<CardAction>) {
    let inner = w - CARD_PAD * 2.0;
    let photo_h = match tex {
        Some(t) => {
            let sz = t.size_vec2();
            (inner * sz.y / sz.x.max(1.0)).clamp(64.0, PHOTO_MAX_H)
        }
        None if m.photo => 88.0,
        None => 0.0,
    };
    let media_line = media_summary(m).map(|s| elided(ui, &s, 12.5, ink_dim(), inner - 22.0));
    let wp_line = m.webpage.as_ref().map(|wp| {
        let title = if !wp.title.is_empty() { &wp.title } else if !wp.site.is_empty() { &wp.site } else { &wp.url };
        (elided(ui, title, 13.0, glass::link(false), inner - 16.0), wp.url.clone())
    });
    let body = (!m.text.is_empty()).then(|| ui.painter().layout_job(format::layout(&m.text, &m.spans, 14.5, ink(), glass::link(false), inner, true)));
    let rich_lines = m.rich_page.as_ref().map(|p| rich_preview_lines(ui, p, inner)).unwrap_or_default();
    let rich_h: f32 = rich_lines.iter().map(|g| g.size().y + 3.0).sum();
    let mut h = CARD_PAD + 20.0 + 6.0;
    if photo_h > 0.0 {
        h += photo_h + 6.0;
    }
    if media_line.is_some() {
        h += 22.0;
    }
    if wp_line.is_some() {
        h += 26.0;
    }
    if let Some(b) = &body {
        h += b.size().y + 4.0;
    }
    if rich_h > 0.0 {
        h += rich_h + 2.0;
    }
    h += m.buttons.len() as f32 * 38.0 + CARD_PAD;

    let card = Rect::from_min_size(pos2(left, bottom - h), vec2(w, h));
    glass::glass(ui.painter(), card, Glass::tinted(18.0, glass::chrome(), 215).with_shadow().frosted(1.0));
    ui.interact(card, ui.scope_id().with(("ephemeral-bg", m.id)), Sense::CLICK);

    let mut action = None;
    let p = ui.painter();
    let head = pos2(card.left() + CARD_PAD, card.top() + CARD_PAD + 9.0);
    icons::draw(p, Rect::from_center_size(head + vec2(7.0, 0.0), vec2(14.0, 14.0)), Icon::EyeOff, ink_dim());
    let can_reply = !m.welcome;
    let can_forward = !m.noforwards;
    let btns = 1 + usize::from(can_reply) + usize::from(can_forward);
    let label = match (m.welcome, m.from.is_empty()) {
        (true, true) => l!("Привітальне повідомлення · бачите лише ви", "Welcome message · only you can see this").to_owned(),
        (true, false) => lf!("{} · привітання", "{} · welcome", m.from),
        (false, true) => l!("Бачите лише ви", "Only you can see this").to_owned(),
        (false, false) => lf!("{} · бачите лише ви", "{} · only you can see this", m.from),
    };
    p.galley(head + vec2(20.0, -8.0), elided(ui, &label, 12.5, ink_dim(), (inner - 24.0 - btns as f32 * 28.0).max(40.0)), ink_dim());

    let mut bx = card.right() - 22.0;
    let btn_y = card.top() + 22.0;
    let x_rect = Rect::from_center_size(pos2(bx, btn_y), vec2(26.0, 26.0));
    if glass::icon_button(ui, x_rect, ("ephemeral-close", m.id), Icon::Close, false, true).on_hover_text(l!("Закрити", "Close")).clicked() {
        action = Some(CardAction::Close(m.id, m.welcome));
    }
    if can_forward {
        bx -= 28.0;
        let fr = Rect::from_center_size(pos2(bx, btn_y), vec2(26.0, 26.0));
        if glass::icon_button(ui, fr, ("ephemeral-fw", m.id), Icon::Forward, false, true).on_hover_text(l!("Переслати", "Forward")).clicked() {
            action = Some(CardAction::Forward(m.id));
        }
    }
    if can_reply {
        bx -= 28.0;
        let rr = Rect::from_center_size(pos2(bx, btn_y), vec2(26.0, 26.0));
        if glass::icon_button(ui, rr, ("ephemeral-reply", m.id), Icon::Reply, false, true).on_hover_text(l!("Відповісти", "Reply")).clicked() {
            action = Some(CardAction::Reply(m.id));
        }
    }

    let mut cy = card.top() + CARD_PAD + 26.0;
    if photo_h > 0.0 {
        let ir = Rect::from_min_size(pos2(card.left() + CARD_PAD, cy), vec2(inner, photo_h));
        match tex {
            Some(t) => glass::image_rounded(ui.painter(), ir, 10.0, t.id(), t.size_vec2()),
            None => {
                ui.painter().rect_filled(ir, 10.0, glass::veil(18));
                icons::draw(ui.painter(), Rect::from_center_size(ir.center(), vec2(24.0, 24.0)), Icon::Camera, ink_dim());
            }
        }
        cy += photo_h + 6.0;
    }
    if let Some(line) = media_line {
        let icon = match m.media.as_ref().map(|x| x.kind) {
            Some(MediaKind::Audio | MediaKind::Voice) => Icon::Music,
            _ => Icon::File,
        };
        icons::draw(ui.painter(), Rect::from_center_size(pos2(card.left() + CARD_PAD + 7.0, cy + 8.0), vec2(14.0, 14.0)), icon, ink_dim());
        ui.painter().galley(pos2(card.left() + CARD_PAD + 20.0, cy), line, ink_dim());
        cy += 22.0;
    }
    if let Some((line, url)) = wp_line {
        let wr = Rect::from_min_size(pos2(card.left() + CARD_PAD, cy), vec2(inner, 22.0));
        ui.painter().rect_filled(Rect::from_min_size(wr.min, vec2(3.0, wr.height())), 2.0, ACCENT);
        ui.painter().galley(wr.min + vec2(10.0, 3.0), line, glass::link(false));
        let resp = ui.interact(wr, ui.scope_id().with(("ephemeral-wp", m.id)), Sense::click());
        if resp.on_hover_text(&url).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !url.is_empty() {
            action = Some(CardAction::OpenUrl(url));
        }
        cy += 26.0;
    }
    if let Some(b) = body {
        let bh = b.size().y;
        ui.painter().galley(pos2(card.left() + CARD_PAD, cy), b, ink());
        cy += bh + 4.0;
    }
    for line in rich_lines {
        let lh = line.size().y;
        ui.painter().galley(pos2(card.left() + CARD_PAD, cy), line, ink());
        cy += lh + 3.0;
    }
    if !m.rich_page.as_ref().is_none_or(|p| p.blocks.is_empty()) {
        cy += 2.0;
    }
    for (i, row) in m.buttons.iter().enumerate() {
        let bw = (inner - 4.0 * (row.len() as f32 - 1.0)) / row.len().max(1) as f32;
        for (j, b) in row.iter().enumerate() {
            let br = Rect::from_min_size(pos2(card.left() + CARD_PAD + j as f32 * (bw + 4.0), cy + 2.0), vec2(bw, 34.0));
            let bid = ("ephemeral-btn", m.id, i, j);
            let resp = match b.style {
                backend::ButtonStyle::Plain => glass::styled_button(ui, br, bid, &b.text, false, true, b.icon),
                backend::ButtonStyle::Primary => glass::styled_button(ui, br, bid, &b.text, true, true, b.icon),
                backend::ButtonStyle::Danger => glass::tone_button_icon(ui, br, bid, &b.text, glass::DANGER, b.icon),
                backend::ButtonStyle::Success => glass::tone_button_icon(ui, br, bid, &b.text, glass::SUCCESS, b.icon),
            };
            if resp.clicked() {
                action = Some(CardAction::Press(m.id, b.action.clone()));
            }
        }
        cy += 38.0;
    }
    (h, action)
}
