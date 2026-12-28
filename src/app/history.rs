//! The open chat: message history with its header, overlays and the selection bar.

use super::*;

/// History scrolling: measured row heights, staying at the bottom, messages that came below, the jump target.
pub(super) struct Scroll {
    /// Measured heights of history rows (keyed by the row's first message), for virtualization.
    pub(super) row_h: RefCell<HashMap<(PeerId, i32), f32>>,
    /// History is scrolled to the end (as of last frame).
    pub(super) at_bottom: bool,
    /// Scroll down on the next frame.
    pub(super) to_bottom: bool,
    /// New messages that arrived while history was scrolled up.
    pub(super) unseen_below: usize,
    /// (chat, message, when the jump started)
    pub(super) jump: Option<(PeerId, i32, f64)>,
    /// The open chat had unread messages: where reading stopped and, once found, the first unread one.
    pub(super) unread: Option<Unread>,
}

#[derive(Clone, Copy)]
pub(super) struct Unread {
    peer: PeerId,
    read_in: i32,
    /// The first unread message: the "Unread messages" divider goes above it.
    first: Option<i32>,
    /// The older page that reaches it was asked for.
    asked: bool,
}

/// Where the parts of the bottom row are this frame.
#[derive(Clone, Copy)]
struct Bottom {
    attach: Rect,
    sticker: Rect,
    scheduled: Rect,
    send: Rect,
    input: Rect,
    /// Top of the field and the bars above it: panels open upwards from here.
    above: f32,
}

impl App {
    /// Opening a chat with unread messages starts at the first of them, as in Telegram Desktop.
    pub(super) fn unread_on_open(&mut self, peer: PeerId) {
        let read_in = self.chats.iter().find(|c| c.id == peer).filter(|c| c.unread > 0 && c.read_in > 0).map(|c| c.read_in);
        self.scroll.unread = read_in.map(|read_in| Unread { peer, read_in, first: None, asked: false });
    }

    /// A history page came: jump to the first unread message, or ask for the page that has it.
    pub(super) fn unread_after_history(&mut self, peer: PeerId) {
        let Some(u) = self.scroll.unread.filter(|u| u.peer == peer && u.first.is_none()) else { return };
        let Some(list) = self.history.get(&peer) else { return };
        match list.iter().find(|m| !m.out && m.id > u.read_in).map(|m| m.id) {
            // Seen only if the page goes back far enough: otherwise an older unread one may be missing.
            Some(id) if list.first().is_some_and(|m| m.id <= u.read_in) || u.asked => {
                self.scroll.unread = Some(Unread { first: Some(id), ..u });
                self.jump_in_chat(peer, id);
            }
            _ if !u.asked && list.first().is_some_and(|m| m.id > u.read_in) => {
                self.scroll.unread = Some(Unread { asked: true, ..u });
                self.send(Cmd::OpenAt { peer, id: u.read_in });
            }
            _ => {}
        }
    }

    /// A chat Telegram hides as a whole: the header and the reason, no history and no composer.
    fn restricted_view(&mut self, ui: &mut Ui, peer: PeerId, chat: &ChatInfo, rect: Rect, reason: &str) {
        let now = ui.input(|i| i.time);
        self.chat_header(ui, peer, chat, rect, None, false, now);
        let w = (rect.width() - 80.0).clamp(200.0, 420.0);
        let text = ui.painter().layout(reason.to_owned(), FontId::proportional(14.5), ink(), w - 36.0);
        let panel = Rect::from_center_size(rect.center(), vec2(w, text.size().y + 64.0));
        glass::glass(ui.painter(), panel, Glass::panel(24.0));
        let p = ui.painter();
        icons::draw(p, Rect::from_center_size(pos2(panel.center().x, panel.top() + 24.0), vec2(22.0, 22.0)), Icon::Lock, ink_dim());
        p.galley(pos2(panel.center().x - text.size().x / 2.0, panel.top() + 44.0), text, ink());
    }

    /// The first unread message of this chat, for the divider.
    fn unread_divider(&self, peer: PeerId) -> Option<i32> {
        self.scroll.unread.filter(|u| u.peer == peer).and_then(|u| u.first)
    }

    pub(super) fn chat_area(&mut self, ui: &mut Ui, rect: Rect) {
        self.wallpaper_bg(ui, self.selected, rect);
        let Some(peer) = self.selected else {
            let pill = Rect::from_center_size(rect.center(), vec2(230.0, 44.0));
            glass::glass(ui.painter(), pill, Glass::panel(22.0));
            ui.painter().text(pill.center(), Align2::CENTER_CENTER, l!("Оберіть чат зліва", "Select a chat on the left"), FontId::proportional(15.0), ink());
            return;
        };
        let Some(chat) = self.chats.iter().find(|c| c.id == peer).cloned() else { return };
        if chat.forum && self.forum.open.is_none() {
            self.forum_view(ui, peer, &chat, rect);
            return;
        }
        let topic = self.forum.open.filter(|_| chat.forum);
        let source = self.saved.source.filter(|_| chat.kind == ChatKind::Saved);
        let group = matches!(chat.kind, ChatKind::Group);

        let now = ui.input(|i| i.time);
        if let Some(reason) = &chat.restricted {
            self.restricted_view(ui, peer, &chat, rect, reason);
            return;
        }
        if self.scroll.jump.is_some_and(|(p, _, start)| p != peer || now - start > JUMP_FLASH) {
            self.scroll.jump = None;
        }
        // The bars and overlays painted after the history blur what scrolls under them.
        let mut content = crate::blur::ContentMark::begin(ui);
        self.chat_history(ui, peer, &chat, rect, topic, source, group, now);
        content.end_content(ui);
        let header = self.chat_header(ui, peer, &chat, rect, topic, group, now);
        self.chat_bottom(ui, peer, &chat, rect, header, now);
        content.finish(ui.ctx());
    }

