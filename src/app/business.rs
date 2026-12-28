//! Settings → "Telegram Business", as in Telegram Desktop: location, opening hours, quick replies,
//! greeting and away messages, chatbots and chat links; without Premium the same list as a promo.
//! Also a business's address and hours in its profile, and `/shortcut` quick replies in the composer.

use std::collections::{HashMap, HashSet};

use super::*;
use crate::backend::{BusinessCmd, BusinessEv, BusinessInfo, ChatLink, ConnectedBot, Intro, IntroSticker, MyBusiness, QuickMsg, QuickReply, WEEK, WorkHours};

mod bots;
mod hours;
mod links;
mod messages;

const DAY: i32 = 24 * 60;
/// Address limit, as on the server.
const ADDRESS_MAX: usize = 96;
/// Intro title and text limits (Telegram's `business_intro_*_length_limit` defaults).
const INTRO_TITLE_MAX: usize = 32;
const INTRO_TEXT_MAX: usize = 70;

/// Which page of the section is open.
#[derive(Clone, PartialEq, Eq, Default)]
pub(super) enum Page {
    #[default]
    Main,
    Location,
    Hours,
    Replies,
    /// One shortcut's messages, by name (a new one has no id until its first message).
    Shortcut(String),
    Greeting,
    Away,
    Intro,
    Bots,
    /// Rights and recipients editor for one connected chatbot.
    Bot(PeerId),
    Links,
}

pub(super) struct IntroDraft {
    title: String,
    description: String,
    sticker: Option<IntroSticker>,
    picker_open: bool,
}

#[derive(Default)]
pub(super) struct Business {
    page: Page,
    /// Our settings; `None` until the server answers.
    my: Option<MyBusiness>,
    quick: Vec<QuickReply>,
    /// Quick replies were asked for this run (the composer asks once, the page on every open).
    quick_asked: bool,
    /// Messages of shortcuts by id.
    msgs: HashMap<i32, Vec<QuickMsg>>,
    links: Option<Vec<ChatLink>>,
    bots: Option<Vec<ConnectedBot>>,
    /// Drafts of the pages; filled from `my` when a page opens or once it arrives.
    location: Option<(String, String, String)>,
    intro: Option<IntroDraft>,
    hours: Option<hours::HoursEdit>,
    greeting: Option<messages::GreetEdit>,
    away: Option<messages::AwayEdit>,
    bot_edit: Option<bots::BotEdit>,
    shortcut: messages::ShortcutEdit,
    link_edit: Option<links::LinkEdit>,
    /// The link whose actions are unfolded.
    link_open: Option<String>,
    /// Expandable private-chat pickers: (open, search query).
    picker: (bool, String),
    exclude_picker: (bool, String),
    /// Business intros received via `Ev::ChatDetails`, shown on empty private chats.
    intros: HashMap<PeerId, Intro>,
    intro_asked: HashSet<PeerId>,
    /// The new shortcut name on the quick replies page; the bot username on the chatbots page.
    new_name: String,
    /// A delete button pressed once: the second press confirms.
    armed: Option<String>,
}

/// A feature row of the main page: icon, title and what it does.
struct Feature {
    page: Page,
    icon: Icon,
    title: &'static str,
    about: &'static str,
}

fn features() -> [Feature; 8] {
    [
        Feature { page: Page::Location, icon: Icon::Location, title: l!("Розташування", "Location"), about: l!("Показуйте розташування свого бізнесу у профілі.", "Display the location of your business on your account.") },
        Feature { page: Page::Hours, icon: Icon::Clock, title: l!("Години роботи", "Opening Hours"), about: l!("Показуйте клієнтам, коли ви працюєте.", "Show to your customers when you are open for business.") },
        Feature {
            page: Page::Replies,
            icon: Icon::Reply,
            title: l!("Швидкі відповіді", "Quick Replies"),
            about: l!("Готові відповіді з форматуванням, щоб відповідати швидше.", "Set up shortcuts with rich text and media to respond to messages faster."),
        },
        Feature {
            page: Page::Greeting,
            icon: Icon::Hand,
            title: l!("Вітальні повідомлення", "Greeting Messages"),
            about: l!("Привітання, які автоматично надсилаються новим клієнтам.", "Create greetings that will be automatically sent to new customers."),
        },
        Feature {
            page: Page::Away,
            icon: Icon::Moon,
            title: l!("Повідомлення про відсутність", "Away Messages"),
            about: l!("Повідомлення, які надсилаються, коли вас немає.", "Define messages that are automatically sent when you are off."),
        },
        Feature {
            page: Page::Intro,
            icon: Icon::Hand,
            title: l!("Вітальна сторінка", "Intro"),
            about: l!("Заголовок і текст, які бачать нові клієнти, перш ніж написати вам.", "The title and text new customers see before they message you."),
        },
        Feature { page: Page::Bots, icon: Icon::Bot, title: l!("Чат-боти", "Chatbots"), about: l!("Додайте бота, який відповідатиме клієнтам за вас.", "Add any third-party chatbots that will process customer interactions.") },
        Feature {
            page: Page::Links,
            icon: Icon::Link,
            title: l!("Посилання на чат", "Links to Chat"),
            about: l!("Посилання, що відкривають чат з вами й пропонують перше повідомлення.", "Create links that start a chat with you, suggesting the first message."),
        },
    ]
}

