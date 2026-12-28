//! The message field and everything it sends: text, files, stickers, emoji, inline bots.

use super::*;

/// Stickers offered above the field for a typed emoji.
const SUGGEST_MAX: usize = 8;

impl App {
    pub(super) fn send_draft(&mut self) {
        self.send_draft_with(SendOpts::default());
    }

    pub(super) fn send_draft_with(&mut self, opts: SendOpts) {
        let opts = SendOpts { no_webpage: opts.no_webpage || self.link_preview_off(), ..opts };
        let text = self.draft.trim().to_owned();
        let Some(peer) = self.selected else { return };
        // A media message may lose its caption.
        if text.is_empty() && self.editing_media().is_none() {
            return;
        }
        // Paying for messages waits for the payments review: say so instead of a failed send.
        if !matches!(self.compose, Compose::Edit(_))
            && let Some(n) = self.chats.iter().find(|c| c.id == peer).and_then(|c| c.paid_stars)
        {
            self.toast = Some((lf!("Повідомлення тут коштують ⭐ {n}. Платні повідомлення Glassgram ще не надсилає.", "Messages here cost ⭐ {n}. Glassgram can't send paid messages yet."), 0.0, true));
            return;
        }
        self.draft.clear();
        match self.compose {
            Compose::Edit(id) => {
                self.compose = Compose::New;
                if let Some(m) = self.history.get_mut(&peer).and_then(|l| l.iter_mut().find(|m| m.id == id)) {
                    let (plain, ents) = format::parse(&text);
                    m.spans = format::from_entities(&plain, &ents, 0);
                    m.text = plain;
                    m.edited = true;
                }
                self.draft = std::mem::take(&mut self.edit_stash);
                self.send_media_edit(peer, id, text);
            }
            // A bare /shortcut in a private chat sends the matching quick reply even without the popup.
            _ if opts == SendOpts::default()
                && self.profile.premium
                && self.chats.iter().any(|c| c.id == peer && c.kind == ChatKind::User)
                && let Some(shortcut) = self.quick_reply_match(&text) =>
            {
                self.send_quick_reply(peer, shortcut);
                self.compose = Compose::New;
                self.quoting.clear();
            }
            // A lone game emoji is a game, as in Telegram Desktop.
            _ if opts == SendOpts::default() && dice::game_for(&text).is_some() => {
                let reply_to = self.take_reply();
                let emoji = dice::game_for(&text).unwrap_or_default().to_owned();
                self.send(Cmd::SendDice { peer, emoji, reply_to, send_as: self.send_as_for(peer) });
            }
            // Scheduled messages go straight to the server; the rest through the send queue.
            _ => {
                let reply_to = self.take_reply();
                if opts.schedule.is_some() {
                    self.send(Cmd::Send { peer, text, reply_to, opts, send_as: self.send_as_for(peer) });
                } else {
                    self.enqueue(peer, text, reply_to, &opts);
                }
            }
        }
        if opts.schedule.is_some() {
            self.send(Cmd::LoadScheduled(peer));
        }
        // After sending, the server clears the draft itself.
        if self.draft.is_empty() {
            self.draft_synced.clear();
            if let Some(c) = self.chat_mut(peer) {
                c.draft.clear();
            }
        }
    }

    /// What a new message replies to: an explicit reply or the open forum topic
    /// (replying to the topic's first message puts the message into it).
    /// Modifiers that send from the composer (Settings → Chat Settings).
    pub(super) fn send_mods(&self) -> egui::Modifiers {
        if self.settings.ctrl_enter { egui::Modifiers::COMMAND } else { egui::Modifiers::NONE }
    }

    pub(super) fn reply_target(&self) -> Option<ReplyTo> {
        let quote = |peer: PeerId, id: i32| self.quoting.get(peer, id).cloned();
        match (self.compose, self.selected) {
            (Compose::Reply(id), Some(peer)) => Some(ReplyTo { id, peer: None, quote: quote(peer, id), ephemeral: false }),
            (Compose::Reply(id), None) => Some(ReplyTo::to(id)),
            (Compose::ReplyEphemeral(id), _) => Some(ReplyTo::ephemeral(id)),
            (_, peer) => match peer.and_then(|p| self.quoting.elsewhere(p)) {
                Some((from, id)) => Some(ReplyTo { id, peer: Some(from), quote: quote(from, id), ephemeral: false }),
                None => self.forum.open.filter(|t| *t != GENERAL_TOPIC).map(ReplyTo::to),
            },
        }
    }

    /// The reply for a message being sent now; the reply bar closes with it.
    pub(super) fn take_reply(&mut self) -> Option<ReplyTo> {
        let reply = self.reply_target();
        let elsewhere = self.selected.is_some_and(|p| self.quoting.elsewhere(p).is_some());
        if matches!(self.compose, Compose::Reply(_) | Compose::ReplyEphemeral(_)) || elsewhere {
            self.compose = Compose::New;
            self.quoting.clear();
        }
        reply
    }

