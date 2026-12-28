//! Connected business chatbots: list with disconnect, and per-bot editor for all 14 rights
//! flags and included/excluded recipient chats.

use super::*;
use crate::backend::{BotRecipients, BotRights};

/// Draft of one connected bot's rights and recipients while its page is open.
#[derive(Clone, PartialEq)]
pub(in crate::app) struct BotEdit {
    pub(super) id: PeerId,
    pub(super) rights: BotRights,
    pub(super) recipients: BotRecipients,
}

fn bot_recipients_ok(r: &BotRecipients) -> bool {
    r.exclude_selected || r.existing || r.new || r.contacts || r.non_contacts || !r.users.is_empty()
}

impl App {
    pub(in crate::app) fn bots_page(&mut self, ui: &mut Ui) {
        hint(ui, l!(
            "Додайте бота, який читатиме ваші особисті чати й відповідатиме від вашого імені. Він не матиме доступу до контактів.",
            "Add a bot to your account to help you automatically process and respond to the messages you receive. It won't reach your contacts."
        ));
        ui.add_space(8.0);
        let mut cmd = None;
        let mut open = None;
        let b = &mut self.business;
        ui.horizontal(|ui| {
            let r = ui.allocate_exact_size(vec2(ui.available_width() - 96.0, 36.0), Sense::hover()).0;
            glass::text_field(ui, r, &mut b.new_name, l!("Ім'я бота, @bot", "Bot username, @bot"), false);
            let name = b.new_name.trim().trim_start_matches('@').to_owned();
            let r = ui.allocate_exact_size(vec2(88.0, 36.0), Sense::hover()).0;
            if glass::button(ui, r, "bot-add", l!("Додати", "Add"), true, name.len() >= 5).clicked() {
                cmd = Some(BusinessCmd::ConnectBot(name));
                b.new_name.clear();
            }
        });
        ui.add_space(8.0);
        match &b.bots {
            None => {
                ui.add(egui::Spinner::new().color(ink_dim()));
            }
            Some(list) if list.is_empty() => hint(ui, l!("Жодного бота не підключено.", "No bots connected.")),
            Some(list) => {
                section_title(ui, l!("Підключені боти", "Connected bots"));
                for bot in list {
                    let avatar = self.textures.get(&ImgKey::Avatar(bot.id));
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), Sense::hover());
                    let key = format!("bot-{}", bot.id.bot_api_dialog_id_unchecked());
                    let armed = b.armed.as_deref() == Some(key.as_str());
                    let button = Rect::from_min_size(pos2(r.right() - 110.0, r.center().y - 16.0), vec2(106.0, 32.0));
                    let row = Rect::from_min_max(r.min, pos2(button.left() - 6.0, r.bottom()));
                    let resp = ui.interact(row, ui.scope_id().with(("bot-open", &key)), Sense::click());
                    a11y::button(&resp, &bot.name);
                    let p = ui.painter();
                    if resp.hovered() {
                        p.rect_filled(r, 14.0, glass::veil(16));
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    glass::avatar(p, pos2(r.left() + 24.0, r.center().y), 18.0, &bot.name, bot.id.bot_api_dialog_id_unchecked(), Some(Icon::Bot), avatar);
                    p.galley(pos2(r.left() + 52.0, r.top() + 8.0), elided(ui, &bot.name, 14.5, ink(), row.width() - 78.0), ink());
                    let rights = if bot.rights.reply { l!("Може відповідати", "Can reply") } else { l!("Лише читає", "Reads only") };
                    let sub = if bot.username.is_empty() { rights.to_owned() } else { format!("@{} · {rights}", bot.username) };
                    p.galley(pos2(r.left() + 52.0, r.top() + 30.0), elided(ui, &sub, 12.5, ink_dim(), row.width() - 78.0), ink_dim());
                    icons::draw(p, Rect::from_center_size(pos2(row.right() - 10.0, r.center().y), vec2(16.0, 16.0)), Icon::ChevronRight, ink_dim());
                    if resp.clicked() {
                        open = Some(bot.id);
                    }
                    let label = if armed { l!("Точно?", "Sure?") } else { l!("Відключити", "Remove") };
                    if glass::tone_button(ui, button, ("bot-remove", &key), label, glass::danger()).clicked() {
                        if armed {
                            cmd = Some(BusinessCmd::DisconnectBot(bot.id));
                            b.armed = None;
                        } else {
                            b.armed = Some(key);
                        }
                    }
                }
            }
        }
        if let Some(id) = open {
            self.open_business_page(Page::Bot(id));
        }
        if let Some(cmd) = cmd {
            self.send(Cmd::Business(cmd));
        }
    }

    pub(in crate::app) fn bot_page(&mut self, ui: &mut Ui, id: PeerId) {
        let Some(saved) = self.business.bots.iter().flatten().find(|x| x.id == id).cloned() else {
            hint(ui, l!("Бота не знайдено.", "Bot not found."));
            return;
        };
        let avatar = self.textures.get(&ImgKey::Avatar(saved.id));
        let (hdr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::hover());
        glass::avatar(ui.painter(), pos2(hdr.left() + 26.0, hdr.center().y), 22.0, &saved.name, saved.id.bot_api_dialog_id_unchecked(), Some(Icon::Bot), avatar);
        ui.painter().galley(pos2(hdr.left() + 58.0, hdr.top() + 9.0), elided(ui, &saved.name, 16.0, ink(), hdr.width() - 68.0), ink());
        if !saved.username.is_empty() {
            let sub = format!("@{}", saved.username);
            ui.painter().galley(pos2(hdr.left() + 58.0, hdr.top() + 31.0), elided(ui, &sub, 12.5, ink_dim(), hdr.width() - 68.0), ink_dim());
        }

        let chats = &self.chats;
        let textures = &self.textures;
        let b = &mut self.business;
        let edit = b.bot_edit.get_or_insert_with(|| BotEdit { id, rights: saved.rights, recipients: saved.recipients.clone() });
        if edit.id != id {
            *edit = BotEdit { id, rights: saved.rights, recipients: saved.recipients.clone() };
        }
        rights_section(ui, &mut edit.rights);
        ui.add_space(6.0);
        bot_recipients_section(ui, &mut edit.recipients, chats, textures, &mut b.picker, &mut b.exclude_picker);
        ui.add_space(10.0);

        let changed = edit.rights != saved.rights || edit.recipients != saved.recipients;
        let valid = bot_recipients_ok(&edit.recipients);
        let mut cmd = None;
        let mut removed = false;
        if wide_button(ui, "bot-save", l!("Зберегти", "Save"), true, changed && valid) {
            cmd = Some(BusinessCmd::UpdateBot { bot: id, rights: edit.rights, recipients: edit.recipients.clone() });
        }
        ui.add_space(6.0);
        let key = format!("bot-page-{}", id.bot_api_dialog_id_unchecked());
        let armed = b.armed.as_deref() == Some(key.as_str());
        let label = if armed { l!("Точно відключити бота?", "Disconnect this bot?") } else { l!("Відключити бота", "Disconnect Bot") };
        if info::danger_row(ui, label).clicked() {
            if armed {
                cmd = Some(BusinessCmd::DisconnectBot(id));
                b.armed = None;
                removed = true;
            } else {
                b.armed = Some(key);
            }
        }
        if let Some(cmd) = cmd {
            self.send(Cmd::Business(cmd));
        }
        if removed {
            self.business_back();
        }
    }
}

