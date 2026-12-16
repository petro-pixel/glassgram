//! Vector icons on a 24×24 grid, anti-aliased by egui's tessellator (unlike emoji from the raster atlas).
//! Outline icons are Lucide SVG files in `assets/icons/` (https://lucide.dev, ISC licence, see
//! `LUCIDE-LICENSE.txt` there): the same grid, stroke and round caps as our design code.
//! A new icon: drop its SVG into `assets/icons/` and add a variant with an `svg()` arm.
//! Filled media controls are our own.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, Vec2, pos2, vec2};
use kurbo::{PathEl, Shape as _};

use crate::i18n::l;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Icon {
    Send,
    Check,
    Close,
    Search,
    Reload,
    Power,
    Attach,
    Smile,
    Reply,
    Pencil,
    Pin,
    Muted,
    Channel,
    Bot,
    File,
    Camera,
    Bookmark,
    Forward,
    Trash,
    Tag,
    Copy,
    Download,
    Clock,
    Location,
    ChevronLeft,
    ChevronRight,
    Bell,
    Play,
    Pause,
    Mic,
    Stop,
    Gear,
    Lock,
    ChevronDown,
    ChevronUp,
    /// Mention "@".
    At,
    /// Reaction.
    Heart,
    /// Views.
    Eye,
    /// List (all pinned).
    List,
    Link,
    Bold,
    Italic,
    Underline,
    Strike,
    Code,
    EyeOff,
    Quote,
    ClearFormat,
    /// Bot command menu: a slash in a square.
    Commands,
    Info,
    Phone,
    User,
    Chat,
    Folder,
    Globe,
    Laptop,
    /// Speech bubble for "All chats".
    Chats,
    Users,
    Archive,
    PinOff,
    BellOff,
    CheckCheck,
    /// Mark as unread: a bubble with a dot.
    MarkUnread,
    Unarchive,
    /// Export chat history.
    Export,
    Video,
    LockOpen,
    Plus,
    FolderPlus,
    /// Selection mode.
    Select,
    /// Open in the external player.
    PlayCircle,
    Flag,
    Calendar,
    Translate,
    /// AI summary.
    Sparkles,
    ThumbsUp,
    ThumbsDown,
    Poll,
    /// Checklist.
    Todo,
    Cake,
    Megaphone,
    /// Favourite stickers.
    Star,
    Volume,
    /// Previous track.
    SkipBack,
    /// Next track.
    SkipForward,
    /// Repeat the queue.
    Repeat,
    /// Repeat one track.
    RepeatOne,
    Shuffle,
    Music,
    /// Enter full screen.
    Maximize,
    /// Leave full screen.
    Minimize,
    /// Picture-in-picture.
    Pip,
    QrCode,
    Image,
    /// Outgoing call.
    ArrowUpRight,
    /// Incoming or missed call.
    ArrowDownLeft,
    /// Photo editor: rotate left, mirror, crop, draw, text, undo.
    RotateCcw,
    Flip,
    Crop,
    Brush,
    Text,
    Undo,
    /// Photo editor: the blur brush, the eraser, trimming a clip.
    Blur,
    Eraser,
    Scissors,
    /// Channel boosts.
    Zap,
    /// Statistics.
    Chart,
    /// Login email and passkeys.
    Mail,
    KeyRound,
    /// Telegram Business: the section, greeting and away messages.
    Briefcase,
    Hand,
    Moon,
    /// Quick day/night theme toggle.
    Sun,
}

