//! Settings structured as in Telegram Desktop: a main page with the own profile and a list of
//! sections, each section is a page with a back button.

use std::path::PathBuf;

use super::*;
use crate::backend::{Profile, UsernameState};

/// Bio limit without Premium.
const BIO_MAX: usize = 70;
const NAME_MAX: usize = 64;

/// Fields of the "My account" page; filled from `App::profile` when the page opens.
pub(super) struct ProfileEdit {
    first: String,
    last: String,
    bio: String,
    username: String,
    edited_at: f64,
    /// Username already sent to `account.checkUsername`.
    requested: String,
    /// The answer and for which name.
    checked: Option<(String, UsernameState)>,
}

impl ProfileEdit {
    fn from(p: &Profile) -> Self {
        Self {
            first: p.first.clone(),
            last: p.last.clone(),
            bio: p.bio.clone(),
            username: p.username.clone(),
            edited_at: 0.0,
            requested: String::new(),
            checked: None,
        }
    }
}

/// Collectible usernames besides the editable one: shown in the profile or not, and their order.
fn usernames_section(ui: &mut Ui, list: &[(String, bool)]) -> Option<Cmd> {
    if list.is_empty() {
        return None;
    }
    section_title(ui, l!("Інші імена користувача", "Other usernames"));
    let mut cmd = None;
    let names: Vec<String> = list.iter().map(|(n, _)| n.clone()).collect();
    for (k, (name, active)) in list.iter().enumerate() {
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
        let color = if *active { ink() } else { ink_dim() };
        ui.painter().text(pos2(row.left() + 4.0, row.center().y), Align2::LEFT_CENTER, format!("@{name}"), FontId::proportional(14.5), color);
        let side = 32.0;
        let down = Rect::from_center_size(pos2(row.right() - side / 2.0, row.center().y), vec2(side, side));
        let up = down.translate(vec2(-side - 4.0, 0.0));
        let shown = Rect::from_min_max(pos2(up.left() - 120.0, up.top()), pos2(up.left() - 6.0, up.bottom()));
        let label = if *active { l!("У профілі", "In profile") } else { l!("Приховане", "Hidden") };
        let tip = if *active { l!("Натисніть, щоб приховати", "Click to hide") } else { l!("Натисніть, щоб показати в профілі", "Click to show in your profile") };
        let resp = glass::button(ui, shown, ("username-active", name), label, *active, true);
        if a11y::toggled(resp, *active, &lf!("@{name} у профілі", "@{name} in profile")).on_hover_text(tip).clicked() {
            cmd = Some(Cmd::ToggleUsername { name: name.clone(), active: !*active });
        }
        let moved = |to: usize| {
            let mut order = names.clone();
            order.swap(k, to);
            Some(Cmd::ReorderUsernames(order))
        };
        if k > 0 && a11y::named(glass::icon_button(ui, up, ("username-up", name), Icon::ChevronUp, false, true), &lf!("Вище: @{name}", "Move up: @{name}")).on_hover_text(l!("Вище", "Move up")).clicked() {
            cmd = moved(k - 1);
        }
        if k + 1 < list.len() && a11y::named(glass::icon_button(ui, down, ("username-down", name), Icon::ChevronDown, false, true), &lf!("Нижче: @{name}", "Move down: @{name}")).on_hover_text(l!("Нижче", "Move down")).clicked() {
            cmd = moved(k + 1);
        }
    }
    hint(ui, l!("Колекційні імена з Fragment. Показані імена видно у вашому профілі в цьому порядку.", "Collectible usernames from Fragment. Shown ones appear in your profile in this order."));
    cmd
}

/// Local username rules (as on the server), so obvious mistakes don't need a request.
fn username_problem(name: &str) -> Option<&'static str> {
    if name.is_empty() {
        return None;
    }
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Some(l!("Лише латинські літери, цифри й підкреслення", "Only Latin letters, digits and underscores"));
    }
    if !name.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return Some(l!("Має починатися з літери", "Must start with a letter"));
    }
    if name.ends_with('_') {
        return Some(l!("Не може закінчуватися підкресленням", "Can't end with an underscore"));
    }
    match name.len() {
        0..5 => Some(l!("Щонайменше 5 символів", "At least 5 characters")),
        33.. => Some(l!("Не більше 32 символів", "At most 32 characters")),
        _ => None,
    }
}

impl SettingsTab {
    fn title(self) -> &'static str {
        match self {
            SettingsTab::Main => l!("Налаштування", "Settings"),
            SettingsTab::Account => l!("Мій акаунт", "My Account"),
            SettingsTab::Stories => l!("Мої історії", "My Stories"),
            SettingsTab::Notifications => l!("Сповіщення", "Notifications"),
            SettingsTab::Privacy => l!("Конфіденційність", "Privacy and Security"),
            SettingsTab::Chats => l!("Налаштування чатів", "Chat Settings"),
            SettingsTab::Folders => l!("Папки", "Folders"),
            SettingsTab::Advanced => l!("Додатково", "Advanced"),
            SettingsTab::Devices => l!("Пристрої", "Devices"),
            SettingsTab::Language => "Мова · Language",
            SettingsTab::Stars => l!("Мої зірки", "My Stars"),
            SettingsTab::Business => l!("Telegram Business", "Telegram Business"),
        }
    }

    fn icon(self) -> Icon {
        match self {
            SettingsTab::Main => Icon::Gear,
            SettingsTab::Account => Icon::User,
            SettingsTab::Stories => Icon::PlayCircle,
            SettingsTab::Notifications => Icon::Bell,
            SettingsTab::Privacy => Icon::Lock,
            SettingsTab::Chats => Icon::Chat,
            SettingsTab::Folders => Icon::Folder,
            SettingsTab::Advanced => Icon::Gear,
            SettingsTab::Devices => Icon::Laptop,
            SettingsTab::Language => Icon::Globe,
            SettingsTab::Stars => Icon::Star,
            SettingsTab::Business => Icon::Briefcase,
        }
    }
}

/// Section order on the main page, as in Telegram Desktop.
const SECTIONS: [SettingsTab; 11] = [
    SettingsTab::Account,
    SettingsTab::Stories,
    SettingsTab::Notifications,
    SettingsTab::Privacy,
    SettingsTab::Chats,
    SettingsTab::Folders,
    SettingsTab::Advanced,
    SettingsTab::Devices,
    SettingsTab::Language,
    SettingsTab::Stars,
    SettingsTab::Business,
];