fn rights_section(ui: &mut Ui, r: &mut BotRights) {
    let mut group = |title: &str, items: Vec<(&str, &mut bool)>| {
        section_title(ui, title);
        for (label, on) in items {
            if toggle_row(ui, label, *on, true) {
                *on = !*on;
            }
        }
    };
    group(
        l!("Повідомлення", "Messages"),
        vec![
            (l!("Читати повідомлення", "Read messages"), &mut r.read_messages),
            (l!("Відповідати на повідомлення", "Reply to messages"), &mut r.reply),
            (l!("Видаляти надіслані повідомлення", "Delete sent messages"), &mut r.delete_sent_messages),
            (l!("Видаляти отримані повідомлення", "Delete received messages"), &mut r.delete_received_messages),
        ],
    );
    group(
        l!("Профіль", "Profile"),
        vec![
            (l!("Змінювати ім'я", "Edit name"), &mut r.edit_name),
            (l!("Змінювати біо", "Edit bio"), &mut r.edit_bio),
            (l!("Змінювати фото профілю", "Edit profile photo"), &mut r.edit_profile_photo),
            (l!("Змінювати ім'я користувача", "Edit username"), &mut r.edit_username),
        ],
    );
    group(
        l!("Подарунки та зірки", "Gifts and Stars"),
        vec![
            (l!("Переглядати подарунки", "View gifts"), &mut r.view_gifts),
            (l!("Продавати подарунки", "Sell gifts"), &mut r.sell_gifts),
            (l!("Змінювати налаштування подарунків", "Change gift settings"), &mut r.change_gift_settings),
            (l!("Передавати й покращувати подарунки", "Transfer and upgrade gifts"), &mut r.transfer_and_upgrade_gifts),
            (l!("Переказувати зірки", "Transfer Stars"), &mut r.transfer_stars),
        ],
    );
    group(l!("Історії", "Stories"), vec![(l!("Керувати історіями", "Manage stories"), &mut r.manage_stories)]);
}

fn bot_recipients_section(
    ui: &mut Ui,
    r: &mut BotRecipients,
    chats: &[ChatInfo],
    textures: &textures::Textures,
    include_picker: &mut (bool, String),
    exclude_picker: &mut (bool, String),
) {
    section_title(ui, l!("Отримувачі", "Recipients"));
    let mut all = r.exclude_selected;
    settings_pages::choice(ui, "bot-recipients", &mut all, &[(true, l!("Усі особисті чати, крім…", "All 1-to-1 Chats Except…")), (false, l!("Лише вибрані чати…", "Only Selected Chats…"))], 200.0);
    r.exclude_selected = all;
    section_title(ui, if all { l!("Виключені типи чатів", "Excluded chat types") } else { l!("Включені типи чатів", "Included chat types") });
    let types: [(&str, &mut bool); 4] = [
        (l!("Наявні чати", "Existing Chats"), &mut r.existing),
        (l!("Нові чати", "New Chats"), &mut r.new),
        (l!("Контакти", "Contacts"), &mut r.contacts),
        (l!("Не контакти", "Non-Contacts"), &mut r.non_contacts),
    ];
    for (label, on) in types {
        if toggle_row(ui, label, *on, true) {
            *on = !*on;
        }
    }
    section_title(ui, l!("Включені чати", "Included chats"));
    let excluded_ids: Vec<PeerId> = r.exclude_users.iter().map(|(id, _)| *id).collect();
    messages::user_pills_and_picker(ui, "bot-inc", &mut r.users, &excluded_ids, chats, textures, include_picker);
    section_title(ui, l!("Виключені чати", "Excluded chats"));
    let included_ids: Vec<PeerId> = r.users.iter().map(|(id, _)| *id).collect();
    messages::user_pills_and_picker(ui, "bot-exc", &mut r.exclude_users, &included_ids, chats, textures, exclude_picker);
}