/// The Lucide SVG file of an icon; `None` for our own filled icons.
fn svg(icon: Icon) -> Option<&'static str> {
    Some(match icon {
        Icon::Check => include_str!("../assets/icons/check.svg"),
        Icon::Close => include_str!("../assets/icons/x.svg"),
        Icon::Search => include_str!("../assets/icons/search.svg"),
        Icon::Reload => include_str!("../assets/icons/refresh-cw.svg"),
        Icon::Power => include_str!("../assets/icons/power.svg"),
        Icon::Attach => include_str!("../assets/icons/paperclip.svg"),
        Icon::Smile => include_str!("../assets/icons/smile.svg"),
        Icon::Reply => include_str!("../assets/icons/reply.svg"),
        Icon::Forward => include_str!("../assets/icons/forward.svg"),
        Icon::Pencil => include_str!("../assets/icons/pencil.svg"),
        Icon::Pin => include_str!("../assets/icons/pin.svg"),
        Icon::Muted => include_str!("../assets/icons/volume-x.svg"),
        Icon::Channel => include_str!("../assets/icons/megaphone.svg"),
        Icon::Bot => include_str!("../assets/icons/bot.svg"),
        Icon::File => include_str!("../assets/icons/file.svg"),
        Icon::Camera => include_str!("../assets/icons/camera.svg"),
        Icon::Bookmark => include_str!("../assets/icons/bookmark.svg"),
        Icon::Trash => include_str!("../assets/icons/trash-2.svg"),
        Icon::Tag => include_str!("../assets/icons/tag.svg"),
        Icon::Copy => include_str!("../assets/icons/copy.svg"),
        Icon::Download => include_str!("../assets/icons/download.svg"),
        Icon::Clock => include_str!("../assets/icons/clock.svg"),
        Icon::Location => include_str!("../assets/icons/map-pin.svg"),
        Icon::ChevronLeft => include_str!("../assets/icons/chevron-left.svg"),
        Icon::ChevronRight => include_str!("../assets/icons/chevron-right.svg"),
        Icon::ChevronDown => include_str!("../assets/icons/chevron-down.svg"),
        Icon::ChevronUp => include_str!("../assets/icons/chevron-up.svg"),
        Icon::Bell => include_str!("../assets/icons/bell.svg"),
        Icon::Mic => include_str!("../assets/icons/mic.svg"),
        Icon::Gear => include_str!("../assets/icons/settings.svg"),
        Icon::Lock => include_str!("../assets/icons/lock.svg"),
        Icon::At => include_str!("../assets/icons/at-sign.svg"),
        Icon::Heart => include_str!("../assets/icons/heart.svg"),
        Icon::Eye => include_str!("../assets/icons/eye.svg"),
        Icon::List => include_str!("../assets/icons/list.svg"),
        Icon::Link => include_str!("../assets/icons/link.svg"),
        Icon::Bold => include_str!("../assets/icons/bold.svg"),
        Icon::Italic => include_str!("../assets/icons/italic.svg"),
        Icon::Underline => include_str!("../assets/icons/underline.svg"),
        Icon::Quote => include_str!("../assets/icons/quote.svg"),
        Icon::Strike => include_str!("../assets/icons/strikethrough.svg"),
        Icon::Code => include_str!("../assets/icons/code.svg"),
        Icon::EyeOff => include_str!("../assets/icons/eye-off.svg"),
        Icon::ClearFormat => include_str!("../assets/icons/remove-formatting.svg"),
        Icon::Commands => include_str!("../assets/icons/square-slash.svg"),
        Icon::Info => include_str!("../assets/icons/info.svg"),
        Icon::Phone => include_str!("../assets/icons/phone.svg"),
        Icon::User => include_str!("../assets/icons/user.svg"),
        Icon::Chat => include_str!("../assets/icons/message-circle.svg"),
        Icon::Folder => include_str!("../assets/icons/folder.svg"),
        Icon::Globe => include_str!("../assets/icons/globe.svg"),
        Icon::Laptop => include_str!("../assets/icons/laptop.svg"),
        Icon::Chats => include_str!("../assets/icons/messages-square.svg"),
        Icon::Users => include_str!("../assets/icons/users.svg"),
        Icon::Archive => include_str!("../assets/icons/archive.svg"),
        Icon::PinOff => include_str!("../assets/icons/pin-off.svg"),
        Icon::BellOff => include_str!("../assets/icons/bell-off.svg"),
        Icon::CheckCheck => include_str!("../assets/icons/check-check.svg"),
        Icon::MarkUnread => include_str!("../assets/icons/message-square-dot.svg"),
        Icon::Unarchive => include_str!("../assets/icons/archive-restore.svg"),
        Icon::Export => include_str!("../assets/icons/upload.svg"),
        Icon::Video => include_str!("../assets/icons/video.svg"),
        Icon::LockOpen => include_str!("../assets/icons/lock-open.svg"),
        Icon::Plus => include_str!("../assets/icons/plus.svg"),
        Icon::FolderPlus => include_str!("../assets/icons/folder-plus.svg"),
        Icon::Select => include_str!("../assets/icons/square-check-big.svg"),
        Icon::PlayCircle => include_str!("../assets/icons/circle-play.svg"),
        Icon::Flag => include_str!("../assets/icons/flag.svg"),
        Icon::Calendar => include_str!("../assets/icons/calendar.svg"),
        Icon::Translate => include_str!("../assets/icons/languages.svg"),
        Icon::Sparkles => include_str!("../assets/icons/sparkles.svg"),
        Icon::ThumbsUp => include_str!("../assets/icons/thumbs-up.svg"),
        Icon::ThumbsDown => include_str!("../assets/icons/thumbs-down.svg"),
        Icon::Poll => include_str!("../assets/icons/chart-bar.svg"),
        Icon::Chart => include_str!("../assets/icons/chart-line.svg"),
        Icon::Mail => include_str!("../assets/icons/mail.svg"),
        Icon::KeyRound => include_str!("../assets/icons/key-round.svg"),
        Icon::Todo => include_str!("../assets/icons/list-todo.svg"),
        Icon::Cake => include_str!("../assets/icons/cake.svg"),
        Icon::Megaphone => include_str!("../assets/icons/megaphone.svg"),
        Icon::Star => include_str!("../assets/icons/star.svg"),
        Icon::Volume => include_str!("../assets/icons/volume-2.svg"),
        Icon::SkipBack => include_str!("../assets/icons/skip-back.svg"),
        Icon::SkipForward => include_str!("../assets/icons/skip-forward.svg"),
        Icon::Repeat => include_str!("../assets/icons/repeat.svg"),
        Icon::RepeatOne => include_str!("../assets/icons/repeat-1.svg"),
        Icon::Shuffle => include_str!("../assets/icons/shuffle.svg"),
        Icon::Music => include_str!("../assets/icons/music.svg"),
        Icon::Maximize => include_str!("../assets/icons/maximize.svg"),
        Icon::Minimize => include_str!("../assets/icons/minimize.svg"),
        Icon::Pip => include_str!("../assets/icons/picture-in-picture-2.svg"),
        Icon::QrCode => include_str!("../assets/icons/qr-code.svg"),
        Icon::Image => include_str!("../assets/icons/image.svg"),
        Icon::ArrowUpRight => include_str!("../assets/icons/arrow-up-right.svg"),
        Icon::ArrowDownLeft => include_str!("../assets/icons/arrow-down-left.svg"),
        Icon::RotateCcw => include_str!("../assets/icons/rotate-ccw.svg"),
        Icon::Flip => include_str!("../assets/icons/flip-horizontal-2.svg"),
        Icon::Blur => include_str!("../assets/icons/droplets.svg"),
        Icon::Eraser => include_str!("../assets/icons/eraser.svg"),
        Icon::Scissors => include_str!("../assets/icons/scissors.svg"),
        Icon::Crop => include_str!("../assets/icons/crop.svg"),
        Icon::Brush => include_str!("../assets/icons/brush.svg"),
        Icon::Text => include_str!("../assets/icons/type.svg"),
        Icon::Undo => include_str!("../assets/icons/undo-2.svg"),
        Icon::Zap => include_str!("../assets/icons/zap.svg"),
        Icon::Briefcase => include_str!("../assets/icons/briefcase.svg"),
        Icon::Hand => include_str!("../assets/icons/hand.svg"),
        Icon::Moon => include_str!("../assets/icons/moon.svg"),
        Icon::Sun => include_str!("../assets/icons/sun.svg"),
        Icon::Send | Icon::Play | Icon::Pause | Icon::Stop => return None,
    })
}