    /// System file picker in a separate thread, so as not to block the UI.
    pub(super) fn pick_files(&self, peer: PeerId, as_file: bool) {
        let (tx, ctx) = (self.picked_tx.clone(), self.ctx.clone());
        let title = if as_file { l!("Надіслати без стиснення", "Send without compression") } else { l!("Надіслати файли", "Send files") };
        std::thread::spawn(move || {
            let paths = rfd::FileDialog::new().set_title(title).pick_files().unwrap_or_default();
            if !paths.is_empty() {
                let _ = tx.send((peer, paths, as_file));
            }
            ctx.request_repaint();
        });
    }

    /// Installed stickers for the emoji typed alone in the field (Settings → "Suggest stickers by emoji").
    fn suggested_stickers(&mut self) -> Vec<(i64, String)> {
        // Variation selectors differ between keyboards and sticker sets.
        let plain = |s: &str| s.chars().filter(|c| *c != '\u{fe0f}').collect::<String>();
        let typed = plain(self.draft.trim());
        if !self.settings.suggest_stickers || matches!(self.compose, Compose::Edit(_)) || typed.is_empty() || typed.chars().count() > 4 || typed.chars().any(|c| c.is_alphanumeric() || c.is_whitespace()) {
            return Vec::new();
        }
        self.request_stickers();
        let mut seen = HashSet::new();
        self.stickers.sets.iter().flat_map(|s| &s.stickers).filter(|(id, e)| plain(e) == typed && seen.insert(*id)).take(SUGGEST_MAX).cloned().collect()
    }