/// "09:00"; the end of a day stays "24:00".
pub(super) fn clock_text(minutes: i32) -> String {
    let m = if minutes > 0 && minutes % DAY == 0 { DAY } else { minutes.rem_euclid(DAY) };
    format!("{:02}:{:02}", m / 60, m % 60)
}

pub(super) fn day_name(day: usize) -> &'static str {
    [
        l!("Понеділок", "Monday"),
        l!("Вівторок", "Tuesday"),
        l!("Середа", "Wednesday"),
        l!("Четвер", "Thursday"),
        l!("П'ятниця", "Friday"),
        l!("Субота", "Saturday"),
        l!("Неділя", "Sunday"),
    ][day % 7]
}

/// What a day of the week shows.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Line {
    FullDay,
    /// Minutes from the day's start; the end may pass midnight.
    Range(i32, i32),
}

/// The week's intervals by day of their start: pieces cut at midnight, whole days as "24 hours",
/// and a piece running past midnight joined back onto the day it started.
pub(super) fn day_lines(weekly: &[(i32, i32)]) -> [Vec<Line>; 7] {
    let mut days: [Vec<(i32, i32)>; 7] = Default::default();
    for &(s, e) in weekly {
        let mut s = s;
        while s < e {
            let day_end = (s.div_euclid(DAY) + 1) * DAY;
            let to = e.min(day_end);
            let day = (s.div_euclid(DAY)).rem_euclid(7) as usize;
            days[day].push((s - s.div_euclid(DAY) * DAY, to - s.div_euclid(DAY) * DAY));
            s = to;
        }
    }
    let mut out: [Vec<Line>; 7] = Default::default();
    for (d, pieces) in days.iter_mut().enumerate() {
        pieces.sort();
        out[d] = pieces.iter().map(|&(s, e)| if s == 0 && e == DAY { Line::FullDay } else { Line::Range(s, e) }).collect();
    }
    for d in 0..7 {
        let next = (d + 1) % 7;
        let Some(Line::Range(s, DAY)) = out[d].last().cloned() else { continue };
        if let Some(Line::Range(0, e2)) = out[next].first().cloned() {
            out[next].remove(0);
            if let Some(last) = out[d].last_mut() {
                *last = Line::Range(s, DAY + e2);
            }
        }
    }
    out
}

/// Sorted, overlapping and touching intervals merged, a Sunday-night one carried into Monday.
pub(super) fn normalized(mut list: Vec<(i32, i32)>) -> Vec<(i32, i32)> {
    list.retain(|(s, e)| e > s);
    list.sort();
    let mut out: Vec<(i32, i32)> = Vec::new();
    for (s, e) in list {
        match out.last_mut() {
            Some(last) if s <= last.1 => last.1 = last.1.max(e),
            _ => out.push((s, e)),
        }
    }
    if out.len() > 1 && out[0].0 == 0 && out.last().is_some_and(|l| l.1 == WEEK) {
        let first = out.remove(0);
        if let Some(last) = out.last_mut() {
            last.1 = WEEK + first.1;
        }
    }
    out
}

/// Minute of the week now (Monday 00:00 is 0) at a UTC offset in seconds.
fn week_minute(offset: i32) -> i32 {
    let minutes = (jiff::Timestamp::now().as_second() + offset as i64).div_euclid(60);
    // 1 January 1970 was a Thursday.
    ((minutes + 3 * DAY as i64).rem_euclid(WEEK as i64)) as i32
}

/// Open right now, by our clock when the zone is known, else by the server's word.
pub(super) fn open_now(h: &WorkHours, offset: Option<i32>) -> bool {
    let Some(offset) = offset else { return h.open_now };
    let m = week_minute(offset);
    h.weekly.iter().any(|&(s, e)| (s <= m && m < e) || (s <= m + WEEK && m + WEEK < e))
}

/// Our own UTC offset in seconds.
fn my_offset() -> i32 {
    jiff::Zoned::now().offset().seconds()
}