/// A flattened subpath in grid coordinates.
struct Sub {
    pts: Vec<Pos2>,
    closed: bool,
}

/// Curves are flattened once per icon: icons are drawn every frame.
fn shapes(icon: Icon) -> &'static [Sub] {
    static CACHE: OnceLock<Mutex<HashMap<Icon, &'static [Sub]>>> = OnceLock::new();
    let mut cache = CACHE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    cache.entry(icon).or_insert_with(|| {
        let subs = svg(icon).map(parse_svg).unwrap_or_default();
        // A few dozen icons for the whole run: leaking keeps the cache free of lifetimes.
        Vec::leak(subs)
    })
}

/// The shapes of a Lucide SVG: `path`, `circle`, `ellipse`, `rect`, `line`, `polyline`, `polygon`.
fn parse_svg(text: &str) -> Vec<Sub> {
    let Ok(doc) = roxmltree::Document::parse(text) else { return Vec::new() };
    let mut subs = Vec::new();
    for n in doc.root_element().children().filter(|n| n.is_element()) {
        let num = |k: &str| n.attribute(k).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
        let path = match n.tag_name().name() {
            "path" => n.attribute("d").and_then(|d| kurbo::BezPath::from_svg(d).ok()),
            "circle" => Some(kurbo::Circle::new((num("cx"), num("cy")), num("r")).to_path(0.01)),
            "ellipse" => Some(kurbo::Ellipse::new((num("cx"), num("cy")), (num("rx"), num("ry")), 0.0).to_path(0.01)),
            "rect" => {
                let r = kurbo::Rect::new(num("x"), num("y"), num("x") + num("width"), num("y") + num("height"));
                Some(r.to_rounded_rect(num("rx").max(num("ry"))).to_path(0.01))
            }
            "line" => Some(kurbo::Line::new((num("x1"), num("y1")), (num("x2"), num("y2"))).to_path(0.01)),
            tag @ ("polyline" | "polygon") => {
                let v: Vec<f64> = n.attribute("points").unwrap_or_default().split([' ', ',']).filter_map(|x| x.parse().ok()).collect();
                let mut p = kurbo::BezPath::new();
                for (i, xy) in v.chunks_exact(2).enumerate() {
                    if i == 0 { p.move_to((xy[0], xy[1])) } else { p.line_to((xy[0], xy[1])) }
                }
                if tag == "polygon" {
                    p.close_path();
                }
                Some(p)
            }
            _ => None,
        };
        subs.extend(path.map(|p| flatten(&p)).unwrap_or_default());
    }
    subs
}