    /// A row of stickers above the field for the typed emoji; a click sends one instead of the text.
    pub(super) fn sticker_suggest_view(&mut self, ui: &mut Ui, peer: PeerId, rect: Rect) {
        let ids = self.suggested_stickers();
        if ids.is_empty() {
            return;
        }
        self.want_sticker_thumbs(ids.iter().map(|(id, _)| *id));
        let cell = 64.0;
        let w = (ids.len() as f32 * cell + 16.0).min(rect.width());
        let panel = Rect::from_min_size(pos2(rect.left(), rect.bottom() - cell - 16.0), vec2(w, cell + 16.0));
        glass::glass(ui.painter(), panel, Glass::tinted(22.0, glass::chrome(), 160).frosted(1.0).with_shadow());
        ui.interact(panel, ui.scope_id().with("sticker-suggest-bg"), Sense::CLICK);
        let mut send = None;
        for (k, (id, emoji)) in ids.iter().enumerate() {
            let r = Rect::from_min_size(pos2(panel.left() + 8.0 + k as f32 * cell, panel.top() + 8.0), vec2(cell, cell));
            if r.right() > panel.right() {
                break;
            }
            let resp = ui.interact(r, ui.scope_id().with(("sticker-suggest", *id)), Sense::click());
            let hover = ui.ctx().animate_bool(resp.id, resp.hovered());
            if hover > 0.0 {
                ui.painter().rect_filled(r, 14.0, glass::veil((hover * 22.0) as u8));
            }
            match self.textures.get(&ImgKey::Sticker(*id)) {
                Some(t) => glass::image_contain(ui.painter(), r.shrink(6.0 - hover * 2.0), t),
                None => {
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, emoji, FontId::proportional(cell * 0.45), ink());
                }
            }
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                send = Some(*id);
            }
        }
        if let Some(doc) = send {
            self.draft.clear();
            let reply_to = self.take_reply();
            self.send(Cmd::SendSticker { peer, doc, reply_to, send_as: self.send_as_for(peer) });
        }
    }

    /// `@bot query` in the input field triggers an inline query after a pause in typing.
    pub(super) fn update_inline(&mut self, peer: PeerId, now: f64, changed: bool) {
        if changed {
            self.inline_edited_at = now;
        }
        let parsed = self.draft.strip_prefix('@').and_then(|rest| {
            let (bot, query) = rest.split_once(' ')?;
            let ok = bot.len() >= 3 && bot.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
            ok.then(|| (bot.to_owned(), query.to_owned()))
        });
        let Some((bot, query)) = parsed else {
            self.inline = None;
            return;
        };
        let i = self.inline.get_or_insert_with(|| Inline {
            bot: String::new(),
            query: String::new(),
            requested: None,
            results: Vec::new(),
            query_id: 0,
            results_for: None,
        });
        (i.bot, i.query) = (bot.clone(), query.clone());
        let key = Some((bot.clone(), query.clone()));
        if i.requested != key && now - self.inline_edited_at > SEARCH_DELAY {
            i.requested = key;
            self.send(Cmd::InlineQuery { peer, bot, query });
        }
    }

    pub(super) fn inline_view(&mut self, ui: &mut Ui, peer: PeerId, rect: Rect) {
        let Some(i) = &self.inline else { return };
        let rows = (i.results.len().max(1) as f32 * 58.0 + 20.0).min(rect.height());
        let rect = Rect::from_min_max(pos2(rect.left(), rect.bottom() - rows), rect.max);
        glass::glass(ui.painter(), rect, Glass::tinted(22.0, glass::chrome(), 160).frosted(1.0).with_shadow());
        ui.interact(rect, ui.scope_id().with("inline-bg"), Sense::CLICK);
        if i.results.is_empty() {
            let text = lf!("@{} нічого не знайшов", "@{} found nothing", i.bot);
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, FontId::proportional(14.0), ink_dim());
            return;
        }
        let inner = rect.shrink2(vec2(8.0, 10.0));
        let mut chosen = None;
        let mut child = ui.new_child(UiBuilder::new().max_rect(inner));
        child.set_clip_rect(inner);
        egui::ScrollArea::vertical().id_salt("inline-results").auto_shrink(false).show(&mut child, |ui| {
            for r in &i.results {
                let w = ui.available_width();
                let (row, resp) = ui.allocate_exact_size(vec2(w, 56.0), Sense::click());
                let hover = ui.ctx().animate_bool(resp.id, resp.hovered());
                if hover > 0.0 {
                    ui.painter().rect_filled(row, 14.0, glass::veil((hover * 16.0) as u8));
                }
                let kind = match r.kind.as_str() {
                    "photo" => Icon::Camera,
                    "article" => Icon::File,
                    "location" | "venue" => Icon::Location,
                    _ => Icon::Attach,
                };
                let badge = Rect::from_center_size(pos2(row.left() + 26.0, row.center().y), vec2(38.0, 38.0));
                glass::glass(ui.painter(), badge, Glass::tinted(19.0, ACCENT, 150));
                icons::draw(ui.painter(), Rect::from_center_size(badge.center(), vec2(18.0, 18.0)), kind, ink());
                let title = if r.title.is_empty() { r.kind.clone() } else { r.title.clone() };
                ui.painter().galley(pos2(row.left() + 56.0, row.top() + 9.0), elided(ui, &title, 14.5, ink(), w - 66.0), ink());
                ui.painter().galley(pos2(row.left() + 56.0, row.top() + 30.0), elided(ui, &r.description, 13.0, ink_dim(), w - 66.0), ink_dim());
                if resp.clicked() {
                    chosen = Some(r.id.clone());
                }
            }
        });
        if let Some(result) = chosen
            && let Some(i) = self.inline.take()
        {
            let reply_to = self.take_reply();
            self.send(Cmd::SendInline { peer, query_id: i.query_id, result, reply_to, send_as: self.send_as_for(peer) });
            self.draft.clear();
            self.compose = Compose::New;
        }
    }

    /// Ctrl+V with an image or copied files sends them instead of pasting text.
    pub(super) fn paste_files(&mut self, ui: &mut Ui, peer: PeerId) {
        let pasted = ui.input(|i| {
            i.events.iter().any(|e| matches!(e, egui::Event::Paste(_)))
                || (i.modifiers.command && i.key_pressed(Key::V))
        });
        if !pasted {
            return;
        }
        let Ok(mut clip) = arboard::Clipboard::new() else { return };
        let files: Vec<PathBuf> = match clip.get().file_list() {
            Ok(list) if !list.is_empty() => list,
            _ => match clip.get_image() {
                Ok(img) => save_clipboard_image(&img).into_iter().collect(),
                Err(_) => return,
            },
        };
        if files.is_empty() {
            return;
        }
        ui.ctx().input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Paste(_))));
        self.send_files(peer, files, false);
    }

    /// Highlight while dragging files into the window.
    pub(super) fn drop_overlay(&mut self, ui: &mut Ui) {
        let (hovering, dropped) = ui.input(|i| (!i.raw.hovered_files.is_empty(), i.raw.dropped_files.clone()));
        let Some(peer) = self.selected else { return };
        if hovering {
            let r = ui.max_rect().shrink(40.0);
            glass::glass(ui.painter(), r, Glass::tinted(36.0, ACCENT, 90).frosted(0.9).with_shadow());
            ui.painter().text(r.center(), Align2::CENTER_CENTER, l!("Відпустіть, щоб надіслати", "Drop to send"), FontId::proportional(24.0), ink());
        }
        let paths: Vec<PathBuf> = dropped.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect();
        self.send_files(peer, paths, false);
    }

    /// Strip above the input field: "Reply …" or "Editing".
    pub(super) fn compose_bar(&mut self, ui: &mut Ui, peer: PeerId, rect: Rect) {
        let quoted = match self.compose {
            Compose::Reply(id) => self.reply_quote(peer, id),
            _ => None,
        };
        let (icon, title, id) = match self.compose {
            Compose::Reply(id) if quoted.is_some() => (Icon::Reply, l!("Відповідь із цитатою", "Reply with quote"), id),
            Compose::Reply(id) => (Icon::Reply, l!("Відповідь", "Reply"), id),
            Compose::ReplyEphemeral(id) => (Icon::EyeOff, l!("Відповідь на ефемерне", "Reply to ephemeral"), id),
            Compose::Edit(id) => (Icon::Pencil, l!("Редагування", "Editing"), id),
            Compose::New => return self.elsewhere_bar(ui, peer, rect),
        };
        glass::glass(ui.painter(), rect, Glass::tinted(rect.height() / 2.0, glass::chrome(), 130).with_shadow().frosted(0.96));
        let p = ui.painter().clone();
        icons::draw(&p, Rect::from_center_size(pos2(rect.left() + 20.0, rect.center().y), vec2(18.0, 18.0)), icon, ACCENT);
        p.rect_filled(Rect::from_min_size(pos2(rect.left() + 36.0, rect.top() + 8.0), vec2(3.0, rect.height() - 16.0)), 2.0, ACCENT);
        let (who, what) = match self.compose {
            Compose::ReplyEphemeral(id) => match self.find_ephemeral(peer, id) {
                Some(m) if !m.from.is_empty() => (format!("{title}: {}", m.from), m.snippet()),
                Some(m) => (title.to_owned(), m.snippet()),
                None => (title.to_owned(), l!("Видно лише вам", "Only you can see this").to_owned()),
            },
            _ => match self.find(peer, id) {
                Some(m) => (if matches!(self.compose, Compose::Edit(_)) { title.to_owned() } else { format!("{title}: {}", author(m, &self.me)) }, quoted.clone().unwrap_or_else(|| quote(m))),
                None => (title.to_owned(), String::new()),
            },
        };
        let close = Rect::from_center_size(pos2(rect.right() - 22.0, rect.center().y), vec2(28.0, 28.0));
        // Editing a photo or file: a button to replace it, and the new file's name under the title.
        let replaced = self.editing_media().is_some().then(|| self.replace_button(ui, Rect::from_center_size(pos2(close.left() - 22.0, rect.center().y), vec2(34.0, 34.0)))).flatten();
        let what = replaced.unwrap_or(what);
        self.edit_photo_button(ui, Rect::from_center_size(pos2(close.left() - 60.0, rect.center().y), vec2(34.0, 34.0)));
        let w = rect.width() - if self.editing_media().is_some_and(|m| m.photo) { 140.0 } else { 100.0 };
        let g1 = elided(ui, &who, 12.5, ACCENT, w);
        let g2 = elided(ui, &what, 13.0, ink_dim(), w);
        p.galley(pos2(rect.left() + 46.0, rect.top() + 5.0), g1, ACCENT);
        p.galley(pos2(rect.left() + 46.0, rect.top() + 21.0), g2, ink_dim());
        // As in Telegram Desktop, a click on a reply opens the message to quote a part of it.
        if let Compose::Reply(id) = self.compose {
            let body = Rect::from_min_max(rect.min, pos2(close.left() - 4.0, rect.bottom()));
            let resp = ui.interact(body, ui.scope_id().with("compose-quote"), Sense::click());
            if resp.on_hover_text(l!("Натисніть, щоб процитувати частину", "Click to quote a part")).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.open_quote(peer, peer, id);
            }
        }
        if glass::icon_button(ui, close, "compose-close", Icon::Close, false, true).clicked() {
            self.cancel_compose();
        }
    }

    pub(super) fn cancel_compose(&mut self) {
        if matches!(self.compose, Compose::Edit(_)) {
            self.draft = std::mem::take(&mut self.edit_stash);
        }
        self.clear_replacement();
        self.compose = Compose::New;
        self.quoting.clear();
    }
}

impl App {
    /// Inline bot results and upload progress for the field.
    pub(super) fn composer_event(&mut self, ev: Ev) {
        match ev {
            Ev::UploadProgress { id, done, total } => {
                if let Some(u) = self.uploads.iter_mut().find(|u| u.id == id) {
                    (u.done, u.total) = (done, total);
                }
                self.story_post.progress(id, done, total);
            }
            Ev::UploadDone(id) => self.uploads.retain(|u| u.id != id),
            Ev::InlineResults { peer, bot, query, query_id, results } => {
                if self.selected == Some(peer)
                    && let Some(i) = &mut self.inline
                    && i.bot == bot
                    && i.query == query
                {
                    i.results = results;
                    i.query_id = query_id;
                    i.results_for = Some((bot, query));
                }
            }
            _ => {}
        }
    }
}
