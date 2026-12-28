//! Demo account export and history import: writes real HTML/JSON for every selected section
//! (including left channels, archived stories, profile photos, and misc data) with checkpoint
//! resume support, and answers the history import flow synchronously.

use crate::app::App;
use crate::backend::{self, ChatKind, Cmd, Ev, ImportParsed, TakeoutEv, TakeoutOptions, TakeoutProgress, TakeoutState};
use crate::export::{self, Entry};
use crate::i18n::{l, lf, lp};

pub fn handle(app: &mut App, cmd: Cmd) {
    match cmd {
        Cmd::StartTakeout(o) => {
            let ev = match write(app, &o) {
                Ok((dir, progress)) => TakeoutEv::Done { dir, progress },
                Err(e) => TakeoutEv::Failed(e),
            };
            app.push_event(Ev::Takeout(ev));
        }
        Cmd::CancelTakeout => app.push_event(Ev::Takeout(TakeoutEv::Cancelled)),
        Cmd::CheckHistoryImport(file) => {
            let res = backend::history_import::read_import_head(&file).map(|head| {
                let lower = head.to_lowercase();
                let group = lower.contains("group") || lower.contains("participants");
                let title = file.file_stem().map(|s| s.to_string_lossy().into_owned()).filter(|s| !s.is_empty());
                ImportParsed { pm: !group, group, title, file }
            });
            app.push_event(Ev::HistoryImportChecked(res));
        }
        Cmd::CheckHistoryImportPeer(peer) => {
            let title = app
                .demo_history()
                .find(|(p, _, _)| *p == peer)
                .map(|(_, (t, _), _)| t.to_owned())
                .unwrap_or_else(|| l!("Чат", "Chat").to_owned());
            let confirm = lf!(
                "Повідомлення з файлу будуть імпортовані в «{title}» та позначені як імпортовані.",
                "Messages from the file will be imported into \"{title}\" and marked as imported."
            );
            app.push_event(Ev::HistoryImportPeerChecked { peer, result: Ok(confirm) });
        }
        Cmd::StartHistoryImport { .. } => app.push_event(Ev::HistoryImportDone(Ok(()))),
        _ => {}
    }
}

fn wanted(o: &TakeoutOptions, kind: ChatKind) -> bool {
    match kind {
        ChatKind::User | ChatKind::Saved => o.personal,
        ChatKind::Bot => o.bots,
        ChatKind::Group => o.private_groups || o.public_groups,
        ChatKind::Channel => o.private_channels || o.public_channels,
    }
}