    /// The message list, scrolling under the floating header and field.
    #[allow(clippy::too_many_arguments)]
    fn chat_history(&mut self, ui: &mut Ui, peer: PeerId, chat: &ChatInfo, rect: Rect, topic: Option<i32>, source: Option<PeerId>, group: bool, now: f64) {
        // In channels views replace ticks; in "Saved Messages" there is nobody to read.
        let ticks = |m: &Msg| (m.out && !matches!(chat.kind, ChatKind::Channel | ChatKind::Saved)).then_some(m.id <= chat.read_out);
        let bar = if self.compose_bar_shown(peer) { COMPOSE_BAR_H + 8.0 } else { 0.0 };
        // Messages scroll under the floating glass header and input field.
        let mut load_older = None;
        let mut action = None;
        let (mut ad_seen, mut ad_action) = (Vec::new(), None);
        let mut open_calendar = None;
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
        child.set_clip_rect(rect);
        let pin_h = self.music_bar_h() + self.translate_bar_h(peer) + self.paid_bar_h(peer) + self.business_bot_bar_h(peer) + self.pin_bar_h(peer) + self.saved_bar_h(peer);
        let scroll_bottom = std::mem::take(&mut self.scroll.to_bottom);
        let scrolled = egui::ScrollArea::vertical()
            .id_salt(("history", peer))
            .auto_shrink(false)
            .stick_to_bottom(true)
            .show(&mut child, |ui| {
                ui.add_space(HEADER_H + 16.0 + pin_h);
                let mut empty_private = false;
                let mut empty_other = false;
                match self.history.get(&peer) {
                    None => {
                        ui.add_space(40.0);
                        ui.vertical_centered(|ui| ui.add(egui::Spinner::new().color(ink())));
                    }
                    Some(all) => {
                        // In a forum, show only the open topic.
                        // Saved Messages likewise show only the picked source.
                        // A tag keeps only messages carrying that reaction; it loads them all at once.
                        let tag = self.saved_tag(chat);
                        let tagged = |m: &Msg| tag.as_ref().is_none_or(|t| m.reactions.iter().any(|r| &r.emoji == t));
                        let msgs: Vec<&Msg> = all.iter().filter(|m| topic.is_none_or(|t| m.topic_id() == t) && source.is_none_or(|s| m.saved_from == Some(s)) && tagged(m)).collect();
                        let exhausted = tag.is_some() || match (topic, source) {
                            (Some(t), _) => self.forum.exhausted.contains(&(peer, t)),
                            (_, Some(s)) => self.saved.exhausted.contains(&s),
                            _ => self.exhausted.get(&peer).copied().unwrap_or(false),
                        };
                        if !msgs.is_empty() && !exhausted {
                            let w = ui.available_width();
                            let (r, _) = ui.allocate_exact_size(vec2(w, 36.0), Sense::hover());
                            let b = Rect::from_center_size(r.center(), vec2(200.0, 32.0));
                            let label = if self.loading_older { l!("Завантаження…", "Loading…") } else { l!("Раніші повідомлення", "Earlier messages") };
                            if glass::button(ui, b, ("older", peer), label, false, !self.loading_older).clicked() {
                                load_older = Some(msgs[0].id);
                            }
                        }
                        let mut last_day = "";
                        let unread_from = self.unread_divider(peer);
                        let jump = self.scroll.jump.filter(|j| j.0 == peer);
                        let mut heights = self.scroll.row_h.borrow_mut();
                        let spacing = ui.spacing().item_spacing.y;
                        let mut i = 0;
                        while i < msgs.len() {
                            let m = msgs[i];
                            // Album: consecutive photos with the same grouped_id form one row.
                            let mut end = i + 1;
                            if m.photo && m.group.is_some() {
                                while end < msgs.len() && msgs[end].photo && msgs[end].group == m.group {
                                    end += 1;
                                }
                            }
                            let album = &msgs[i..end];
                            i = end;
                            // Posts below this row: ads go between them (`posts_between`).
                            let below = msgs.len() - end;
                            let mut ad_here = |ui: &mut Ui| {
                                if topic.is_none() && below > 0 {
                                    let (seen, a) = self.ad_card(ui, peer, below);
                                    ad_seen.extend(seen);
                                    ad_action = a.or(ad_action.take());
                                }
                            };
                            let new_day = m.day != last_day;
                            last_day = &m.day;
                            // Virtualization: a row far from the screen and already measured is just empty space.
                            // The height may be stale, but it's remeasured as soon as the row comes close.
                            let top = ui.cursor().top();
                            let jumping = jump.is_some_and(|j| album.iter().any(|x| x.id == j.1));
                            if !jumping
                                && let Some(&h) = heights.get(&(peer, m.id))
                                && !ui.is_rect_visible(Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=top + h).expand(VIRTUAL_MARGIN))
                            {
                                ui.allocate_space(vec2(ui.available_width(), (h - spacing).max(0.0)));
                                continue;
                            }
                            if new_day && day_chip(ui, &m.day).clicked() {
                                open_calendar = Some(m.ts);
                            }
                            if unread_from == Some(m.id) {
                                unread_bar(ui);
                            }
                            // A message that just arrived rises into place; history loaded on open doesn't.
                            let mut entry = self.motion.appearing(peer, m.id, now).map(|start| motion::entry_begin(ui, start));
                            let row_top = ui.cursor().top();
                            let mut entry_end = |ui: &mut Ui| {
                                if let Some(e) = entry.take() {
                                    let row = Rect::from_x_y_ranges(ui.max_rect().x_range(), row_top..=ui.cursor().top());
                                    motion::entry_end(ui, e, row, m.out);
                                }
                            };
                            if album.len() > 1 {
                                let ids: Vec<i32> = album.iter().map(|m| m.id).collect();
                                // A whole-chat translation replaces the caption, as in a single message.
                                let caption = album.iter().find(|x| !x.text.is_empty()).copied();
                                let shown = caption.and_then(|c| self.translated_msg(peer, c));
                                let items: Vec<&Msg> = album.iter().map(|&x| shown.as_ref().filter(|s| s.id == x.id).unwrap_or(x)).collect();
                                let look = Look {
                                    chosen: &[],
                                    group,
                                    revealed: false,
                                    picking: !self.picked.is_empty(),
                                    picked: ids.iter().all(|id| self.picked.contains(id)),
                                    play: PlayView::default(),
                                    ticks: ticks(m),
                                    chat: Some(chat),
                                    pending: None,
                                    manual: album.iter().any(|m| self.media_manual(peer, chat, m)),
                                    translated: shown.is_some(),
                                };
                                let texs: Vec<_> = album.iter().map(|m| self.media_tex(peer, m)).collect();
                                let hidden: Vec<bool> = album.iter().map(|m| self.media_hidden(peer, m)).collect();
                                if let Some(a) = album_bubble(ui, &items, &texs, &hidden, look) {
                                    action = Some(a);
                                }
                                if let Some(c) = caption {
                                    self.want_translation(ui, peer, c, top);
                                }
                                entry_end(ui);
                                ad_here(ui);
                                heights.insert((peer, m.id), ui.cursor().top() - top);
                                continue;
                            }
                            if let Some(a) = self.message_row(ui, peer, chat, &msgs, m, topic, group, jump, now) {
                                action = Some(a);
                            }
                            entry_end(ui);
                            ad_here(ui);
                            heights.insert((peer, m.id), ui.cursor().top() - top);
                        }
                        // The first ad goes after the newest post, as in Telegram Desktop.
                        if topic.is_none() && !msgs.is_empty() {
                            let (seen, a) = self.ad_card(ui, peer, 0);
                            ad_seen.extend(seen);
                            ad_action = a.or(ad_action.take());
                        }
                        if msgs.is_empty() {
                            empty_private = chat.kind == ChatKind::User && topic.is_none() && source.is_none() && tag.is_none();
                            empty_other = !empty_private;
                        }
                    }
                }
                if empty_other || (empty_private && !self.business_intro_card(ui, peer)) {
                    ui.add_space(60.0);
                    ui.vertical_centered(|ui| ui.label(egui::RichText::new(l!("Тут поки порожньо", "Nothing here yet")).color(ink_dim())));
                }
                ui.add_space(self.composer_h + 26.0 + bar);
                if scroll_bottom {
                    ui.scroll_to_cursor(Some(Align::BOTTOM));
                }
            });
        self.track_bottom(&scrolled);
        self.translate_wanted(peer);
        self.effects_frame(ui, peer, rect, now);
        self.fact_check_frame(peer);
        self.view_once_frame();
        if let Some(before) = load_older {
            self.loading_older = true;
            match (topic, source) {
                (Some(t), _) => self.send(Cmd::OpenTopic { peer, topic: t, before: Some(before) }),
                (_, Some(s)) => self.send(Cmd::LoadSavedHistory { saved: peer, source: s, before: Some(before) }),
                _ => self.send(Cmd::LoadOlder { peer, before }),
            }
        }
        if let Some(a) = action {
            self.apply(peer, a);
        }
        if let Some(ts) = open_calendar {
            self.open_calendar(peer, Some(ts));
        }
        for id in ad_seen {
            self.ad_seen(&id);
        }
        if let Some((id, a)) = ad_action {
            self.ad_action(peer, &id, a);
        }

    }

    /// One message (not an album) with its reply quote, comments button and the jump highlight.
    #[allow(clippy::too_many_arguments)]
    fn message_row(&self, ui: &mut Ui, peer: PeerId, chat: &ChatInfo, msgs: &[&Msg], m: &Msg, topic: Option<i32>, group: bool, jump: Option<(PeerId, i32, f64)>, now: f64) -> Option<Action> {
        // In channels views replace ticks; in "Saved Messages" there is nobody to read.
        let ticks = |m: &Msg| (m.out && !matches!(chat.kind, ChatKind::Channel | ChatKind::Saved)).then_some(m.id <= chat.read_out);
        let mut action = None;
        if let Some(poll) = &m.poll {
            self.publish_poll_pics(poll);
        }
        // In a forum, a "reply" to the topic root is just a message in the topic, no quote.
        let quoted = m.reply_quote.as_ref().map(|q| q.replace('\n', " "));
        let reply = m.reply_to.filter(|r| topic.is_none_or(|t| *r != t)).map(|id| match (&m.reply_elsewhere, msgs.iter().find(|x| x.id == id)) {
            // The id belongs to another chat: name that chat instead of looking it up here.
            (Some(chat), _) => {
                let chat = if chat.is_empty() { l!("Інший чат", "Another chat") } else { chat.as_str() };
                (lf!("Відповідь у «{chat}»", "Reply in «{chat}»"), quoted.unwrap_or_else(|| l!("Повідомлення", "Message").to_owned()), None, None)
            }
            (None, Some(r)) => (author(r, &self.me), quoted.unwrap_or_else(|| quote(r)), self.author_color(r), self.author_pattern(r)),
            (None, None) => (l!("Відповідь", "Reply").to_owned(), quoted.unwrap_or_else(|| l!("Повідомлення", "Message").to_owned()), None, None),
        });
        let kind = m.media.as_ref().map(|i| i.kind);
        let manual = self.media_manual(peer, chat, m);
        let animated = self.settings.autoplay && (m.video_sticker || m.lottie)
            || (matches!(kind, Some(MediaKind::Gif | MediaKind::Round)) && !manual)
            || (kind == Some(MediaKind::Video) && self.playback.player.is(peer, m.id));
        // Hidden media shows its blurred copy and doesn't play.
        let hidden = self.media_hidden(peer, m);
        let animated = animated && !hidden;
        let clip = self.playback.clips.get(&(peer, m.id)).and_then(|c| c.tex.as_ref()).filter(|_| !hidden);
        let photo = clip.or(self.media_tex(peer, m));
        let sticker = clip.or(m.sticker.as_ref().and_then(|s| self.textures.get(&ImgKey::Sticker(s.0))));
        let revealed = self.revealed.contains(&(peer, m.id));
        let bubble_top = ui.cursor().top();
        let chosen = self.multi_vote.get(&(peer, m.id)).map_or(&[][..], |v| v.as_slice());
        // A whole-chat translation replaces the text.
        let shown = self.translated_msg(peer, m);
        let look = Look {
            chosen,
            group,
            revealed,
            picking: !self.picked.is_empty(),
            picked: self.picked.contains(&m.id),
            play: if m.media.is_some() { PlayView { saved: self.music_saved(m), ..self.play_view(peer, m.id) } } else { PlayView::default() },
            ticks: ticks(m).filter(|_| m.id > 0),
            chat: Some(chat),
            pending: self.pending_state(m.id),
            manual,
            translated: shown.is_some(),
        };
        self.rich_prepare(ui, peer, m);
        if let Some(a) = bubble(ui, shown.as_ref().unwrap_or(m), look, reply, photo, sticker) {
            action = Some(a);
        }
        self.want_translation(ui, peer, m, bubble_top);
        // A layout drawn whole in the bubble needs no button; a cut one does.
        if m.rich && m.rich_page.as_ref().is_none_or(|p| p.part) {
            let w = (ui.available_width() * 0.72).min(340.0);
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
            let x = if m.out { row.right() - 10.0 - w } else { row.left() + 10.0 };
            let b = Rect::from_min_size(pos2(x, row.top() + 2.0), vec2(w, 32.0));
            if glass::button(ui, b, ("rich", m.id), l!("Відкрити повністю", "Open in full"), false, true).clicked() {
                action = Some(Action::RichMessage(m.id));
            }
        }
        if let Some(n) = m.comments {
            let w = (ui.available_width() * 0.72).min(340.0);
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
            let b = Rect::from_min_size(pos2(row.left() + 10.0, row.top() + 2.0), vec2(w, 32.0));
            if glass::button(ui, b, ("comments", m.id), &format!("💬  {}", comments_label(n)), false, true).clicked() {
                action = Some(Action::Comments(m.id));
            }
        }
        if ui.is_rect_visible(Rect::from_x_y_ranges(ui.max_rect().x_range(), bubble_top..=ui.cursor().top())) {
            if animated {
                self.playback.clip_wanted.borrow_mut().push((peer, m.id));
            }
            self.want_prefetch(peer, chat, m);
        }
        if let Some((_, id, start)) = jump
            && id == m.id
        {
            let row = Rect::from_x_y_ranges(ui.max_rect().x_range(), bubble_top..=ui.cursor().top());
            let age = now - start;
            // Several frames in a row: content height may change while photos load.
            if age < 0.3 {
                ui.scroll_to_rect(row, Some(Align::Center));
            }
            let a = (1.0 - age / JUMP_FLASH).clamp(0.0, 1.0) as f32;
            ui.painter().rect_filled(row.shrink2(vec2(4.0, 0.0)), 14.0, rgba(glass::chat_accent(), (a * 70.0) as u8));
        }
        action
    }

    /// The floating header, as Apple's 2025 toolbars: a glass capsule that hugs the avatar or back
    /// arrow, title and status, and the search button as a glass circle of its own, with the history
    /// showing between them. Searching, the capsule grows into the search field on a spring.
    /// Returns the whole header row.
    #[allow(clippy::too_many_arguments)]
    fn chat_header(&mut self, ui: &mut Ui, peer: PeerId, chat: &ChatInfo, rect: Rect, topic: Option<i32>, group: bool, now: f64) -> Rect {
        let row = Rect::from_min_size(rect.min, vec2(rect.width(), HEADER_H));
        // What scrolls under the floating pieces softens toward the top edge.
        glass::scroll_edge(ui.painter(), Rect::from_min_size(rect.min, vec2(rect.width(), HEADER_H + 14.0)), true);
        let search_btn = Rect::from_center_size(pos2(row.right() - HEADER_H / 2.0, row.center().y), vec2(HEADER_H - 6.0, HEADER_H - 6.0));
        let searching = self.chat_search.is_some();
        let lead = if topic.is_none() && self.layout.narrow { layout::BACK_W } else { 0.0 };
        let text_x = row.left() + 66.0 + lead;
        let max_right = search_btn.left() - 10.0;

        // The title and status are measured first: the capsule is as wide as they are.
        let open_topic = topic.and_then(|t| self.forum.topics.get(&peer)?.iter().find(|x| x.id == t).cloned());
        let title = open_topic.as_ref().map_or(chat.title.as_str(), |t| t.title.as_str());
        let status = namecolor::live_status(ui.ctx(), chat).filter(|_| open_topic.is_none());
        let badge = chat.bot_verification_icon.filter(|_| open_topic.is_none());
        let status_w = if status.is_some() { namecolor::STATUS_PT + 4.0 } else { 0.0 } + if badge.is_some() { namecolor::STATUS_PT + 4.0 } else { 0.0 };
        let title_w = max_right - text_x - 22.0;
        let g = elided(ui, title, 16.5, ink(), title_w - status_w);
        let typing = self.typing.get(&peer).filter(|(_, until)| *until > now);
        let (sub, color) = match typing {
            Some((who, _)) if group && !who.is_empty() => (lf!("{who} друкує…", "{who} is typing…"), ACCENT),
            Some(_) => (l!("друкує…", "typing…").to_owned(), ACCENT),
            None if topic.is_some() => (lf!("тема · {}", "topic · {}", chat.title), ink_dim()),
            None => match chat.kind {
                ChatKind::User => match chat.presence.text() {
                    Some(t) => (t, if chat.presence.online() { ACCENT } else { ink_dim() }),
                    None => (l!("особистий чат", "private chat").to_owned(), ink_dim()),
                },
                ChatKind::Bot => (l!("бот", "bot").to_owned(), ink_dim()),
                ChatKind::Group => (l!("група", "group").to_owned(), ink_dim()),
                ChatKind::Channel => (l!("канал", "channel").to_owned(), ink_dim()),
                ChatKind::Saved => (l!("ваші нотатки", "your notes").to_owned(), ink_dim()),
            },
        };
        let sub_g = elided(ui, &sub, 12.5, color, title_w);
        let hug = text_x + (g.size().x + status_w).max(sub_g.size().x) + 24.0;
        let want = if searching { max_right } else { hug.clamp(row.left() + HEADER_H, max_right) };
        let right = motion::follow(ui.ctx(), ui.scope_id().with(("header-w", peer)), want, 0.5, motion::Spring::SNAPPY);
        let header = Rect::from_min_max(row.min, pos2(right.min(max_right), row.bottom()));
        glass::glass(ui.painter(), header, Glass::tinted(HEADER_H / 2.0, glass::chrome(), 110).with_shadow().frosted(0.96));
        let p = ui.painter().with_clip_rect(header.intersect(ui.clip_rect()));
        if topic.is_some() {
            // In a topic, a back-to-topic-list button replaces the avatar.
            let back = Rect::from_center_size(pos2(header.left() + 34.0, header.center().y), vec2(40.0, 40.0));
            if glass::icon_button(ui, back, "topic-back", Icon::ChevronLeft, false, true).on_hover_text(l!("До списку тем", "Back to topics")).clicked() {
                self.forum.open = None;
                self.compose = Compose::New;
            }
        } else {
            // A narrow window shows the chat alone: the back arrow returns to the list.
            let lead = if self.back_to_list(ui, header) { layout::BACK_W } else { 0.0 };
            let tex = self.textures.get(&ImgKey::Avatar(peer));
            glass::avatar(&p, pos2(header.left() + 34.0 + lead, header.center().y), 21.0, &chat.title, peer.bot_api_dialog_id_unchecked(), kind_icon(chat.kind), tex);
        }
        if glass::icon_button(ui, search_btn, "chat-search", Icon::Search, searching, true).on_hover_text(l!("Пошук у чаті", "Search in chat")).clicked() {
            self.chat_search = if searching { None } else { Some(Search::default()) };
        }
        if self.chat_search.is_none() {
            // Click on the title opens chat info, as in Telegram Desktop.
            let left = if topic.is_some() { header.left() + 60.0 } else { header.left() + 8.0 + lead };
            let area = Rect::from_min_max(pos2(left, header.top()), header.max);
            let resp = ui.interact(area, ui.scope_id().with(("chat-title", peer)), Sense::click());
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.on_hover_text(l!("Інформація про чат", "Chat info")).clicked() {
                if self.info.is_some() {
                    self.info = None;
                } else {
                    self.open_info(peer);
                }
            }
        }
        // The calendar sits at the end of the grown capsule.
        let cal = Rect::from_center_size(pos2(header.right() - 32.0, header.center().y), vec2(38.0, 38.0));
        if self.chat_search.is_some() && glass::icon_button(ui, cal, "chat-calendar", Icon::Calendar, self.calendar.is_some(), true).on_hover_text(l!("Перейти до дати", "Jump to date")).clicked() {
            self.open_calendar(peer, None);
        }
        if let Some(s) = &mut self.chat_search {
            let field = Rect::from_min_max(pos2(text_x - 4.0, header.top() + 11.0), pos2((cal.left() - 10.0).max(text_x + 40.0), header.bottom() - 11.0));
            let hint = if s.picking { l!("Ім'я учасника", "Member name") } else { l!("Пошук у чаті", "Search in chat") };
            let resp = glass::search_field(ui, field, &mut s.query, hint);
            if !resp.has_focus() && s.query.is_empty() && s.edited_at == 0.0 {
                resp.request_focus();
                s.edited_at = now;
            }
            if resp.changed() {
                s.edited_at = now;
            }
            if let Some(query) = s.due(now) {
                s.requested = s.key();
                let (kind, from) = (s.kind, s.from.as_ref().map(|f| f.0));
                self.send(Cmd::Search { peer: Some(peer), query, kind, from });
            }
            self.search_members_due(peer, now);
        } else {
            let end = pos2(text_x + g.size().x, header.center().y - 20.0 + g.size().y / 2.0);
            p.galley(pos2(text_x, header.center().y - 20.0), g, ink());
            let after = namecolor::status_after(&p, end, status, namecolor::STATUS_PT);
            namecolor::status_after(&p, pos2(end.x + after, end.y), badge, namecolor::STATUS_PT);
            p.galley(pos2(text_x, header.center().y + 11.0 - sub_g.size().y / 2.0), sub_g, color);
        }

        row
    }

    /// The bottom: join / mute bar, Start for bots, or the field with its buttons; then the overlays.
    fn chat_bottom(&mut self, ui: &mut Ui, peer: PeerId, chat: &ChatInfo, rect: Rect, header: Rect, now: f64) {
        // Not a member of a public chat: "Join"; a channel subscriber gets only the notifications toggle.
        if !chat.joined || !chat.can_post {
            let bar = Rect::from_min_max(pos2(rect.left(), rect.bottom() - COMPOSER_H), rect.max);
            let (label, accent) = match (chat.joined, chat.muted) {
                (false, _) => (l!("Приєднатися", "Join"), true),
                (true, true) => (l!("Увімкнути сповіщення", "Unmute"), false),
                (true, false) => (l!("Вимкнути сповіщення", "Mute"), false),
            };
            if glass::button(ui, bar, ("bottom-bar", peer), label, accent, true).clicked() {
                if chat.joined {
                    self.apply_chat(peer, ChatAction::Mute(!chat.muted));
                } else {
                    self.send(Cmd::Join(peer));
                }
            }
            self.composer_h = COMPOSER_H;
            self.chat_overlays(ui, peer, rect, header, bar.top() - 8.0);
            return;
        }
        if self.start_bot_bar(ui, peer, chat.kind, rect) {
            self.composer_h = COMPOSER_H;
            self.chat_overlays(ui, peer, rect, header, rect.bottom() - COMPOSER_H - 8.0);
            return;
        }
        // [send as] [📎] [input field] [🙂] [➤]
        let circle = |x: f32| Rect::from_min_size(pos2(x, rect.bottom() - COMPOSER_H), vec2(COMPOSER_H, COMPOSER_H));
        let send_btn = circle(rect.right() - COMPOSER_H);
        let sticker_btn = circle(send_btn.left() - 8.0 - COMPOSER_H);
        let send_as = self.send_as_width(chat);
        let attach_btn = circle(rect.left() + send_as);
        let n_scheduled = self.sched.lists.get(&peer).map_or(0, Vec::len);
        let sched_btn = circle(sticker_btn.left() - 8.0 - COMPOSER_H);
        let input_right = if n_scheduled > 0 { sched_btn.left() } else { sticker_btn.left() } - 8.0;
        // The field grows with the text (Shift+Enter), buttons stay at the bottom.
        let bot_menu = self.bot_menu_width(peer, chat.kind);
        let input_left = attach_btn.right() + 8.0 + bot_menu;
        let rows = {
            let job = format::markup_layout(&self.draft, glass::AREA_FONT, ink(), ink(), ink(), (input_right - input_left - 40.0).max(40.0));
            ui.painter().layout_job(job).rows.len().clamp(1, COMPOSER_ROWS)
        };
        let line_h = ui.fonts_mut(|f| f.row_height(&FontId::proportional(glass::AREA_FONT)));
        let input_h = (rows as f32 * line_h + 26.0).max(COMPOSER_H);
        self.composer_h = input_h;
        let input = Rect::from_min_max(pos2(input_left, rect.bottom() - input_h), pos2(input_right, rect.bottom()));
        let mut above = input.top() - 8.0;
        if self.compose_bar_shown(peer) {
            let bar_rect = Rect::from_min_max(pos2(rect.left(), above - COMPOSE_BAR_H), pos2(send_btn.right(), above));
            self.compose_bar(ui, peer, bar_rect);
            above = bar_rect.top() - 8.0;
        }
        above = self.link_preview_bar(ui, rect.left(), send_btn.right(), above, now);
        for u in self.uploads.iter().take(3) {
            above = upload_pill(ui, u, pos2(rect.left(), above)) - 6.0;
        }
        if self.uploads.len() > 3 {
            let more = lf!("і ще {}", "and {} more", self.uploads.len() - 3);
            ui.painter().text(pos2(rect.left() + 14.0, above - 8.0), Align2::LEFT_CENTER, more, FontId::proportional(12.5), ink_dim());
            above -= 20.0;
        }
        let b = Bottom { attach: attach_btn, sticker: sticker_btn, scheduled: sched_btn, send: send_btn, input, above };
        self.composer_buttons(ui, peer, rect, header, &b, n_scheduled);
        if send_as > 0.0 {
            self.send_as_button(ui, peer, circle(rect.left()));
        }
        if self.replacement_bars(ui, peer, rect, header, &b, now) {
            return;
        }
        self.paste_files(ui, peer);
        if bot_menu > 0.0 {
            self.bot_menu_button(ui, circle(attach_btn.right() + 8.0));
        }
        let suggest_rect = Rect::from_min_max(pos2(rect.left(), (above - 300.0).max(header.bottom() + 8.0)), pos2(send_btn.right(), above));
        self.suggest_view(ui, peer, chat.kind, suggest_rect, now);
        self.sticker_suggest_view(ui, peer, suggest_rect);
        glass::glass(ui.painter(), input, Glass::tinted((input.height() / 2.0).min(25.0), glass::chrome(), 110).with_shadow().frosted(0.96));
        let arrow_edit = self.can_edit_by_arrow() && ui.input(|i| i.key_pressed(Key::ArrowUp) && i.modifiers.is_none());
        let send_mods = self.send_mods();
        self.format_keys(ui, l!("Повідомлення", "Message"));
        let marks = self.spell_marks();
        // The hint names the field's state, so it changes only while the field is empty: the caret stays.
        let hint = if self.dictation.busy(peer) && self.draft.is_empty() { l!("Розпізнавання мовлення…", "Recognising speech…") } else { l!("Повідомлення", "Message") };
        self.dictation_field(ui, peer);
        let (resp, submitted, at) = glass::rich_area(ui, input, &mut self.draft, hint, send_mods, &marks);
        // The price of each message, by the field's right edge (the hint names the field, so it stays).
        if let Some(n) = chat.paid_stars {
            let at = pos2(input.right() - 14.0, input.bottom() - COMPOSER_H / 2.0);
            ui.painter().text(at, Align2::RIGHT_CENTER, format!("⭐ {n}"), FontId::proportional(12.5), ink_dim());
        }
        self.spell_menu(&resp, at);
        if self.take_composer_focus() {
            resp.request_focus();
        }
        // ↑ in an empty composer edits the last own message, as in Telegram Desktop.
        if arrow_edit && resp.has_focus() {
            self.edit_last();
        }
        if resp.changed() {
            self.draft_edited_at = now;
            if !self.draft.is_empty() && now - self.typing_sent_at > TYPING_EVERY && chat.kind != ChatKind::Saved {
                self.typing_sent_at = now;
                self.send(Cmd::Typing(peer));
            }
        }
        if now - self.draft_edited_at > DRAFT_DELAY {
            self.flush_draft();
        }
        self.update_inline(peer, now, resp.changed());
        if self.inline.as_ref().is_some_and(|i| i.results_for.is_some()) {
            let panel = Rect::from_min_max(pos2(rect.left(), (above - 320.0).max(header.bottom() + 8.0)), pos2(rect.right(), above));
            self.inline_view(ui, peer, panel);
        }
        let enter = submitted;
        let editing = matches!(self.compose, Compose::Edit(_));
        // A media message may be saved with no caption.
        let can_send = !self.draft.trim().is_empty() || self.editing_media().is_some();
        // Empty field shows the microphone button, as in Telegram.
        let mic = !can_send && !editing;
        let icon = if editing { Icon::Check } else if mic { Icon::Mic } else { Icon::Send };
        let mut send = glass::icon_button(ui, send_btn, "send", icon, true, can_send || mic);
        if mic {
            send = send.on_hover_text(l!("Записати голосове (права кнопка — відеоповідомлення)", "Record voice (right click — video message)"));
            let (mut round, mut dictate) = (false, false);
            send.context_menu(|ui| {
                if glass::menu_button(ui, Icon::Video, l!("Записати відеоповідомлення", "Record video message")).clicked() {
                    round = true;
                }
                if glass::menu_button(ui, Icon::Text, l!("Диктувати текстом", "Dictate as text")).clicked() {
                    dictate = true;
                }
                self.dictation_langs_menu(ui, peer);
            });
            if round {
                self.start_round(peer);
            }
            if dictate {
                self.start_dictation(peer);
            }
        }
        if mic && send.clicked() {
            self.start_recording(peer);
        } else if send.clicked() || (enter && can_send) {
            self.send_draft();
            resp.request_focus();
        }
        // Right-click on "send": an effect, silent, scheduled or when online, as in Telegram Desktop.
        if can_send && !editing {
            enum Choice {
                Effect(i64),
                Silent,
                Schedule,
                WhenOnline,
                Ai,
            }
            let effects = self.send_effects(peer);
            let premium = self.profile.premium;
            // Only when the user's last seen time is visible: otherwise "online" can't be told.
            let when_online = self.chats.iter().any(|c| c.id == peer && c.kind == ChatKind::User && matches!(c.presence, crate::backend::Presence::Online(_) | crate::backend::Presence::Offline(_)));
            let mut choice = None;
            send.context_menu(|ui| {
                ui.set_min_width(204.0);
                if !effects.is_empty() {
                    if let Some(id) = effects::strip(ui, &effects, premium, None) {
                        choice = Some(Choice::Effect(id));
                    }
                    ui.separator();
                }
                if glass::menu_button(ui, Icon::BellOff, l!("Надіслати без звуку", "Send without sound")).clicked() {
                    choice = Some(Choice::Silent);
                }
                if glass::menu_button(ui, Icon::Clock, l!("Запланувати…", "Schedule…")).clicked() {
                    choice = Some(Choice::Schedule);
                }
                if when_online && glass::menu_button(ui, Icon::Clock, l!("Надіслати, коли буде в мережі", "Send when online")).clicked() {
                    choice = Some(Choice::WhenOnline);
                }
                ui.separator();
                if glass::menu_button(ui, Icon::Sparkles, l!("Редактор ШІ…", "AI editor…")).clicked() {
                    choice = Some(Choice::Ai);
                }
            });
            match choice {
                Some(Choice::Effect(id)) => self.send_with_effect(id),
                Some(Choice::Silent) => self.send_draft_with(SendOpts { silent: true, schedule: None, ..Default::default() }),
                Some(Choice::Schedule) => self.sched.ask = Some((ScheduleFor::Draft, String::new())),
                Some(Choice::WhenOnline) => self.send_draft_with(SendOpts { schedule: Some(crate::backend::WHEN_ONLINE), ..Default::default() }),
                Some(Choice::Ai) => self.open_ai_compose(peer),
                None => {}
            }
        }
        if self.sched.ask.is_some() {
            let panel = Rect::from_min_max(pos2((send_btn.right() - 300.0).max(rect.left()), above - 236.0), pos2(send_btn.right(), above));
            self.schedule_view(ui, panel);
        }
        self.chat_overlays(ui, peer, rect, header, above);
        self.format_bar(ui, Rect::from_min_max(pos2(rect.left(), header.bottom()), pos2(send_btn.right(), rect.bottom())));
    }

    /// Attach (with its menu), stickers and the scheduled list, and their panels.
    fn composer_buttons(&mut self, ui: &mut Ui, peer: PeerId, rect: Rect, header: Rect, b: &Bottom, n_scheduled: usize) {
        let Bottom { attach: attach_btn, sticker: sticker_btn, scheduled: sched_btn, send: send_btn, above, .. } = *b;
        self.attach_bots_load();
        self.url_auth_load();
        let attach = glass::icon_button(ui, attach_btn, "attach", Icon::Attach, false, true).on_hover_text(l!("Надіслати файл", "Send file"));
        if attach.clicked() {
            self.pick_files(peer, false);
        }
        let can_poll = self.chats.iter().any(|c| c.id == peer && matches!(c.kind, ChatKind::Group | ChatKind::Channel | ChatKind::Bot | ChatKind::Saved));
        attach.context_menu(|ui| {
            if glass::menu_button(ui, Icon::File, l!("Надіслати без стиснення", "Send without compression")).clicked() {
                self.pick_files(peer, true);
            }
            // Polls go to groups, channels, bots and Saved Messages, as in Telegram.
            if can_poll && glass::menu_button(ui, Icon::Poll, l!("Опитування", "Poll")).clicked() {
                self.open_poll_form(peer);
            }
            // Checklists go anywhere, private chats included.
            if glass::menu_button(ui, Icon::Todo, l!("Чеклист", "Checklist")).clicked() {
                self.open_todo_form(peer);
            }
            self.share_menu_items(ui, peer);
            self.attach_menu_items(ui, peer);
            self.demo_photo_item(ui, peer);
        });
        if glass::icon_button(ui, sticker_btn, "stickers", Icon::Smile, self.stickers.open, true).on_hover_text(l!("Стікери", "Stickers")).clicked() {
            self.stickers.open = !self.stickers.open;
            if self.stickers.open {
                self.request_stickers();
            }
        }
        if n_scheduled > 0 {
            let hint = lf!("Заплановані: {n_scheduled}", "Scheduled: {n_scheduled}");
            if glass::icon_button(ui, sched_btn, "scheduled", Icon::Clock, self.sched.open, true).on_hover_text(hint).clicked() {
                self.sched.open = !self.sched.open;
            }
        }
        if self.stickers.open {
            let panel = Rect::from_min_max(pos2((send_btn.right() - 380.0).max(rect.left()), (above - 380.0).max(header.bottom() + 8.0)), pos2(send_btn.right(), above));
            self.sticker_view(ui, peer, panel);
        }
        if self.sched.open && n_scheduled > 0 {
            let panel = Rect::from_min_max(pos2(rect.left(), (above - 360.0).max(header.bottom() + 8.0)), pos2(rect.right(), above));
            self.scheduled_view(ui, peer, panel);
        }
    }

    /// Bars that take the place of the field: selected messages, a recording, a voice draft.
    /// Returns `true` when one was drawn (the overlays are drawn too).
    fn replacement_bars(&mut self, ui: &mut Ui, peer: PeerId, rect: Rect, header: Rect, b: &Bottom, now: f64) -> bool {
        let Bottom { send: send_btn, input, above, .. } = *b;
        if !self.picked.is_empty() {
            let bar = Rect::from_min_max(pos2(rect.left(), send_btn.top()), send_btn.max);
            self.selection_bar(ui, peer, bar);
            self.chat_overlays(ui, peer, rect, header, above);
            return true;
        }
        if self.rec.voice.as_ref().is_some_and(|(p, _)| *p != peer) {
            self.cancel_recording();
        }
        if self.rec.draft.as_ref().is_some_and(|(p, _)| *p != peer) || self.rec.round.as_ref().is_some_and(|(p, _)| *p != peer) {
            self.cancel_recording();
        }
        if self.rec.round.is_some() {
            self.round_bar(ui, input, rect, now);
            let send = glass::icon_button(ui, send_btn, "send", Icon::Send, true, true).on_hover_text(l!("Надіслати відеоповідомлення", "Send video message"));
            let picked = self.recording_effect_menu(peer, &send);
            if let Some(id) = picked {
                if self.allow_effect(id) {
                    self.send_round_with(Some(id));
                }
            } else if send.clicked() {
                self.send_round();
            }
            self.chat_overlays(ui, peer, rect, header, above);
            return true;
        }
        if self.rec.draft.is_some() {
            self.voice_draft_bar(ui, input);
            let send = glass::icon_button(ui, send_btn, "send", Icon::Send, true, true).on_hover_text(l!("Надіслати голосове", "Send voice message"));
            let picked = self.recording_effect_menu(peer, &send);
            if let Some(id) = picked {
                if self.allow_effect(id) {
                    self.send_recording_with(Some(id));
                }
            } else if send.clicked() {
                self.send_recording();
            }
            self.chat_overlays(ui, peer, rect, header, above);
            return true;
        }
        if self.rec.voice.is_some() {
            self.recording_bar(ui, input, now);
            let (icon, tip) = if self.dictation.recording { (Icon::Check, l!("Перетворити на текст", "Turn into text")) } else { (Icon::Send, l!("Надіслати голосове", "Send voice message")) };
            let send = glass::icon_button(ui, send_btn, "send", icon, true, true).on_hover_text(tip);
            let picked = (!self.dictation.recording).then(|| self.recording_effect_menu(peer, &send)).flatten();
            if let Some(id) = picked {
                if self.allow_effect(id) {
                    self.send_recording_with(Some(id));
                }
            } else if send.clicked() {
                self.send_recording();
            }
            self.chat_overlays(ui, peer, rect, header, above);
            return true;
        }
        false
    }

    /// Right-click effects strip for recorded voice and round video send buttons (private chats).
    fn recording_effect_menu(&mut self, peer: PeerId, send: &egui::Response) -> Option<i64> {
        let effects = self.send_effects(peer);
        if effects.is_empty() {
            return None;
        }
        let premium = self.profile.premium;
        let mut picked = None;
        send.context_menu(|ui| {
            ui.set_min_width(204.0);
            picked = effects::strip(ui, &effects, premium, None);
        });
        picked
    }

    /// Panels over the chat (search, forwarding) and Esc handling.
    pub(super) fn chat_overlays(&mut self, ui: &mut Ui, peer: PeerId, rect: Rect, header: Rect, above: f32) {
        self.ephemeral_view(ui, peer, rect, above);
        self.chat_view_overlays(ui, peer, rect, header, above);
        if self.comments.as_ref().is_some_and(|c| c.peer != peer) {
            self.comments = None;
        }
        if self.comments.is_some() {
            let w = rect.width().min(440.0);
            let panel = Rect::from_min_max(pos2(rect.right() - w, header.bottom() + 8.0), rect.max);
            self.comments_view(ui, panel);
        }
        if self.chat_search.is_some() {
            let panel = Rect::from_min_max(pos2(rect.left(), header.bottom() + 8.0), pos2(rect.right(), (header.bottom() + 340.0).min(above - 8.0)));
            self.chat_search_view(ui, peer, panel);
        }
        if self.forward.is_some() {
            let w = rect.width().min(380.0);
            let panel = Rect::from_center_size(rect.center(), vec2(w, (rect.height() - 120.0).min(480.0)));
            self.forward_view(ui, panel);
        }
        let esc = ui.input(|i| i.key_pressed(Key::Escape));
        // Windows above the chat close themselves on this Esc.
        if !esc || self.modal_open() {
            return;
        }
        if self.viewer.is_some() {
            // Closes the viewer itself.
        } else if self.comments.is_some() {
            self.comments = None;
        } else if self.rec.voice.is_some() || self.rec.draft.is_some() || self.rec.round.is_some() {
            self.cancel_recording();
        } else if self.forward.is_some() {
            self.forward = None;
        } else if self.inline.as_ref().is_some_and(|i| i.results_for.is_some()) {
            self.inline = None;
        } else if self.sched.open {
            self.sched.open = false;
        } else if self.sched.ask.is_some() {
            self.sched.ask = None;
        } else if self.stickers.open {
            self.stickers.open = false;
        } else if self.chat_search.is_some() {
            self.chat_search = None;
        } else if !self.picked.is_empty() {
            self.picked.clear();
        } else if self.compose_bar_shown(peer) {
            self.cancel_compose();
        } else if let Some(i) = &mut self.info {
            if i.confirm.take().is_none() {
                self.info = None;
            }
        } else if self.forum.open.is_some() {
            self.forum.open = None;
        } else {
            self.esc_fallback();
        }
    }

    /// Bottom panel in message selection mode.
    pub(super) fn selection_bar(&mut self, ui: &mut Ui, peer: PeerId, rect: Rect) {
        glass::glass(ui.painter(), rect, Glass::tinted(rect.height() / 2.0, glass::chrome(), 140).with_shadow().frosted(0.96));
        let close = Rect::from_center_size(pos2(rect.left() + rect.height() / 2.0, rect.center().y), vec2(36.0, 36.0));
        if glass::icon_button(ui, close, "pick-close", Icon::Close, false, true).clicked() {
            self.picked.clear();
            return;
        }
        let n = self.picked.len();
        ui.painter().text(pos2(close.right() + 12.0, rect.center().y), Align2::LEFT_CENTER, lp!(n, ["{n} повідомлення", "{n} повідомлення", "{n} повідомлень"], ["{n} message", "{n} messages"]), FontId::proportional(15.0), ink());
        let all_out = self.picked.iter().all(|id| self.find(peer, *id).is_some_and(|m| m.out));
        let btn = |i: f32| Rect::from_center_size(pos2(rect.right() - 30.0 - i * 46.0, rect.center().y), vec2(38.0, 38.0));
        let protected = self.protected(peer, &self.picked);
        if protected {
            if all_out && glass::icon_button(ui, btn(0.0), "pick-delete", Icon::Trash, false, true).on_hover_text(l!("Видалити", "Delete")).clicked() {
                let ids = std::mem::take(&mut self.picked);
                self.send(Cmd::Delete { peer, ids });
            }
            return;
        }
        if glass::icon_button(ui, btn(0.0), "pick-forward", Icon::Forward, true, true).on_hover_text(l!("Переслати", "Forward")).clicked() {
            let mut ids = std::mem::take(&mut self.picked);
            ids.sort_unstable();
            self.forward = Some(ForwardPicker { from: peer, ids, query: String::new(), reply: false });
        }
        if glass::icon_button(ui, btn(1.0), "pick-copy", Icon::Copy, false, true).on_hover_text(l!("Копіювати", "Copy")).clicked() {
            let mut msgs: Vec<&Msg> = self.picked.iter().filter_map(|id| self.find(peer, *id)).collect();
            msgs.sort_by_key(|m| m.id);
            let text = msgs.iter().map(|m| format!("{} [{}]\n{}", author(m, &self.me), m.time, m.text)).collect::<Vec<_>>().join("\n\n");
            self.ctx.copy_text(text);
            self.picked.clear();
            self.toast = Some((l!("Скопійовано", "Copied").into(), 0.0, false));
        }
        if all_out && glass::icon_button(ui, btn(2.0), "pick-delete", Icon::Trash, false, true).on_hover_text(l!("Видалити", "Delete")).clicked() {
            let ids = std::mem::take(&mut self.picked);
            self.send(Cmd::Delete { peer, ids });
        }
    }
}

/// "Unread messages" across the history, above the first message that came while we were away.
fn unread_bar(ui: &mut Ui) {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
    let band = Rect::from_center_size(r.center(), vec2(w, 24.0));
    ui.painter().rect_filled(band, 0.0, glass::veil(16));
    ui.painter().text(band.center(), Align2::CENTER_CENTER, l!("Непрочитані повідомлення", "Unread messages"), FontId::proportional(12.5), ink_dim());
}