/// Row of the section list: icon, title and a chevron.
/// A category's row, by a fixed id so focus can come back to it from its page.
fn nav_id(tab: SettingsTab) -> egui::Id {
    egui::Id::unique(("settings-nav", tab))
}

fn nav_row(ui: &mut Ui, tab: SettingsTab, value: &str) -> egui::Response {
    let r = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover()).0;
    let resp = ui.interact(r, nav_id(tab), Sense::click());
    // Screen readers: the category and what it shows on the right (language, devices, Stars).
    resp.widget_info(|| {
        let name = if value.is_empty() { tab.title().to_owned() } else { format!("{}, {value}", tab.title()) };
        egui::WidgetInfo::labeled(egui::Role::Button, true, name)
    });
    if resp.gained_focus() && glass::keyboard() {
        resp.scroll_to_me(None);
    }
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(r, 14.0, glass::veil(16));
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    icons::draw(p, Rect::from_center_size(pos2(r.left() + 22.0, r.center().y), vec2(22.0, 22.0)), tab.icon(), ink_dim());
    p.text(pos2(r.left() + 48.0, r.center().y), Align2::LEFT_CENTER, tab.title(), FontId::proportional(14.5), ink());
    icons::draw(p, Rect::from_center_size(pos2(r.right() - 14.0, r.center().y), vec2(16.0, 16.0)), Icon::ChevronRight, ink_dim());
    if !value.is_empty() {
        p.text(pos2(r.right() - 30.0, r.center().y), Align2::RIGHT_CENTER, value, FontId::proportional(13.0), ink_dim());
    }
    resp
}

/// Pick-one row of capsule buttons.
pub(super) fn choice<T: PartialEq + Copy>(ui: &mut Ui, id: &str, value: &mut T, options: &[(T, &str)], width: f32) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for (k, (v, label)) in options.iter().enumerate() {
            let (r, _) = ui.allocate_exact_size(vec2(width, 32.0), Sense::hover());
            let resp = glass::button(ui, r, (id, k), label, *value == *v, true);
            // Read out as one of a group, with the picked one marked.
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, *value == *v, *label));
            if resp.clicked() {
                *value = *v;
            }
        }
    });
}

/// "Delete my account" in red text: it only opens the two-step box.
fn delete_account_row(ui: &mut Ui) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(r, 14.0, glass::veil(16));
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    ui.painter().text(pos2(r.left() + 12.0, r.center().y), Align2::LEFT_CENTER, l!("Видалити мій акаунт", "Delete my account"), FontId::proportional(14.5), glass::danger());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, l!("Видалити мій акаунт", "Delete my account")));
    resp.clicked()
}

pub(super) fn hint(ui: &mut Ui, text: &str) {
    ui.label(egui::RichText::new(text).color(ink_dim()).size(12.5));
}

/// A `HH:MM` row with ⌄ / ⌃ steppers (30-minute steps, wrapping), for the Auto-Night schedule.
fn time_row(ui: &mut Ui, label: &str, minutes: &mut u16) {
    let (rect, _) = ui.allocate_exact_size(vec2(248.0, 38.0), Sense::hover());
    let down = Rect::from_min_size(pos2(rect.left() + 112.0, rect.center().y - 15.0), vec2(30.0, 30.0));
    let up = Rect::from_min_size(pos2(rect.left() + 206.0, rect.center().y - 15.0), vec2(30.0, 30.0));
    if glass::icon_button(ui, down, ("night-down", label), Icon::ChevronDown, false, true).on_hover_text(l!("Раніше", "Earlier")).clicked() {
        *minutes = (*minutes + 1440 - 30) % 1440;
    }
    if glass::icon_button(ui, up, ("night-up", label), Icon::ChevronUp, false, true).on_hover_text(l!("Пізніше", "Later")).clicked() {
        *minutes = (*minutes + 30) % 1440;
    }
    let p = ui.painter();
    p.text(pos2(rect.left() + 4.0, rect.center().y), Align2::LEFT_CENTER, label, FontId::proportional(13.5), ink());
    p.text(pos2(rect.left() + 161.0, rect.center().y), Align2::CENTER_CENTER, format!("{:02}:{:02}", *minutes / 60, *minutes % 60), FontId::proportional(15.0), ink());
}

fn field(ui: &mut Ui, text: &mut String, placeholder: &str) -> egui::Response {
    let r = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover()).0;
    glass::text_field(ui, r, text, placeholder, false)
}

impl App {
    /// Switches the settings page and asks the backend for what the page shows.
    pub(super) fn open_settings_page(&mut self, tab: SettingsTab) {
        self.settings_tab = tab;
        match tab {
            SettingsTab::Privacy => {
                self.send(Cmd::LoadPrivacy);
                self.send(Cmd::LoadBlocked);
                self.send(Cmd::LoadGlobalPrivacy);
                self.send(Cmd::LoadContentSettings);
                self.send(Cmd::LoadWebsites);
                self.send(Cmd::LoadDefaultTtl);
                self.send(Cmd::LoadAccountTtl);
                self.two_step.reset();
                self.send(Cmd::LoadPassword);
                self.login_security.reset();
                self.send(Cmd::LoadLoginSecurity);
            }
            SettingsTab::Devices => self.send(Cmd::LoadSessions),
            SettingsTab::Stars => self.open_stars(),
            SettingsTab::Business => self.open_business(),
            SettingsTab::Stories => match self.profile.id {
                Some(me) => self.open_profile_stories(me),
                // The page asks for the stories once the profile is here.
                None => self.send(Cmd::LoadProfile),
            },
            SettingsTab::Advanced => self.load_cache_usage(),
            SettingsTab::Folders => self.send(Cmd::LoadSuggestedFolders),
            SettingsTab::Language => self.open_language_page(),
            SettingsTab::Notifications => {
                self.load_notify_exceptions();
                self.load_sounds();
            }
            SettingsTab::Account => {
                self.profile_edit = Some(ProfileEdit::from(&self.profile));
                self.birthdays.edit = None;
                self.open_name_colors();
                self.send(Cmd::LoadProfile);
            }
            _ => {}
        }
    }