fn flatten(path: &kurbo::BezPath) -> Vec<Sub> {
    let mut subs: Vec<Sub> = Vec::new();
    let p = |pt: kurbo::Point| pos2(pt.x as f32, pt.y as f32);
    kurbo::flatten(path.iter(), 0.02, |el| match el {
        PathEl::MoveTo(pt) => subs.push(Sub { pts: vec![p(pt)], closed: false }),
        PathEl::LineTo(pt) => {
            if let Some(s) = subs.last_mut() {
                s.pts.push(p(pt));
            }
        }
        PathEl::ClosePath => {
            if let Some(s) = subs.last_mut() {
                s.closed = true;
                // The closing point repeats the first one; a closed line joins them itself.
                if s.pts.len() > 2 && s.pts.first().zip(s.pts.last()).is_some_and(|(a, b)| a.distance(*b) < 0.01) {
                    s.pts.pop();
                }
            }
        }
        _ => {}
    });
    subs
}

/// What a button with this icon does, for screen readers (an icon-only button has no text of its own).
pub fn name(icon: Icon) -> &'static str {
    match icon {
        Icon::Send => l!("Надіслати", "Send"),
        Icon::Check => l!("Готово", "Done"),
        Icon::Close => l!("Закрити", "Close"),
        Icon::Search => l!("Пошук", "Search"),
        Icon::Reload => l!("Оновити", "Reload"),
        Icon::Power => l!("Вийти", "Log out"),
        Icon::Attach => l!("Прикріпити", "Attach"),
        Icon::Smile => l!("Емодзі та стікери", "Emoji and stickers"),
        Icon::Reply => l!("Відповісти", "Reply"),
        Icon::Pencil => l!("Редагувати", "Edit"),
        Icon::Pin => l!("Закріпити", "Pin"),
        Icon::Muted => l!("Без звуку", "Muted"),
        Icon::Channel => l!("Канал", "Channel"),
        Icon::Bot => l!("Бот", "Bot"),
        Icon::File => l!("Файл", "File"),
        Icon::Camera => l!("Камера", "Camera"),
        Icon::Bookmark => l!("Збережені", "Saved Messages"),
        Icon::Forward => l!("Переслати", "Forward"),
        Icon::Trash => l!("Видалити", "Delete"),
        Icon::Tag => l!("Тег", "Tag"),
        Icon::Copy => l!("Копіювати", "Copy"),
        Icon::Download => l!("Завантажити", "Download"),
        Icon::Clock => l!("Відкладені", "Scheduled"),
        Icon::Location => l!("Місце", "Location"),
        Icon::ChevronLeft => l!("Назад", "Back"),
        Icon::ChevronRight => l!("Далі", "Next"),
        Icon::Bell => l!("Сповіщення", "Notifications"),
        Icon::Play => l!("Відтворити", "Play"),
        Icon::Pause => l!("Пауза", "Pause"),
        Icon::Mic => l!("Голосове повідомлення", "Voice message"),
        Icon::Stop => l!("Зупинити", "Stop"),
        Icon::Gear => l!("Налаштування", "Settings"),
        Icon::Lock => l!("Заблокувати", "Lock"),
        Icon::ChevronDown => l!("Вниз", "Down"),
        Icon::ChevronUp => l!("Вгору", "Up"),
        Icon::At => l!("Згадки", "Mentions"),
        Icon::Heart => l!("Реакції", "Reactions"),
        Icon::Eye => l!("Показати", "Show"),
        Icon::List => l!("Список", "List"),
        Icon::Link => l!("Посилання", "Link"),
        Icon::Bold => l!("Жирний", "Bold"),
        Icon::Italic => l!("Курсив", "Italic"),
        Icon::Underline => l!("Підкреслений", "Underline"),
        Icon::Quote => l!("Цитата", "Quote"),
        Icon::Strike => l!("Закреслений", "Strikethrough"),
        Icon::Code => l!("Моноширинний", "Monospace"),
        Icon::EyeOff => l!("Сховати", "Hide"),
        Icon::ClearFormat => l!("Прибрати форматування", "Clear formatting"),
        Icon::Commands => l!("Команди бота", "Bot commands"),
        Icon::Info => l!("Інформація", "Info"),
        Icon::Phone => l!("Телефон", "Phone"),
        Icon::User => l!("Профіль", "Profile"),
        Icon::Chat => l!("Чат", "Chat"),
        Icon::Folder => l!("Тека", "Folder"),
        Icon::Globe => l!("Мова", "Language"),
        Icon::Laptop => l!("Пристрої", "Devices"),
        Icon::Chats => l!("Чати", "Chats"),
        Icon::Users => l!("Контакти", "Contacts"),
        Icon::Archive => l!("Архів", "Archive"),
        Icon::PinOff => l!("Відкріпити", "Unpin"),
        Icon::BellOff => l!("Вимкнути сповіщення", "Mute"),
        Icon::CheckCheck => l!("Прочитано", "Read"),
        Icon::MarkUnread => l!("Позначити непрочитаним", "Mark as unread"),
        Icon::Unarchive => l!("Повернути з архіву", "Unarchive"),
        Icon::Export => l!("Експорт", "Export"),
        Icon::Video => l!("Відео", "Video"),
        Icon::LockOpen => l!("Розблокувати", "Unlock"),
        Icon::Plus => l!("Додати", "Add"),
        Icon::FolderPlus => l!("Нова тека", "New folder"),
        Icon::Select => l!("Вибрати", "Select"),
        Icon::PlayCircle => l!("Відтворити", "Play"),
        Icon::Flag => l!("Поскаржитися", "Report"),
        Icon::Calendar => l!("Перейти до дати", "Jump to date"),
        Icon::Translate => l!("Перекласти", "Translate"),
        Icon::Sparkles => l!("Ефекти", "Effects"),
        Icon::ThumbsUp => l!("Корисно", "Helpful"),
        Icon::ThumbsDown => l!("Некорисно", "Not helpful"),
        Icon::Poll => l!("Опитування", "Poll"),
        Icon::Todo => l!("Список завдань", "Checklist"),
        Icon::Cake => l!("День народження", "Birthday"),
        Icon::Megaphone => l!("Оголошення", "Announcement"),
        Icon::Star => l!("Зірки", "Stars"),
        Icon::Volume => l!("Гучність", "Volume"),
        Icon::SkipBack => l!("Попередній трек", "Previous track"),
        Icon::SkipForward => l!("Наступний трек", "Next track"),
        Icon::Repeat => l!("Повтор", "Repeat"),
        Icon::RepeatOne => l!("Повтор одного", "Repeat one"),
        Icon::Shuffle => l!("Перемішати", "Shuffle"),
        Icon::Music => l!("Музика", "Music"),
        Icon::Maximize => l!("На весь екран", "Full screen"),
        Icon::Minimize => l!("Вийти з повноекранного режиму", "Exit full screen"),
        Icon::Pip => l!("Картинка в картинці", "Picture in picture"),
        Icon::QrCode => l!("QR-код", "QR code"),
        Icon::Image => l!("Зображення", "Image"),
        Icon::ArrowUpRight => l!("Вихідний дзвінок", "Outgoing call"),
        Icon::ArrowDownLeft => l!("Вхідний дзвінок", "Incoming call"),
        Icon::RotateCcw => l!("Повернути", "Rotate"),
        Icon::Flip => l!("Віддзеркалити", "Flip"),
        Icon::Blur => l!("Розмиття", "Blur"),
        Icon::Eraser => l!("Гумка", "Eraser"),
        Icon::Scissors => l!("Тривалість", "Trim"),
        Icon::Crop => l!("Обрізати", "Crop"),
        Icon::Brush => l!("Малювати", "Draw"),
        Icon::Text => l!("Текст", "Text"),
        Icon::Undo => l!("Скасувати дію", "Undo"),
        Icon::Zap => l!("Підсилення", "Boosts"),
        Icon::Chart => l!("Статистика", "Statistics"),
        Icon::Mail => l!("Пошта", "Email"),
        Icon::KeyRound => l!("Ключ доступу", "Passkey"),
        Icon::Briefcase => l!("Telegram Business", "Telegram Business"),
        Icon::Hand => l!("Привітання", "Greeting"),
        Icon::Moon => l!("Відсутність", "Away"),
        Icon::Sun => l!("Тема", "Theme"),
    }
}