/// "+02:00" of an offset.
fn offset_text(offset: i32) -> String {
    let sign = if offset < 0 { '−' } else { '+' };
    let a = offset.unsigned_abs() / 60;
    format!("UTC{sign}{:02}:{:02}", a / 60, a % 60)
}

/// A two-line row with an icon and a chevron.
fn feature_row(ui: &mut Ui, icon: Icon, title: &str, about: &str, chevron: bool) -> egui::Response {
    let w = ui.available_width();
    let job = egui::text::LayoutJob::simple(about.to_owned(), FontId::proportional(12.5), ink_dim(), w - 80.0);
    let g = ui.painter().layout_job(job);
    let (r, resp) = ui.allocate_exact_size(vec2(w, g.size().y + 36.0), if chevron { Sense::click() } else { Sense::hover() });
    if chevron {
        a11y::button(&resp, title);
    }
    let p = ui.painter();
    if chevron && resp.hovered() {
        p.rect_filled(r, 14.0, glass::veil(16));
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let badge = Rect::from_center_size(pos2(r.left() + 22.0, r.top() + 22.0), vec2(30.0, 30.0));
    glass::glass(p, badge, Glass::tinted(15.0, ACCENT, 120));
    icons::draw(p, Rect::from_center_size(badge.center(), vec2(17.0, 17.0)), icon, ink());
    p.text(pos2(r.left() + 48.0, r.top() + 10.0), Align2::LEFT_TOP, title, FontId::proportional(14.5), ink());
    p.galley(pos2(r.left() + 48.0, r.top() + 30.0), g, ink_dim());
    if chevron {
        icons::draw(p, Rect::from_center_size(pos2(r.right() - 14.0, r.center().y), vec2(16.0, 16.0)), Icon::ChevronRight, ink_dim());
    }
    resp
}

/// A row with a label and an on/off switch; returns whether it was clicked.
pub(super) fn toggle_row(ui: &mut Ui, label: &str, on: bool, enabled: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), if enabled { Sense::click() } else { Sense::hover() });
    a11y::check(&resp, on, label);
    let p = ui.painter();
    if enabled && resp.hovered() {
        p.rect_filled(r, 12.0, glass::veil(14));
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    p.text(pos2(r.left() + 12.0, r.center().y), Align2::LEFT_CENTER, label, FontId::proportional(14.0), if enabled { ink() } else { ink_dim() });
    let s = Rect::from_center_size(pos2(r.right() - 30.0, r.center().y), vec2(40.0, 22.0));
    p.rect_filled(s, 11.0, if on { ACCENT } else { glass::veil(50) });
    let x = if on { s.right() - 11.0 } else { s.left() + 11.0 };
    p.circle_filled(pos2(x, s.center().y), 8.5, glass::ON_DARK);
    resp.clicked()
}

pub(super) fn hint(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(egui::RichText::new(text).color(ink_dim()).size(12.5)).wrap());
}

/// A full-width capsule button.
pub(super) fn wide_button(ui: &mut Ui, id: &str, label: &str, accent: bool, enabled: bool) -> bool {
    let r = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover()).0;
    glass::button(ui, r, id, label, accent, enabled).clicked()
}

pub(super) fn field(ui: &mut Ui, text: &mut String, placeholder: &str) -> egui::Response {
    let r = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover()).0;
    glass::text_field(ui, r, text, placeholder, false)
}

/// Parses optional latitude/longitude fields; both blank means no map point.
fn parse_geo(lat: &str, lon: &str) -> Result<Option<(f64, f64)>, &'static str> {
    let err = || l!("Координати: широта −90..90, довгота −180..180", "Coordinates: latitude −90..90, longitude −180..180");
    let (lat, lon) = (lat.trim(), lon.trim());
    if lat.is_empty() && lon.is_empty() {
        return Ok(None);
    }
    let lat = lat.parse::<f64>().ok().filter(|v| v.is_finite() && (-90.0..=90.0).contains(v)).ok_or_else(err)?;
    let lon = lon.parse::<f64>().ok().filter(|v| v.is_finite() && (-180.0..=180.0).contains(v)).ok_or_else(err)?;
    Ok(Some((lat, lon)))
}

/// Extracts `<name>` from a bare `/<name>` command with no whitespace.
fn quick_reply_name(text: &str) -> Option<&str> {
    let rest = text.trim().strip_prefix('/')?;
    (!rest.is_empty() && !rest.chars().any(char::is_whitespace)).then_some(rest)
}