    pub(super) fn settings_page(&mut self, ui: &mut Ui, tab: SettingsTab) {
        match tab {
            SettingsTab::Main => self.settings_main(ui),
            SettingsTab::Account => self.account_page(ui),
            SettingsTab::Notifications => self.notifications_page(ui),
            SettingsTab::Privacy => self.privacy_tab(ui),
            SettingsTab::Chats => self.chats_page(ui),
            SettingsTab::Folders => self.folders_page(ui),
            SettingsTab::Advanced => self.advanced_page(ui),
            SettingsTab::Devices => self.devices_tab(ui),
            SettingsTab::Language => self.language_page(ui),
            SettingsTab::Stars => self.stars_page(ui),
            SettingsTab::Business => self.business_page(ui),
            SettingsTab::Stories => self.my_stories_page(ui),
        }
    }

    pub fn demo_profile(&self) -> Profile {
        self.profile.clone()
    }

    pub(super) fn settings_title(&self) -> String {
        if self.settings_tab == SettingsTab::Business {
            return self.business_title();
        }
        self.settings_tab.title().to_owned()
    }

    fn profile_name(&self) -> String {
        let full = format!("{} {}", self.profile.first, self.profile.last).trim().to_owned();
        if full.is_empty() { self.me.clone() } else { full }
    }

    /// Main page: profile card, sections, interface scale (as in Telegram Desktop).
    fn settings_main(&mut self, ui: &mut Ui) {
        let mut open = None;
        let mut qr = false;
        let name = self.profile_name();
        let lang = self.settings.lang.name();
        let stars = self.stars_label();
        let devices = if self.sessions.is_empty() { String::new() } else { self.sessions.len().to_string() };
        let avatar = self.profile.id.and_then(|id| self.textures.get(&ImgKey::Avatar(id)));
        let s = &mut self.settings;
        egui::ScrollArea::vertical().id_salt("settings-main").auto_shrink(false).show(ui, |ui| {
            let card = ui.allocate_exact_size(vec2(ui.available_width(), 76.0), Sense::hover()).0;
            let resp = ui.interact(card, nav_id(SettingsTab::Account), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, lf!("Мій акаунт: {name}", "My account: {name}")));
            let p = ui.painter();
            if resp.hovered() {
                p.rect_filled(card, 18.0, glass::veil(16));
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let seed = self.profile.id.map_or(7, |id| id.bot_api_dialog_id_unchecked());
            glass::avatar(p, pos2(card.left() + 38.0, card.center().y), 28.0, &name, seed, None, avatar);
            let x = card.left() + 80.0;
            p.galley(pos2(x, card.top() + 14.0), elided(ui, &name, 17.0, ink(), card.width() - 100.0), ink());
            let mut sub = self.profile.phone.clone();
            if !self.profile.username.is_empty() {
                if !sub.is_empty() {
                    sub.push_str(" · ");
                }
                sub.push('@');
                sub.push_str(&self.profile.username);
            }
            p.galley(pos2(x, card.top() + 42.0), elided(ui, &sub, 13.0, ink_dim(), card.width() - 140.0), ink());
            let qr_button = Rect::from_center_size(pos2(card.right() - 30.0, card.center().y), vec2(40.0, 40.0));
            if glass::icon_button(ui, qr_button, "settings-qr", Icon::QrCode, false, true).on_hover_text(l!("QR-код", "QR code")).clicked() {
                qr = true;
            } else if resp.clicked() {
                open = Some(SettingsTab::Account);
            }
            ui.add_space(8.0);
            for tab in SECTIONS {
                let value = match tab {
                    SettingsTab::Language => lang.as_str(),
                    SettingsTab::Devices => devices.as_str(),
                    SettingsTab::Stars => stars.as_str(),
                    _ => "",
                };
                if nav_row(ui, tab, value).clicked() {
                    open = Some(tab);
                }
            }
            ui.add_space(10.0);
            section_title(ui, l!("Масштаб інтерфейсу", "Default interface scale"));
            let scales: Vec<(f32, String)> = settings::SCALES.iter().map(|k| (*k, format!("{:.0}%", k * 100.0))).collect();
            let options: Vec<(f32, &str)> = scales.iter().map(|(k, l)| (*k, l.as_str())).collect();
            choice(ui, "scale", &mut s.scale, &options, 58.0);
        });
        if let Some(tab) = open {
            self.open_settings_page(tab);
        }
        if qr {
            let username = self.profile.username.clone();
            self.open_user_qr(&username, true);
        }
    }

    pub(super) fn on_profile(&mut self, p: Profile) {
        // Fields the user hasn't touched follow the server.
        if let Some(e) = &mut self.profile_edit {
            let old = &self.profile;
            for (field, was, now) in [(&mut e.first, &old.first, &p.first), (&mut e.last, &old.last, &p.last), (&mut e.bio, &old.bio, &p.bio), (&mut e.username, &old.username, &p.username)] {
                if field == was {
                    *field = now.clone();
                }
            }
        }
        if self.birthdays.edit.is_some() && self.birthdays.edit == Some(super::birthdays::shown(self.profile.birthday)) {
            self.birthdays.edit = None;
        }
        let name = format!("{} {}", p.first, p.last).trim().to_owned();
        if !name.is_empty() && name != self.me {
            self.me = name.clone();
            self.accounts.set_name(self.accounts.active, &name);
            self.accounts.save();
        }
        self.profile = p;
    }

    pub(super) fn on_username_check(&mut self, name: String, state: UsernameState) {
        if let Some(e) = &mut self.profile_edit {
            e.checked = Some((name, state));
        }
    }

    fn pick_profile_photo(&self) {
        let (tx, ctx) = (self.photo_tx.clone(), self.ctx.clone());
        let title = l!("Фото профілю", "Profile photo");
        std::thread::spawn(move || {
            let file = rfd::FileDialog::new().set_title(title).add_filter("Images", &["jpg", "jpeg", "png", "webp"]).pick_file();
            if let Some(path) = file {
                let _ = tx.send(path);
            }
            ctx.request_repaint();
        });
    }