fn write(app: &mut App, o: &TakeoutOptions) -> Result<(std::path::PathBuf, TakeoutProgress), String> {
    let (dir, mut state) = if let Some(resume) = &o.resume_dir {
        (resume.clone(), backend::load_takeout_state(resume)?)
    } else {
        let dir = crate::platform::temp_file("Telegram Desktop Export");
        (dir, TakeoutState { options: o.clone(), ..Default::default() })
    };
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    backend::make_private(&dir);
    let opts = if o.resume_dir.is_some() { state.options.clone() } else { o.clone() };
    if opts.info && !state.has_section("account") {
        let row = vec![(l!("Ім'я", "First name"), "Demo".to_owned()), (l!("Ім'я користувача", "Username"), "@glassgram_demo".to_owned())];
        export::write_table(&dir, "personal_information", l!("Інформація про акаунт", "Personal information"), &[row], opts.format)?;
        state.index.push((l!("Інформація про акаунт", "Personal information").to_owned(), "personal_information".to_owned(), String::new()));
        state.mark_section("account");
        backend::save_takeout_state(&dir, &state)?;
    }
    if opts.any_chats() && !state.has_section("chats") {
        write_chats(app, &dir, &opts, &mut state)?;
        state.mark_section("chats");
        backend::save_takeout_state(&dir, &state)?;
    }
    if opts.left_channels && !state.has_section("left_channels") {
        let rel = "left_channels/channel_9001";
        std::fs::create_dir_all(dir.join(rel)).map_err(|e| e.to_string())?;
        let entries = [Entry {
            id: 1,
            date: export::date(1_700_000_000),
            from: "Old News".to_owned(),
            text: "Archived announcement from a left channel.".to_owned(),
            reply_to: None,
            file: None,
            media: None,
        }];
        export::write_chat(&dir.join(rel), "Old News", &entries, opts.format)?;
        let page = if opts.format.html() { "messages" } else { "result" };
        state.index.push(("Old News".to_owned(), format!("{rel}/{page}"), lp!(1, ["{n} повідомлення", "{n} повідомлення", "{n} повідомлень"], ["{n} message", "{n} messages"])));
        state.mark_section("left_channels");
        backend::save_takeout_state(&dir, &state)?;
    }
    if opts.stories && !state.has_section("stories") {
        let items = [Entry {
            id: 1,
            date: export::date(1_700_100_000),
            from: "Demo".to_owned(),
            text: "Morning coffee in Kyiv".to_owned(),
            reply_to: None,
            file: None,
            media: Some(l!("Фото", "Photo")),
        }];
        let title = l!("Архів історій", "Archived stories");
        export::write_media_list(&dir, "stories", title, &items, opts.format)?;
        state.index.push((title.to_owned(), "stories".to_owned(), lp!(1, ["{n} історія", "{n} історії", "{n} історій"], ["{n} story", "{n} stories"])));
        state.mark_section("stories");
        backend::save_takeout_state(&dir, &state)?;
    }
    if opts.profile_photos && !state.has_section("profile_photos") {
        let items = [Entry {
            id: 1,
            date: export::date(1_700_200_000),
            from: "Demo".to_owned(),
            text: String::new(),
            reply_to: None,
            file: None,
            media: Some(l!("Фото", "Photo")),
        }];
        let title = l!("Фото профілю", "Profile photos");
        export::write_media_list(&dir, "profile_pictures", title, &items, opts.format)?;
        state.index.push((title.to_owned(), "profile_pictures".to_owned(), lp!(1, ["{n} фото", "{n} фото", "{n} фото"], ["{n} photo", "{n} photos"])));
        state.mark_section("profile_photos");
        backend::save_takeout_state(&dir, &state)?;
    }
    if opts.misc && !state.has_section("misc") {
        let stickers = [vec![(l!("Назва", "Title"), "Glassgram Pack".to_owned()), (l!("Коротке ім'я", "Short name"), "glassgram_demo".to_owned()), (l!("Кількість", "Count"), "12".to_owned())]];
        let gifs = [vec![(l!("Файл", "File"), "cat_typing.mp4".to_owned()), (l!("Тип", "Type"), "video/mp4".to_owned()), (l!("Розмір", "Size"), "240 KB".to_owned()), (l!("Дата", "Date"), export::date(1_700_300_000))]];
        let drafts = [vec![(l!("Чат", "Chat"), "Olena Koval".to_owned()), (l!("Дата", "Date"), export::date(1_700_400_000)), (l!("Текст", "Text"), "See you at 6".to_owned())]];
        let title = l!("Інші дані", "Miscellaneous data");
        export::write_sections(
            &dir,
            "misc",
            title,
            &[
                ("sticker_sets", l!("Набори стікерів", "Sticker sets"), &stickers),
                ("saved_gifs", l!("Збережені GIF", "Saved GIFs"), &gifs),
                ("drafts", l!("Чернетки", "Drafts"), &drafts),
            ],
            opts.format,
        )?;
        let note = lf!("Стікери: {}, GIF: {}, чернетки: {}", "Stickers: {}, GIFs: {}, drafts: {}", 1, 1, 1);
        state.index.push((title.to_owned(), "misc".to_owned(), note));
        state.mark_section("misc");
        backend::save_takeout_state(&dir, &state)?;
    }
    export::write_index(&dir, l!("Експортовані дані", "Exported Data"), &state.index, opts.format)?;
    backend::remove_takeout_state(&dir);
    Ok((dir, state.progress))
}

fn write_chats(app: &mut App, dir: &std::path::Path, o: &TakeoutOptions, state: &mut TakeoutState) -> Result<(), String> {
    let chats: Vec<(String, String, Vec<Entry>)> = app
        .demo_history()
        .filter(|(_, (_, kind), _)| wanted(o, *kind))
        .map(|(peer, (title, _), msgs)| {
            let entries = msgs
                .iter()
                .map(|m| Entry {
                    id: m.id,
                    date: export::date(m.ts),
                    from: if m.out { "Demo".to_owned() } else { m.sender.clone() },
                    text: m.text.clone(),
                    reply_to: m.reply_to,
                    file: None,
                    media: (m.photo || m.media.is_some()).then_some(l!("Вкладення", "Attachment")),
                })
                .collect();
            (format!("chat:{}", peer.bot_api_dialog_id_unchecked()), title.to_owned(), entries)
        })
        .collect();
    state.progress.chats_total = chats.len();
    state.progress.chats_done = chats.iter().filter(|(k, _, _)| state.has_chat(k)).count();
    for (idx, (key, title, entries)) in chats.iter().enumerate() {
        if state.has_chat(key) {
            continue;
        }
        let rel = format!("chats/chat_{:03}", idx + 1);
        std::fs::create_dir_all(dir.join(&rel)).map_err(|e| e.to_string())?;
        export::write_chat(&dir.join(&rel), title, entries, o.format)?;
        state.progress.messages += entries.len();
        state.progress.chats_done += 1;
        state.progress.step = title.clone();
        state.mark_chat(key);
        backend::save_takeout_state(dir, state)?;
        app.push_event(Ev::Takeout(TakeoutEv::Progress(state.progress.clone())));
        let page = if o.format.html() { "messages" } else { "result" };
        state.index.push((title.clone(), format!("{rel}/{page}"), lp!(entries.len(), ["{n} повідомлення", "{n} повідомлення", "{n} повідомлень"], ["{n} message", "{n} messages"])));
    }
    Ok(())
}