impl App {
    pub(super) fn business_event(&mut self, ev: BusinessEv) {
        match ev {
            BusinessEv::Loaded(my) => self.business.my = Some(my),
            BusinessEv::QuickReplies(mut list) => {
                // Previews read as plain text; the markup only matters when editing.
                for q in &mut list {
                    q.top = format::parse(&q.top).0;
                }
                self.business.msgs.retain(|id, _| list.iter().any(|q| q.id == *id));
                self.business.quick = list;
            }
            BusinessEv::QuickMessages { shortcut, msgs } => {
                self.business.msgs.insert(shortcut, msgs);
            }
            BusinessEv::QuickRepliesChanged(shortcut) => {
                if self.profile.premium {
                    self.load_quick_replies();
                }
                let reload = shortcut.filter(|id| {
                    let open = matches!(&self.business.page, Page::Shortcut(name) if self.business.quick.iter().any(|q| q.name == *name && q.id == *id));
                    open || self.business.msgs.contains_key(id)
                }).or_else(|| match &self.business.page {
                    Page::Shortcut(name) => self.business.quick.iter().find(|q| q.name == *name).map(|q| q.id),
                    _ => None,
                });
                if let Some(id) = reload {
                    self.send(Cmd::Business(BusinessCmd::LoadQuickMessages(id)));
                }
            }
            BusinessEv::Links(list) => self.business.links = Some(list),
            BusinessEv::ResolvedLink { chat, message } => {
                self.open_found_chat(chat);
                if !message.is_empty() {
                    self.draft = message;
                    self.draft_synced = self.draft.clone();
                    self.focus_composer();
                }
            }
            BusinessEv::Bots(list) => self.business.bots = Some(list),
        }
    }

    pub(super) fn open_business(&mut self) {
        self.business.page = Page::Main;
        self.send(Cmd::LoadProfile);
        // Our full info answers without Premium too; quick replies need it.
        self.send(Cmd::Business(BusinessCmd::Load));
        if self.profile.premium {
            self.load_quick_replies();
        }
    }

    fn load_quick_replies(&mut self) {
        self.business.quick_asked = true;
        self.send(Cmd::Business(BusinessCmd::LoadQuickReplies));
    }

    fn open_business_page(&mut self, page: Page) {
        let b = &mut self.business;
        b.armed = None;
        b.new_name.clear();
        b.picker = (false, String::new());
        b.exclude_picker = (false, String::new());
        match &page {
            Page::Location => b.location = None,
            Page::Intro => b.intro = None,
            Page::Hours => b.hours = None,
            Page::Greeting | Page::Away => {
                b.greeting = None;
                b.away = None;
                self.load_quick_replies();
            }
            Page::Links => {
                b.link_edit = None;
                b.link_open = None;
                self.send(Cmd::Business(BusinessCmd::LoadLinks));
            }
            Page::Bots => self.send(Cmd::Business(BusinessCmd::LoadBots)),
            Page::Bot(_) => b.bot_edit = None,
            Page::Replies => self.load_quick_replies(),
            Page::Shortcut(name) => {
                self.business.shortcut = messages::ShortcutEdit::named(name);
                if let Some(q) = self.business.quick.iter().find(|q| &q.name == name) {
                    let id = q.id;
                    self.send(Cmd::Business(BusinessCmd::LoadQuickMessages(id)));
                }
            }
            Page::Main => {}
        }
        self.business.page = page;
    }

    /// The title of the settings window while the section is open.
    pub(super) fn business_title(&self) -> String {
        match &self.business.page {
            Page::Shortcut(name) => format!("/{name}"),
            Page::Bot(id) => self.business.bots.iter().flatten().find(|b| b.id == *id).map(|b| b.name.clone()).unwrap_or_else(|| l!("Чат-бот", "Chatbot").to_owned()),
            page => features().into_iter().find(|f| &f.page == page).map_or(l!("Telegram Business", "Telegram Business"), |f| f.title).to_owned(),
        }
    }

    /// Back from an inner page; `false` when already on the section's first page.
    pub(super) fn business_back(&mut self) -> bool {
        let to = match &self.business.page {
            Page::Main => return false,
            Page::Shortcut(name) if name == messages::GREETING => Page::Greeting,
            Page::Shortcut(name) if name == messages::AWAY => Page::Away,
            Page::Shortcut(_) => Page::Replies,
            Page::Bot(_) => Page::Bots,
            _ => Page::Main,
        };
        self.open_business_page(to);
        true
    }

    pub(super) fn business_page(&mut self, ui: &mut Ui) {
        let page = self.business.page.clone();
        egui::ScrollArea::vertical().id_salt(("business", self.business_title())).auto_shrink(false).show(ui, |ui| match page {
            Page::Main => self.business_main(ui),
            Page::Location => self.location_page(ui),
            Page::Hours => self.hours_page(ui),
            Page::Replies => self.replies_page(ui),
            Page::Shortcut(name) => self.shortcut_page(ui, &name),
            Page::Greeting => self.greeting_page(ui),
            Page::Away => self.away_page(ui),
            Page::Bots => self.bots_page(ui),
            Page::Bot(id) => self.bot_page(ui, id),
            Page::Links => self.chat_links_page(ui),
            Page::Intro => self.intro_page(ui),
        });
    }