    pub(super) fn take_profile_photos(&mut self) {
        let picked: Vec<PathBuf> = self.photo_rx.try_iter().collect();
        for path in picked {
            self.send(Cmd::SetProfilePhoto(path));
        }
    }

    /// "My account": photo, name, bio, username, phone.
    fn account_page(&mut self, ui: &mut Ui) {
        let now = ui.input(|i| i.time);
        let Some(e) = &mut self.profile_edit else { return };
        let p = &self.profile;
        let avatar = p.id.and_then(|id| self.textures.get(&ImgKey::Avatar(id)));
        let mut pick_photo = false;
        let mut save = None;
        let mut save_username = None;
        let mut other_usernames = None;
        let mut bday_cmd = None;
        let mut color_cmd = None;
        let mut show_qr = false;
        let (mut change_phone, mut delete_account) = (false, false);
        egui::ScrollArea::vertical().id_salt("settings-account").auto_shrink(false).show(ui, |ui| {
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 96.0), Sense::hover());
            let name = format!("{} {}", e.first, e.last);
            let seed = p.id.map_or(7, |id| id.bot_api_dialog_id_unchecked());
            glass::avatar(ui.painter(), pos2(row.left() + 48.0, row.center().y), 40.0, name.trim(), seed, None, avatar);
            let b = Rect::from_min_size(pos2(row.left() + 108.0, row.center().y - 18.0), vec2(170.0, 36.0));
            pick_photo = glass::button(ui, b, "profile-photo", l!("Змінити фото", "Set photo"), false, true).clicked();

            section_title(ui, l!("Ім'я", "Name"));
            field(ui, &mut e.first, l!("Ім'я (обов'язково)", "First name (required)"));
            ui.add_space(4.0);
            field(ui, &mut e.last, l!("Прізвище (необов'язково)", "Last name (optional)"));
            for f in [&mut e.first, &mut e.last] {
                if f.chars().count() > NAME_MAX {
                    *f = f.chars().take(NAME_MAX).collect();
                }
            }
            section_title(ui, l!("Біо", "Bio"));
            field(ui, &mut e.bio, l!("Кілька слів про себе", "A few words about you"));
            let left = BIO_MAX as i64 - e.bio.chars().count() as i64;
            if left < 0 {
                ui.label(egui::RichText::new(lf!("Задовге на {}", "Too long by {}", -left)).color(glass::DANGER).size(12.5));
            } else {
                hint(ui, &lf!("Будь-які деталі, наприклад вік, рід занять чи місто. Лишилось: {left}", "Any details such as age, occupation or city. Left: {left}"));
            }
            ui.add_space(8.0);
            let changed = (e.first.trim(), e.last.trim(), e.bio.trim()) != (p.first.as_str(), p.last.as_str(), p.bio.as_str());
            let ok = changed && !e.first.trim().is_empty() && left >= 0;
            let r = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover()).0;
            if glass::button(ui, r, "profile-save", l!("Зберегти", "Save"), true, ok).clicked() && ok {
                save = Some((e.first.trim().to_owned(), e.last.trim().to_owned(), e.bio.trim().to_owned()));
            }