pub fn draw(p: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let side = rect.width().min(rect.height());
    let scale = side / 24.0;
    let origin = rect.center() - Vec2::splat(side / 2.0);
    let at = |x: f32, y: f32| origin + vec2(x, y) * scale;
    let fill = |xy: &[(f32, f32)]| {
        p.add(Shape::convex_polygon(xy.iter().map(|&(x, y)| at(x, y)).collect(), color, Stroke::NONE));
    };
    match icon {
        Icon::Send => {
            // Paper plane made of two convex halves.
            fill(&[(3.0, 3.5), (21.0, 12.0), (14.5, 12.0), (3.0, 10.2)]);
            fill(&[(3.0, 13.8), (14.5, 12.0), (21.0, 12.0), (3.0, 20.5)]);
        }
        Icon::Play => fill(&[(7.0, 4.5), (19.5, 12.0), (7.0, 19.5)]),
        Icon::Pause => {
            p.rect_filled(Rect::from_two_pos(at(6.5, 5.0), at(10.0, 19.0)), scale, color);
            p.rect_filled(Rect::from_two_pos(at(14.0, 5.0), at(17.5, 19.0)), scale, color);
        }
        Icon::Stop => {
            p.rect_filled(Rect::from_two_pos(at(6.0, 6.0), at(18.0, 18.0)), 2.5 * scale, color);
        }
        _ => {
            let w = (1.9 * scale).max(1.1);
            let stroke = Stroke::new(w, color);
            for s in shapes(icon) {
                let pts: Vec<Pos2> = s.pts.iter().map(|q| at(q.x, q.y)).collect();
                if s.closed {
                    p.add(Shape::closed_line(pts, stroke));
                    continue;
                }
                // egui has no round caps: a circle at each open end (and a lone dot for "h.01" segments).
                if let (Some(a), Some(b)) = (pts.first().copied(), pts.last().copied()) {
                    p.circle_filled(a, w / 2.0, color);
                    p.circle_filled(b, w / 2.0, color);
                }
                if pts.len() > 1 {
                    p.add(Shape::line(pts, stroke));
                }
            }
        }
    }
}