    fn intro_page(&mut self, ui: &mut Ui) {
        let Some(saved) = self.business.my.as_ref().map(|m| m.intro.clone().unwrap_or_default()) else {
            ui.add(egui::Spinner::new().color(ink_dim()));
            return;
        };
        let has_saved = self.business.my.as_ref().and_then(|m| m.intro.as_ref()).is_some();
        let draft = self.business.intro.get_or_insert_with(|| IntroDraft {
            title: saved.title.clone(),
            description: saved.description.clone(),
            sticker: saved.sticker.clone(),
            picker_open: false,
        });
        hint(ui, l!("Замість стандартного «Немає повідомлень» нові клієнти побачать це, перш ніж написати вам.", "Instead of the default \"No messages here yet\", new customers see this before they write to you."));
        ui.add_space(8.0);
        field(ui, &mut draft.title, l!("Заголовок", "Title"));
        if draft.title.chars().count() > INTRO_TITLE_MAX {
            draft.title = draft.title.chars().take(INTRO_TITLE_MAX).collect();
        }
        ui.add_space(6.0);
        field(ui, &mut draft.description, l!("Текст", "Message"));
        if draft.description.chars().count() > INTRO_TEXT_MAX {
            draft.description = draft.description.chars().take(INTRO_TEXT_MAX).collect();
        }
        ui.add_space(8.0);
        section_title(ui, l!("Стікер", "Sticker"));
        let mut load_picker = false;
        ui.horizontal(|ui| {
            let slot = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover()).0;
            glass::glass(ui.painter(), slot, Glass::tinted(14.0, ACCENT, 40));
            if let Some(s) = &draft.sticker {
                match self.textures.get(&ImgKey::Page(s.id)).or_else(|| self.textures.get(&ImgKey::Sticker(s.id))) {
                    Some(tex) => glass::image_contain(ui.painter(), slot.shrink(4.0), tex),
                    None if !s.emoji.is_empty() => {
                        ui.painter().text(slot.center(), Align2::CENTER_CENTER, &s.emoji, FontId::proportional(30.0), ink());
                    }
                    None => icons::draw(ui.painter(), Rect::from_center_size(slot.center(), vec2(24.0, 24.0)), Icon::Smile, ink_dim()),
                }
            } else {
                icons::draw(ui.painter(), Rect::from_center_size(slot.center(), vec2(24.0, 24.0)), Icon::Smile, ink_dim());
            }
            ui.vertical(|ui| {
                let pick_label = if draft.picker_open { l!("Сховати стікери", "Hide stickers") } else { l!("Обрати стікер", "Choose sticker") };
                let r = ui.allocate_exact_size(vec2(170.0, 32.0), Sense::hover()).0;
                if glass::button(ui, r, "intro-sticker-pick", pick_label, false, true).clicked() {
                    draft.picker_open = !draft.picker_open;
                    load_picker = draft.picker_open;
                }
                if draft.sticker.is_some() {
                    let r = ui.allocate_exact_size(vec2(170.0, 30.0), Sense::hover()).0;
                    if glass::tone_button(ui, r, "intro-sticker-clear", l!("Прибрати стікер", "Remove sticker"), glass::danger()).clicked() {
                        draft.sticker = None;
                    }
                }
            });
        });
        let picker_open = draft.picker_open;
        let (title, text, sticker) = (draft.title.trim().to_owned(), draft.description.trim().to_owned(), draft.sticker.clone());
        let mut chosen_sticker = None;
        if picker_open {
            if load_picker {
                self.request_stickers();
            }
            let candidates: Vec<(i64, String)> = self.stickers.sets.iter().flat_map(|s| s.stickers.iter().cloned()).take(24).collect();
            self.want_sticker_thumbs(candidates.iter().map(|(id, _)| *id));
            ui.add_space(6.0);
            if candidates.is_empty() {
                hint(ui, l!("Завантаження стікерів…", "Loading stickers…"));
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    for (sid, emoji) in candidates {
                        let (cell, resp) = ui.allocate_exact_size(vec2(48.0, 48.0), Sense::click());
                        let selected = sticker.as_ref().is_some_and(|s| s.id == sid);
                        if selected || resp.hovered() {
                            ui.painter().rect_filled(cell, 10.0, glass::veil(if selected { 38 } else { 18 }));
                        }
                        match self.textures.get(&ImgKey::Sticker(sid)) {
                            Some(t) => glass::image_contain(ui.painter(), cell.shrink(4.0), t),
                            None => drop(ui.painter().text(cell.center(), Align2::CENTER_CENTER, &emoji, FontId::proportional(24.0), ink())),
                        }
                        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            chosen_sticker = Some(IntroSticker { id: sid, access_hash: 0, file_reference: Vec::new(), emoji });
                        }
                    }
                });
            }
        }
        if let Some(s) = chosen_sticker
            && let Some(d) = &mut self.business.intro
        {
            d.sticker = Some(s);
            d.picker_open = false;
        }
        ui.add_space(8.0);
        let cur_sticker = self.business.intro.as_ref().and_then(|d| d.sticker.clone());
        let saved_sid = saved.sticker.as_ref().map(|s| s.id);
        let cur_sid = cur_sticker.as_ref().map(|s| s.id);
        let changed = (title.as_str(), text.as_str(), cur_sid) != (saved.title.as_str(), saved.description.as_str(), saved_sid);
        let non_empty = !(title.is_empty() && text.is_empty() && cur_sticker.is_none()) && (cur_sticker.is_some() || (!title.is_empty() && !text.is_empty()));
        let mut cmd = None;
        if wide_button(ui, "business-intro-save", l!("Зберегти", "Save"), true, changed && non_empty) {
            cmd = Some(BusinessCmd::SetIntro(Some(Intro { title, description: text, sticker: cur_sticker })));
        }
        if has_saved {
            ui.add_space(6.0);
            if info::danger_row(ui, l!("Прибрати вітальну сторінку", "Remove Intro")).clicked() {
                self.business.intro = Some(IntroDraft { title: String::new(), description: String::new(), sticker: None, picker_open: false });
                cmd = Some(BusinessCmd::SetIntro(None));
            }
        }
        if let Some(cmd) = cmd {
            self.send(Cmd::Business(cmd));
        }
    }

    fn business_main(&mut self, ui: &mut Ui) {
        let premium = self.profile.premium;
        ui.add_space(8.0);
        let (top, _) = ui.allocate_exact_size(vec2(ui.available_width(), 74.0), Sense::hover());
        let badge = Rect::from_center_size(pos2(top.center().x, top.top() + 30.0), vec2(56.0, 56.0));
        glass::glass(ui.painter(), badge, Glass::tinted(28.0, ACCENT, 150));
        icons::draw(ui.painter(), Rect::from_center_size(badge.center(), vec2(30.0, 30.0)), Icon::Briefcase, ink());
        ui.vertical_centered(|ui| {
            ui.label(egui::RichText::new("Telegram Business").size(20.0).color(ink()));
            let sub = if premium {
                l!("Розвивайте свій бізнес з цими ексклюзивними можливостями.", "Boost your business with these exclusive features.")
            } else {
                l!("Перетворіть свій акаунт на сторінку бізнесу з цими можливостями. Вони доступні з Telegram Premium.", "Turn your account into a business page with these additional features. They are available with Telegram Premium.")
            };
            ui.add(egui::Label::new(egui::RichText::new(sub).color(ink_dim()).size(13.0)).wrap());
        });
        ui.add_space(10.0);
        let mut open = None;
        for f in features() {
            if feature_row(ui, f.icon, f.title, f.about, premium).clicked() {
                open = Some(f.page);
            }
        }
        ui.add_space(10.0);
        if !premium {
            if wide_button(ui, "business-premium", l!("Підписатися на Telegram Premium", "Subscribe to Telegram Premium"), true, true) {
                self.open_link("https://t.me/PremiumBot");
            }
            ui.add_space(6.0);
            hint(ui, l!("Відкриється @PremiumBot, через який оформлюється підписка.", "Opens @PremiumBot, where the subscription is bought."));
        }
        if let Some(page) = open {
            self.open_business_page(page);
        }
    }

    fn location_page(&mut self, ui: &mut Ui) {
        let Some(saved) = self.business.my.as_ref().map(|m| (m.address.clone(), m.geo)) else {
            ui.add(egui::Spinner::new().color(ink_dim()));
            return;
        };
        let draft = self.business.location.get_or_insert_with(|| {
            let (lat, lon) = saved.1.map(|(a, b)| (format!("{a:.5}"), format!("{b:.5}"))).unwrap_or_default();
            (saved.0.clone(), lat, lon)
        });
        hint(ui, l!("Якщо у вас є магазин чи офіс, куди можуть прийти клієнти, вкажіть його адресу.", "If you have a physical store that customers can visit, share its location."));
        ui.add_space(8.0);
        field(ui, &mut draft.0, l!("Введіть адресу", "Enter Address"));
        if draft.0.chars().count() > ADDRESS_MAX {
            draft.0 = draft.0.chars().take(ADDRESS_MAX).collect();
        }
        ui.add_space(6.0);
        section_title(ui, l!("Точка на карті (необов'язково)", "Map point (optional)"));
        let has_geo = !draft.1.is_empty() || !draft.2.is_empty();
        ui.horizontal(|ui| {
            let extra = if has_geo { 44.0 } else { 0.0 };
            let fw = ((ui.available_width() - 8.0 - extra) / 2.0).max(80.0);
            let r1 = ui.allocate_exact_size(vec2(fw, 36.0), Sense::hover()).0;
            glass::text_field(ui, r1, &mut draft.1, l!("Широта", "Latitude"), false);
            let r2 = ui.allocate_exact_size(vec2(fw, 36.0), Sense::hover()).0;
            glass::text_field(ui, r2, &mut draft.2, l!("Довгота", "Longitude"), false);
            if has_geo {
                let cr = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::hover()).0;
                if glass::icon_button(ui, cr, "business-geo-clear", Icon::Close, false, true).on_hover_text(l!("Очистити", "Clear")).clicked() {
                    draft.1.clear();
                    draft.2.clear();
                }
            }
        });
        let geo_res = parse_geo(&draft.1, &draft.2);
        if let Err(err) = geo_res {
            ui.label(egui::RichText::new(err).color(glass::danger()).size(12.5));
        }
        ui.add_space(8.0);
        let address = draft.0.trim().to_owned();
        let geo = geo_res.ok().flatten();
        let changed = (address.as_str(), geo) != (saved.0.as_str(), saved.1);
        let mut cmd = None;
        if wide_button(ui, "business-location-save", l!("Зберегти", "Save"), true, changed && !address.is_empty() && geo_res.is_ok()) {
            cmd = Some(BusinessCmd::SetLocation { address, geo });
        }
        if !saved.0.is_empty() || saved.1.is_some() {
            ui.add_space(6.0);
            if info::danger_row(ui, l!("Видалити розташування", "Remove Location")).clicked() {
                self.business.location = Some((String::new(), String::new(), String::new()));
                cmd = Some(BusinessCmd::SetLocation { address: String::new(), geo: None });
            }
        }
        if let Some(cmd) = cmd {
            self.send(Cmd::Business(cmd));
        }
    }

    /// Address, map coordinates (returns a map URL on click), and opening hours in a business's profile.
    pub(super) fn business_rows(&self, ui: &mut Ui, info: &BusinessInfo) -> Option<String> {
        let mut open_url = None;
        if !info.address.is_empty() && info::info_row(ui, Icon::Location, &info.address, l!("Розташування", "Location")).clicked() {
            ui.ctx().copy_text(info.address.clone());
        }
        if let Some((lat, lon)) = info.geo {
            let coords = format!("{lat:.5}, {lon:.5}");
            if info::info_row(ui, Icon::Globe, &coords, l!("Відкрити на карті", "Open on map")).clicked() {
                open_url = Some(format!("https://maps.google.com/?q={lat},{lon}"));
            }
        }
        if let Some(h) = &info.hours {
            hours::profile_hours(ui, h, info.offset);
        }
        open_url
    }

    /// Stores or clears a user's business intro when `Ev::ChatDetails` arrives.
    pub(super) fn record_business_intro(&mut self, peer: PeerId, info: Option<&BusinessInfo>) {
        match info.and_then(|b| b.intro.clone()) {
            Some(intro) => drop(self.business.intros.insert(peer, intro)),
            None => drop(self.business.intros.remove(&peer)),
        }
    }

    /// Renders a centered glass intro card on an empty private chat; requests `LoadChatInfo` once.
    pub(super) fn business_intro_card(&mut self, ui: &mut Ui, peer: PeerId) -> bool {
        if self.business.intro_asked.insert(peer) {
            self.send(Cmd::LoadChatInfo(peer));
        }
        let Some(intro) = self.business.intros.get(&peer).cloned() else { return false };
        ui.add_space(48.0);
        ui.vertical_centered(|ui| {
            let w = (ui.available_width() - 48.0).clamp(220.0, 340.0);
            let title_g = ui.painter().layout(intro.title.clone(), FontId::new(17.0, egui::FontFamily::Name(format::BOLD.into())), ink(), w - 36.0);
            let desc_g = ui.painter().layout(intro.description.clone(), FontId::proportional(14.0), ink_dim(), w - 36.0);
            let top_h = if intro.sticker.is_some() { 96.0 } else { 52.0 };
            let h = top_h + title_g.size().y + if intro.description.is_empty() { 0.0 } else { 8.0 + desc_g.size().y } + 36.0;
            let (card, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
            let p = ui.painter();
            glass::glass(p, card, Glass::panel(24.0));
            let mut y = card.top() + 20.0;
            match &intro.sticker {
                Some(s) => {
                    let slot = Rect::from_center_size(pos2(card.center().x, y + 40.0), vec2(80.0, 80.0));
                    match self.textures.get(&ImgKey::Page(s.id)).or_else(|| self.textures.get(&ImgKey::Sticker(s.id))) {
                        Some(tex) => glass::image_contain(p, slot, tex),
                        None if !s.emoji.is_empty() => drop(p.text(slot.center(), Align2::CENTER_CENTER, &s.emoji, FontId::proportional(52.0), ink())),
                        None => icons::draw(p, Rect::from_center_size(slot.center(), vec2(36.0, 36.0)), Icon::Hand, ACCENT),
                    }
                    y += 92.0;
                }
                None => {
                    let badge = Rect::from_center_size(pos2(card.center().x, y + 20.0), vec2(40.0, 40.0));
                    glass::glass(p, badge, Glass::tinted(20.0, ACCENT, 110));
                    icons::draw(p, Rect::from_center_size(badge.center(), vec2(20.0, 20.0)), Icon::Hand, ink());
                    y += 50.0;
                }
            }
            if !intro.title.is_empty() {
                p.galley(pos2(card.center().x - title_g.size().x / 2.0, y), title_g.clone(), ink());
                y += title_g.size().y + 8.0;
            }
            if !intro.description.is_empty() {
                p.galley(pos2(card.center().x - desc_g.size().x / 2.0, y), desc_g, ink_dim());
            }
        });
        true
    }

    /// Quick replies matching what follows "/" in a private chat; asks for them once.
    pub(super) fn quick_reply_items(&mut self, query: &str) -> Vec<QuickReply> {
        if !self.profile.premium {
            return Vec::new();
        }
        if !self.business.quick_asked {
            self.load_quick_replies();
        }
        let q = query.to_lowercase();
        self.business.quick.iter().filter(|r| r.name.to_lowercase().starts_with(&q)).cloned().collect()
    }

    /// Matching quick reply id when `text` is a bare `/<shortcut>` typed without using the popup.
    pub(super) fn quick_reply_match(&self, text: &str) -> Option<i32> {
        let name = quick_reply_name(text)?;
        self.business.quick.iter().find(|r| r.name.eq_ignore_ascii_case(name)).map(|r| r.id)
    }

    pub(super) fn send_quick_reply(&mut self, peer: PeerId, shortcut: i32) {
        self.draft.clear();
        self.send(Cmd::Business(BusinessCmd::SendQuickReply { peer, shortcut }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_and_overnight() {
        // Monday 9–18, Friday 22:00 – Saturday 02:00, Sunday all day running into Monday 01:00.
        let weekly = normalized(vec![(9 * 60, 18 * 60), (4 * DAY + 22 * 60, 5 * DAY + 2 * 60), (6 * DAY, WEEK), (0, 60)]);
        assert_eq!(weekly, vec![(9 * 60, 18 * 60), (4 * DAY + 22 * 60, 5 * DAY + 2 * 60), (6 * DAY, WEEK + 60)]);
        let lines = day_lines(&weekly);
        assert_eq!(lines[0], vec![Line::Range(0, 60), Line::Range(9 * 60, 18 * 60)]);
        assert_eq!(lines[4], vec![Line::Range(22 * 60, DAY + 2 * 60)]);
        assert!(lines[5].is_empty());
        assert_eq!(lines[6], vec![Line::FullDay]);
        assert_eq!(clock_text(DAY), "24:00");
        assert_eq!(clock_text(DAY + 90), "01:30");
    }

    #[test]
    fn geo_coords() {
        assert_eq!(parse_geo("", ""), Ok(None));
        assert_eq!(parse_geo(" 50.4501 ", "30.5234"), Ok(Some((50.4501, 30.5234))));
        assert!(parse_geo("50.45", "").is_err());
        assert!(parse_geo("91", "30").is_err());
        assert!(parse_geo("50", "181").is_err());
        assert!(parse_geo("abc", "30").is_err());
    }

    #[test]
    fn shortcut_matching() {
        assert_eq!(quick_reply_name("/hello"), Some("hello"));
        assert_eq!(quick_reply_name("  /prices  "), Some("prices"));
        assert_eq!(quick_reply_name("/"), None);
        assert_eq!(quick_reply_name("/hello world"), None);
        assert_eq!(quick_reply_name("hello"), None);
        let list = [QuickReply { id: 7, name: "Hello".into(), top: String::new(), count: 1 }];
        let found = quick_reply_name("/hello").and_then(|n| list.iter().find(|r| r.name.eq_ignore_ascii_case(n)).map(|r| r.id));
        assert_eq!(found, Some(7));
    }
}