            section_title(ui, l!("Ім'я користувача", "Username"));
            if field(ui, &mut e.username, "@username").changed() {
                e.edited_at = now;
            }
            let name = e.username.trim().trim_start_matches('@').to_owned();
            let problem = username_problem(&name);
            let same = name.eq_ignore_ascii_case(&p.username);
            let state = e.checked.as_ref().filter(|(n, _)| *n == name).map(|(_, s)| *s);
            let (status, color) = match (problem, state) {
                _ if same => (String::new(), ink_dim()),
                (Some(why), _) => (why.to_owned(), glass::DANGER),
                (None, _) if name.is_empty() => (l!("Ім'я користувача буде прибрано", "The username will be removed").to_owned(), ink_dim()),
                (None, Some(UsernameState::Free)) => (lf!("@{name} вільне", "@{name} is available"), ACCENT),
                (None, Some(UsernameState::Taken)) => (l!("Це ім'я вже зайняте", "This username is already taken").to_owned(), glass::DANGER),
                (None, Some(UsernameState::Invalid)) => (l!("Некоректне ім'я користувача", "This username is invalid").to_owned(), glass::DANGER),
                (None, None) => (l!("Перевіряємо…", "Checking…").to_owned(), ink_dim()),
            };
            if !status.is_empty() {
                ui.label(egui::RichText::new(status).color(color).size(12.5));
            }
            hint(ui, &lf!(
                "Інші знайдуть вас за цим іменем без номера телефону: t.me/{name}",
                "People can find you by this name without your phone number: t.me/{name}"
            ));
            // Server check after a pause in typing, like the search.
            if !same && problem.is_none() && !name.is_empty() && name != e.requested && now - e.edited_at > SEARCH_DELAY {
                e.requested = name.clone();
                save_username = Some(Err(name.clone()));
            }
            ui.add_space(8.0);
            let can = !same && problem.is_none() && (name.is_empty() || state == Some(UsernameState::Free));
            let r = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover()).0;
            // The QR code of the saved username, beside the save button.
            let (save_r, qr_r) = if p.username.is_empty() { (r, None) } else { (Rect::from_min_max(r.min, pos2(r.right() - 44.0, r.bottom())), Some(Rect::from_min_max(pos2(r.right() - 36.0, r.top()), r.max))) };
            if glass::button(ui, save_r, "username-save", l!("Зберегти ім'я користувача", "Save username"), true, can).clicked() && can {
                save_username = Some(Ok(name));
            }
            if let Some(qr_r) = qr_r
                && glass::icon_button(ui, qr_r, "username-qr", Icon::QrCode, false, true).on_hover_text(l!("QR-код", "QR code")).clicked()
            {
                show_qr = true;
            }

            other_usernames = usernames_section(ui, &p.usernames);
            bday_cmd = super::birthdays::birthday_section(ui, &mut self.birthdays.edit, p.birthday);
            let name = format!("{} {}", p.first, p.last);
            color_cmd = super::namecolor::appearance_section(ui, &mut self.name_colors, p, name.trim());
            if !p.phone.is_empty() {
                section_title(ui, l!("Телефон", "Phone number"));
                ui.label(egui::RichText::new(&p.phone).color(ink()).size(14.5));
                let r = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover()).0;
                change_phone = glass::button(ui, r, "change-phone", l!("Змінити номер", "Change Number"), false, true).clicked();
            }
            ui.add_space(12.0);
            delete_account = delete_account_row(ui);
        });
        if change_phone {
            self.open_change_phone();
        }
        if delete_account {
            self.open_delete_account();
        }
        if pick_photo {
            self.pick_profile_photo();
        }
        if let Some(cmd) = bday_cmd.or(color_cmd) {
            self.send(cmd);
        }
        if let Some((first, last, bio)) = save {
            self.send(Cmd::SaveProfile { first, last, bio });
        }
        if let Some(cmd) = other_usernames {
            self.send(cmd);
        }
        match save_username {
            Some(Ok(name)) => self.send(Cmd::SetUsername(name)),
            Some(Err(name)) => self.send(Cmd::CheckUsername(name)),
            None => {}
        }
        if show_qr {
            let username = self.profile.username.clone();
            self.open_user_qr(&username, true);
        }
    }

    fn notifications_page(&mut self, ui: &mut Ui) {
        egui::ScrollArea::vertical().id_salt("settings-notify").auto_shrink(false).show(ui, |ui| {
            section_title(ui, l!("Сповіщення на робочому столі", "Desktop notifications"));
            ui.checkbox(&mut self.settings.notifications, l!("Системні сповіщення про нові повідомлення", "System notifications for new messages"));
            hint(ui, l!("Те саме перемикає дзвіночок над списком чатів і меню в треї.", "The bell above the chat list and the tray menu toggle the same."));
            ui.checkbox(&mut self.settings.sound, l!("Звук", "Play sound"));
            hint(ui, l!("Чати без звуку сповіщень не показують; перемикач — у меню чату.", "Muted chats don't notify; the toggle is in the chat menu."));
            ui.add_space(10.0);
            self.notify_scopes(ui);
            ui.add_space(10.0);
            self.ringtones_section(ui);
            ui.add_space(10.0);
            self.reactions_section(ui);
        });
    }

    fn chats_page(&mut self, ui: &mut Ui) {
        egui::ScrollArea::vertical().id_salt("settings-chats").auto_shrink(false).show(ui, |ui| {
            section_title(ui, l!("Тема", "Theme"));
            let themes = [(settings::Theme::System, l!("Як у системі", "System")), (settings::Theme::Dark, l!("Темна", "Dark")), (settings::Theme::Light, l!("Світла", "Light"))];
            choice(ui, "theme", &mut self.settings.theme, &themes, 122.0);
            ui.add_space(8.0);
            ui.label(egui::RichText::new(l!("Автоматична зміна теми", "Auto-Night Mode")).size(13.0).color(ink_dim()));
            let modes = [
                (settings::AutoNight::Off, l!("Вимкнено", "Off")),
                (settings::AutoNight::System, l!("Як у системі", "System")),
                (settings::AutoNight::Scheduled, l!("За розкладом", "Scheduled")),
            ];
            choice(ui, "auto-night", &mut self.settings.auto_night, &modes, 122.0);
            match self.settings.auto_night {
                settings::AutoNight::Scheduled => {
                    ui.add_space(4.0);
                    time_row(ui, l!("Темна з", "Dark from"), &mut self.settings.night_from);
                    time_row(ui, l!("до", "until"), &mut self.settings.night_to);
                    hint(ui, l!("Темна тема вмикається у ці години, світла — решту часу.", "The dark theme turns on during these hours, the light one the rest of the time."));
                }
                settings::AutoNight::System => hint(ui, l!("Тема слідує за оформленням системи.", "The theme follows the system scheme.")),
                settings::AutoNight::Off => {}
            }
            ui.add_space(10.0);
            self.background_section(ui);
            ui.add_space(10.0);
            let s = &mut self.settings;
            section_title(ui, l!("Доступність", "Accessibility"));
            ui.checkbox(&mut s.reduce_transparency, l!("Зменшити прозорість", "Reduce transparency"));
            ui.checkbox(&mut s.increase_contrast, l!("Збільшити контраст", "Increase contrast"));
            ui.checkbox(&mut s.reduce_motion, l!("Зменшити рух", "Reduce motion"));
            hint(ui, l!("Скло стає суцільним, рамки й підписи — чіткішими, фон перестає рухатися.", "Glass turns solid, borders and captions get clearer, the background stops moving."));
            ui.add_space(10.0);
            section_title(ui, l!("Розмір тексту повідомлень", "Message text size"));
            let sizes = [(13.0, l!("Малий", "Small")), (15.0, l!("Звичайний", "Standard")), (17.0, l!("Великий", "Large")), (19.0, l!("Дуже великий", "Huge"))];
            choice(ui, "text-size", &mut s.text_size, &sizes, 122.0);
            ui.add_space(10.0);
            section_title(ui, l!("Список чатів", "Chat list"));
            let densities = [(settings::Density::Compact, l!("Щільний", "Compact")), (settings::Density::Standard, l!("Звичайний", "Standard")), (settings::Density::Large, l!("Просторий", "Large"))];
            choice(ui, "density", &mut s.density, &densities, 122.0);
            ui.add_space(10.0);
            section_title(ui, l!("Надсилання повідомлень", "Sending messages"));
            let keys = [(false, l!("Enter", "Enter")), (true, if cfg!(target_os = "macos") { l!("Cmd+Enter", "Cmd+Enter") } else { l!("Ctrl+Enter", "Ctrl+Enter") })];
            choice(ui, "send-key", &mut s.ctrl_enter, &keys, 122.0);
            hint(ui, if s.ctrl_enter { l!("Enter переносить рядок.", "Enter starts a new line.") } else { l!("Shift+Enter переносить рядок.", "Shift+Enter starts a new line.") });
            ui.add_space(10.0);
            section_title(ui, l!("Медіа", "Media"));
            ui.checkbox(&mut s.autoplay, l!("Автовідтворення GIF, кружечків і відео-стікерів", "Autoplay GIFs, video messages and video stickers"));
            ui.add_space(10.0);
            section_title(ui, l!("Стікери та емодзі", "Stickers and emoji"));
            ui.checkbox(&mut s.suggest_stickers, l!("Пропонувати стікери за емодзі", "Suggest stickers by emoji"));
            ui.checkbox(&mut s.loop_stickers, l!("Повторювати анімовані стікери", "Loop animated stickers"));
            ui.checkbox(&mut s.large_emoji, l!("Великі емодзі", "Large emoji"));
            hint(ui, l!("Повідомлення з одного-трьох емодзі показуються великими, без бульбашки.", "Messages of one to three emoji are shown large, without a bubble."));
            ui.add_space(6.0);
            ui.label(egui::RichText::new(l!("Колір шкіри емодзі за замовчуванням", "Default emoji skin tone")).size(13.0).color(ink_dim()));
            let tones = [(0u8, "👋"), (1, "👋🏻"), (2, "👋🏼"), (3, "👋🏽"), (4, "👋🏾"), (5, "👋🏿")];
            choice(ui, "emoji-tone", &mut s.emoji_tone, &tones, 52.0);
        });
    }

    fn folders_page(&mut self, ui: &mut Ui) {
        let mut edit = None;
        let mut delete = None;
        let mut new = false;
        egui::ScrollArea::vertical().id_salt("settings-folders").auto_shrink(false).show(ui, |ui| {
            hint(ui, l!("Папки впорядковують чати. Ctrl+1…9 — перехід.", "Folders sort your chats. Ctrl+1…9 to switch."));
            section_title(ui, l!("Вигляд папок", "Folders view"));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (side, label) in [(false, l!("Вкладки зверху", "Tabs on top")), (true, l!("Колонка зліва", "Column on the left"))] {
                    let (r, _) = ui.allocate_exact_size(vec2(160.0, 32.0), Sense::hover());
                    let resp = glass::button(ui, r, ("folders-side", side), label, self.settings.folders_side == side, true);
                    a11y::radio(&resp, self.settings.folders_side == side, label);
                    if resp.clicked() {
                        self.settings.folders_side = side;
                    }
                }
            });
            ui.add_space(10.0);
            section_title(ui, l!("Мої папки", "My folders"));
            if self.folders.is_empty() {
                hint(ui, l!("Папок ще немає", "No folders yet"));
            }
            for f in &self.folders {
                let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
                let p = ui.painter();
                p.rect_filled(row, 14.0, glass::veil(10));
                icons::draw(p, Rect::from_center_size(pos2(row.left() + 22.0, row.center().y), vec2(20.0, 20.0)), Icon::Folder, ink_dim());
                let title = if f.emoticon.is_empty() { f.title.clone() } else { format!("{} {}", f.emoticon, f.title) };
                p.galley(pos2(row.left() + 48.0, row.center().y - 9.0), elided(ui, &title, 14.5, ink(), row.width() - 220.0), ink());
                if let Some(c) = f.color {
                    super::folders::draw_tags(ui, &[(f.title.clone(), c)], row.right() - 104.0, row.center().y, 100.0);
                }
                let b = |k: f32| Rect::from_center_size(pos2(row.right() - 22.0 - k * 40.0, row.center().y), vec2(36.0, 36.0));
                // Each row's buttons say which folder they act on.
                let resp = glass::icon_button(ui, b(1.0), ("folder-edit", f.id), Icon::Pencil, false, true);
                a11y::button(&resp, &lf!("Редагувати: {title}", "Edit: {title}"));
                if resp.on_hover_text(l!("Редагувати", "Edit")).clicked() {
                    edit = Some(f.id);
                }
                let resp = glass::icon_button(ui, b(0.0), ("folder-del", f.id), Icon::Trash, false, true);
                a11y::button(&resp, &lf!("Видалити: {title}", "Delete: {title}"));
                if resp.on_hover_text(l!("Видалити", "Delete")).clicked() {
                    delete = Some(f.id);
                }
                ui.add_space(4.0);
            }
            ui.add_space(6.0);
            let r = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover()).0;
            new = glass::button(ui, r, "folder-create", l!("Створити папку", "Create new folder"), false, true).clicked();
            self.folder_extras(ui);
        });
        if new {
            self.new_folder();
        }
        if let Some(f) = edit.and_then(|id| self.folders.iter().find(|f| f.id == id)) {
            self.folder_edit = Some(FolderEdit { folder: f.clone(), new: false, query: String::new() });
        }
        if let Some(id) = delete {
            self.delete_folder(id);
        }
    }

    /// "Advanced": updates, connection (proxy), data and storage, spell checker, camera and media tools.
    fn advanced_page(&mut self, ui: &mut Ui) {
        let cameras = self.cameras.get_or_insert_with(camera::list).clone();
        let (can_play, can_record) = (self.playback.available, self.rec.available);
        egui::ScrollArea::vertical().id_salt("settings-advanced").auto_shrink(false).show(ui, |ui| {
            // First, as Telegram Desktop's "Version and updates".
            self.updates_section(ui);
            ui.add_space(10.0);
            self.proxy_section(ui);
            ui.add_space(10.0);
            section_title(ui, l!("Камера для відеоповідомлень", "Camera for video messages"));
            if cameras.is_empty() {
                hint(ui, l!("Камер не знайдено", "No cameras found"));
            }
            for (k, c) in cameras.iter().enumerate() {
                // Without an explicit choice the first camera records.
                let on = self.settings.camera == c.id || (self.settings.camera.is_empty() && k == 0);
                let label = if c.name.is_empty() { c.id.clone() } else { c.name.clone() };
                let r = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover()).0;
                let resp = glass::button(ui, r, ("camera", k), &label, on, true);
                a11y::radio(&resp, on, &label);
                if resp.clicked() {
                    self.settings.camera = c.id.clone();
                }
            }
            ui.add_space(10.0);
            section_title(ui, l!("Медіа", "Media"));
            let yes_no = |ok: bool, what: &str| format!("{} {what}", if ok { "✓" } else { "✗" });
            hint(ui, &yes_no(can_play, l!("ffplay — звук голосових, аудіо й відео", "ffplay — sound for voice, audio and video")));
            hint(ui, &yes_no(can_record, l!("ffmpeg — відео в чаті й запис голосових", "ffmpeg — in-chat video and voice recording")));
            ui.add_space(10.0);
            self.autodl_section(ui);
            ui.add_space(10.0);
            self.spell_section(ui);
            ui.add_space(10.0);
            self.storage_section(ui);
            ui.add_space(10.0);
            self.takeout_section(ui);
            ui.add_space(10.0);
            self.error_log_section(ui);
        });
    }

    /// Settings window. Changes are saved immediately.
    pub(super) fn settings_view(&mut self, ui: &mut Ui) {
        let screen = ui.max_rect();
        ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(90));
        ui.interact(screen, ui.scope_id().with("settings-bg"), Sense::CLICK);
        let rect = Rect::from_center_size(screen.center(), vec2(screen.width().min(460.0) - 20.0, (screen.height() - 60.0).min(640.0)));
        glass::glass(ui.painter(), rect, Glass::panel(26.0).with_shadow());
        let inner = rect.shrink(18.0);
        let tab = self.settings_tab;
        // Sections open as pages with a back button, as in Telegram Desktop.
        let mut back = false;
        let mut back_id = None;
        let title_x = if tab == SettingsTab::Main {
            inner.left() + 4.0
        } else {
            let b = Rect::from_min_size(pos2(inner.left() - 4.0, inner.top() - 4.0), vec2(32.0, 32.0));
            let resp = glass::icon_button(ui, b, "settings-back", Icon::ChevronLeft, false, true).on_hover_text(l!("Назад", "Back"));
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, l!("Назад", "Back")));
            back = resp.clicked();
            back_id = Some(resp.id);
            inner.left() + 38.0
        };
        let title = ui.painter().text(pos2(title_x, inner.top() + 12.0), Align2::LEFT_CENTER, self.settings_title(), FontId::proportional(17.0), ink());
        super::a11y::title(ui, title, "settings", &self.settings_title());
        let close = Rect::from_min_size(pos2(inner.right() - 32.0, inner.top() - 4.0), vec2(32.0, 32.0));
        let done = glass::icon_button(ui, close, "settings-close", Icon::Close, false, true).clicked();
        let before = self.settings.clone();
        // No "Done" button, as in Telegram Desktop: changes apply at once and ✕ closes.
        let body = Rect::from_min_max(pos2(inner.left(), inner.top() + 40.0), inner.max);
        let mut child = ui.new_child(UiBuilder::new().max_rect(body));
        child.set_clip_rect(body);
        self.settings_page(&mut child, tab);
        settings_focus(ui, tab, back_id);
        if self.settings != before {
            self.settings.save();
            if self.settings.lang != before.lang {
                self.lang_changed();
            }
            if self.settings.scale != before.scale {
                self.ctx.set_zoom_factor(self.settings.scale);
            }
            if self.settings.notifications != before.notifications
                && let Some(t) = &self.tray
            {
                t.set_notifications(self.settings.notifications);
            }
        }
        // Esc goes back to the main page first; the windows on top handle their own Esc.
        let esc = self.folder_edit.is_none() && self.stories.view.is_none() && !self.user_qr.is_open() && !self.account_actions.is_open() && self.wallpapers.picker.is_none() && ui.input(|i| i.key_pressed(Key::Escape));
        if back || esc || done {
            self.two_step.reset();
            self.login_security.reset();
        }
        if (back || esc) && tab == SettingsTab::Business && self.business_back() {
            // An inner page of Telegram Business goes back to the section's first page.
        } else if back || (esc && tab != SettingsTab::Main) {
            self.settings_tab = SettingsTab::Main;
            self.profile_edit = None;
        } else if done || esc {
            self.settings_open = false;
            self.profile_edit = None;
            self.forget_proxy_checks();
        }
    }

    /// "Privacy" tab: who sees what, and the local passcode.
    pub(super) fn privacy_tab(&mut self, ui: &mut Ui) {
        let mut set = None;
        let mut delete_account = false;
        let mut lock_now = false;
        egui::ScrollArea::vertical().id_salt("privacy-body").auto_shrink(false)
            .show(ui, |ui| {
            // First on the page, as in Telegram Desktop.
            self.blocked_section(ui);
            ui.add_space(6.0);
            for key in PrivacyKey::ALL {
                section_title(ui, key.title());
                let state = self.privacy.rules.get(&key).copied();
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let opts = [(Audience::Everybody, l!("Усі", "Everybody")), (Audience::Contacts, l!("Мої контакти", "My contacts")), (Audience::Nobody, l!("Ніхто", "Nobody"))];
                    for (a, label) in opts {
                        let (r, _) = ui.allocate_exact_size(vec2(122.0, 30.0), Sense::hover());
                        let on = state.is_some_and(|s| s.audience == a);
                        let resp = glass::button(ui, r, ("privacy", key.title(), label), label, on, state.is_some());
                        // The group's title too: Tab walks every rule's choices in a row.
                        if a11y::picked(resp, on, &format!("{}: {label}", key.title())).clicked() && !on {
                            set = Some((key, a));
                        }
                    }
                });
                self.privacy_exception_rows(ui, key);
                ui.add_space(6.0);
            }
            ui.add_space(6.0);
            self.global_privacy_section(ui);
            ui.add_space(6.0);
            self.default_ttl_section(ui);
            ui.add_space(6.0);
            self.sensitive_section(ui);
            ui.add_space(6.0);
            self.websites_section(ui);
            ui.add_space(6.0);
            self.self_destruct_section(ui);
            if delete_account_row(ui) {
                delete_account = true;
            }
            ui.add_space(6.0);
            self.two_step_section(ui);
            ui.add_space(6.0);
            self.passkeys_section(ui);
            ui.add_space(6.0);
            self.login_email_section(ui);
            ui.add_space(6.0);
            section_title(ui, l!("Локальний пароль", "Local passcode"));
            let s = &mut self.settings;
            let [new, again, current] = &mut self.pass_fields;
            if s.passcode.is_empty() {
                ui.label(egui::RichText::new(l!("Блокує Glassgram на цьому комп'ютері. Сесію на диску не шифрує.", "Locks Glassgram on this computer. Does not encrypt the session on disk.")).color(ink_dim()).size(12.5));
                for (field, hint) in [(&mut *new, l!("Новий пароль", "New passcode")), (&mut *again, l!("Повторіть пароль", "Repeat passcode"))] {
                    let r = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover()).0;
                    glass::text_field(ui, r, field, hint, true);
                }
                let ok = new.chars().count() >= 4 && new == again;
                let r = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover()).0;
                let resp = glass::button(ui, r, "pass-set", l!("Увімкнути пароль", "Turn on passcode"), true, ok);
                let resp = if ok { resp } else { resp.on_disabled_hover_text(l!("Щонайменше 4 символи, обидва поля однакові", "At least 4 characters, both fields equal")) };
                if resp.clicked() && ok {
                    s.passcode = crate::lock::make(new);
                    new.clear();
                    again.clear();
                }
            } else {
                ui.label(egui::RichText::new(l!("Пароль увімкнено. Автоблокування:", "Passcode is on. Auto-lock:")).color(ink_dim()).size(12.5));
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    for (min, label) in lock_choices() {
                        let w = elided(ui, label, 14.0, ink(), 300.0).size().x + 26.0;
                        let (r, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
                        let resp = glass::button(ui, r, ("lock-min", min), label, s.lock_minutes == min, true);
                        if a11y::picked(resp, s.lock_minutes == min, &lf!("Автоблокування: {label}", "Auto-lock: {label}")).clicked() {
                            s.lock_minutes = min;
                        }
                    }
                });
                ui.add_space(4.0);
                let r = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover()).0;
                lock_now = glass::button(ui, r, "pass-lock", l!("Заблокувати зараз", "Lock now"), false, true).clicked();
                let r = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover()).0;
                glass::text_field(ui, r, current, l!("Поточний пароль — щоб вимкнути", "Current passcode — to turn off"), true);
                let r = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover()).0;
                let valid = crate::lock::check(&s.passcode, current);
                if glass::button(ui, r, "pass-off", l!("Вимкнути пароль", "Turn off passcode"), false, valid).clicked() && valid {
                    s.passcode.clear();
                    current.clear();
                }
            }
        });
        if let Some((key, a)) = set {
            self.set_privacy_audience(key, a);
        }
        if lock_now {
            self.settings_open = false;
            self.lock.on = true;
        }
        if delete_account {
            self.open_delete_account();
        }
    }

    /// "Devices" tab: the account's active sessions.
    pub(super) fn devices_tab(&mut self, ui: &mut Ui) {
        let mut terminate = None;
        let mut all = false;
        egui::ScrollArea::vertical().id_salt("devices-body").auto_shrink(false).show(ui, |ui| {
            if self.sessions.is_empty() {
                ui.add(egui::Spinner::new().color(ink_dim()));
                return;
            }
            for (i, s) in self.sessions.iter().enumerate() {
                if i == 0 && s.current {
                    section_title(ui, l!("Цей пристрій", "This device"));
                } else if i == 1 || (i == 0 && !s.current) {
                    section_title(ui, l!("Інші сеанси", "Other sessions"));
                }
                let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::hover());
                let p = ui.painter();
                p.rect_filled(row, 14.0, glass::veil(10));
                let x = row.left() + 12.0;
                let bold = FontId::new(14.5, egui::FontFamily::Name(format::BOLD.into()));
                let mut job = LayoutJob::single_section(s.app.clone(), egui::TextFormat::simple(bold, ink()));
                job.wrap = TextWrapping::truncate_at_width(row.width() - 130.0);
                p.galley(pos2(x, row.top() + 6.0), p.layout_job(job), ink());
                p.galley(pos2(x, row.top() + 26.0), elided(ui, &s.device, 12.5, ink_dim(), row.width() - 130.0), ink());
                let sub = if s.place.is_empty() { s.active.clone() } else { format!("{} · {}", s.place, s.active) };
                p.galley(pos2(x, row.top() + 43.0), elided(ui, &sub, 12.0, ink_dim(), row.width() - 24.0), ink());
                if !s.current {
                    let b = Rect::from_min_size(pos2(row.right() - 112.0, row.top() + 8.0), vec2(104.0, 28.0));
                    if glass::button(ui, b, ("term", s.hash), l!("Завершити", "Terminate"), false, true).clicked() {
                        terminate = Some(s.hash);
                    }
                }
                ui.add_space(4.0);
            }
            if self.sessions.len() > 1 {
                ui.add_space(6.0);
                let r = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover()).0;
                let label = if self.confirm_terminate { l!("Точно завершити всі інші?", "Really terminate all others?") } else { l!("Завершити всі інші сеанси", "Terminate all other sessions") };
                all = glass::button(ui, r, "term-all", label, self.confirm_terminate, true).clicked();
            }
        });
        if let Some(hash) = terminate {
            self.send(Cmd::TerminateSession(hash));
        }
        if all {
            if self.confirm_terminate {
                self.send(Cmd::TerminateOtherSessions);
            }
            self.confirm_terminate = !self.confirm_terminate;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::username_problem;

    #[test]
    fn username_rules() {
        assert!(username_problem("").is_none());
        assert!(username_problem("glass_gram5").is_none());
        assert!(username_problem("abcd").is_some());
        assert!(username_problem("5glass").is_some());
        assert!(username_problem("glass_").is_some());
        assert!(username_problem("скло_грам").is_some());
        assert!(username_problem(&"a".repeat(33)).is_some());
    }

}

/// Keyboard focus between pages: a page opened from the keyboard starts on Back, and going back
/// lands on the category it came from (or the first one when Settings opens).
fn settings_focus(ui: &Ui, tab: SettingsTab, back: Option<egui::Id>) {
    let key = egui::Id::unique("settings-shown-tab");
    let frame = ui.ctx().cumulative_frame_nr();
    // Not drawn last frame: Settings has just opened, whatever closed it before.
    let shown = ui.data(|d| d.get_temp::<(SettingsTab, u64)>(key)).filter(|(_, f)| f + 1 >= frame).map(|(t, _)| t);
    ui.data_mut(|d| d.insert_temp(key, (tab, frame)));
    if shown == Some(tab) || !glass::keyboard() {
        return;
    }
    // A page starts on its Back button, the first control in Tab order; Tab goes on into the page.
    let target = match (shown, tab) {
        (Some(from), SettingsTab::Main) if from != SettingsTab::Main => Some(nav_id(from)),
        (None, SettingsTab::Main) => Some(nav_id(SettingsTab::Account)),
        _ => back,
    };
    if let Some(id) = target {
        ui.memory_mut(|m| m.request_focus(id));
    }
}