/// Read ticks next to the time: ✓ — sent, ✓✓ — read; `right` is the right edge at the text's mid-line.
/// Own small layout instead of the 24×24 grid: ticks must stay crisp next to an 11 pt font.
pub fn ticks(p: &Painter, right: Pos2, read: bool, color: Color32) {
    let stroke = Stroke::new(1.4, color);
    let check = |dx: f32| {
        let o = right + vec2(dx - 4.5, -1.0);
        p.add(Shape::line(vec![o + vec2(-4.0, 0.5), o + vec2(-1.2, 3.3), o + vec2(4.2, -3.2)], stroke));
    };
    check(0.0);
    if read {
        check(-4.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lucide_svgs_parse() {
        let all = [
            Icon::Check, Icon::Close, Icon::Search, Icon::Reload, Icon::Power, Icon::Attach, Icon::Smile, Icon::Reply, Icon::Pencil,
            Icon::Pin, Icon::Muted, Icon::Channel, Icon::Bot, Icon::File, Icon::Camera, Icon::Bookmark, Icon::Forward, Icon::Trash, Icon::Tag,
            Icon::Copy, Icon::Download, Icon::Clock, Icon::Location, Icon::ChevronLeft, Icon::ChevronRight, Icon::Bell, Icon::Mic,
            Icon::Gear, Icon::Lock, Icon::ChevronDown, Icon::ChevronUp, Icon::At, Icon::Heart, Icon::Eye, Icon::List, Icon::Link, Icon::Commands,
            Icon::Info, Icon::Phone, Icon::User, Icon::Chat, Icon::Folder, Icon::Globe, Icon::Laptop, Icon::Chats, Icon::Users,
            Icon::Archive, Icon::PinOff, Icon::BellOff, Icon::CheckCheck, Icon::MarkUnread, Icon::Unarchive, Icon::Export, Icon::Video, Icon::LockOpen, Icon::Plus, Icon::FolderPlus, Icon::Select, Icon::PlayCircle, Icon::Flag, Icon::Calendar, Icon::Translate, Icon::Poll, Icon::Todo, Icon::Cake, Icon::Megaphone, Icon::Star, Icon::Volume, Icon::Maximize, Icon::Minimize, Icon::Pip,
            Icon::SkipBack, Icon::SkipForward, Icon::Repeat, Icon::RepeatOne, Icon::Shuffle, Icon::Music, Icon::ArrowUpRight, Icon::ArrowDownLeft,
            Icon::Bold, Icon::Italic, Icon::Underline, Icon::Strike, Icon::Code, Icon::EyeOff, Icon::Quote, Icon::ClearFormat, Icon::Mail, Icon::KeyRound,
            Icon::Moon, Icon::Sun,
        ];
        for icon in all {
            let text = svg(icon).unwrap_or_else(|| panic!("{icon:?} has no SVG"));
            let elements = roxmltree::Document::parse(text).unwrap().root_element().children().filter(|n| n.is_element()).count();
            let subs = shapes(icon);
            assert!(subs.len() >= elements, "{icon:?}: every SVG element gives at least one subpath");
            // Everything stays on the 24×24 grid.
            assert!(subs.iter().flat_map(|s| &s.pts).all(|p| (-0.5..=24.5).contains(&p.x) && (-0.5..=24.5).contains(&p.y)), "{icon:?}");
        }
    }
}
