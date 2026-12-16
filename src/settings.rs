//! App settings: a simple `key=value` file in the data folder.

use crate::backend::{ChatKind, MediaInfo, MediaKind, data_dir};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Theme {
    /// Follow the system (light or dark desktop scheme).
    System,
    Dark,
    Light,
}

/// Auto-Night Mode, as in Telegram Desktop: switch between the day (light) and night (dark) themes
/// on their own. `Off` — the manual `Theme` decides; `System` — follow the desktop scheme; `Scheduled`
/// — dark inside the nightly window, light outside it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AutoNight {
    Off,
    System,
    Scheduled,
}

/// How tall chat list rows are.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Density {
    Compact,
    Standard,
    Large,
}

impl Density {
    pub fn row_h(self) -> f32 {
        match self {
            Density::Compact => 52.0,
            Density::Standard => 66.0,
            Density::Large => 76.0,
        }
    }

    pub fn avatar_r(self) -> f32 {
        match self {
            Density::Compact => 19.0,
            Density::Standard => 24.0,
            Density::Large => 28.0,
        }
    }

    /// Offsets of the title (up) and the preview (down) from the row's middle.
    pub fn lines(self) -> (f32, f32) {
        match self {
            Density::Compact => (19.0, 1.0),
            Density::Standard => (21.0, 3.0),
            Density::Large => (23.0, 5.0),
        }
    }

    fn code(self) -> &'static str {
        match self {
            Density::Compact => "compact",
            Density::Standard => "standard",
            Density::Large => "large",
        }
    }
}

/// What downloads on its own in one kind of chat.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct AutoKinds {
    pub photos: bool,
    /// Videos, GIFs and round videos up to `AutoDownload::video_mb`.
    pub videos: bool,
    /// Voice messages and music.
    pub audio: bool,
}

/// "Automatic media download", as in Telegram Desktop: by chat type, videos with a size limit.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct AutoDownload {
    pub private: AutoKinds,
    pub groups: AutoKinds,
    pub channels: AutoKinds,
    /// Largest video downloaded on its own, in MB; 0 — any size.
    pub video_mb: u32,
}

impl Default for AutoDownload {
    fn default() -> Self {
        let all = AutoKinds { photos: true, videos: true, audio: true };
        Self { private: all, groups: all, channels: all, video_mb: 10 }
    }
}

impl AutoDownload {
    pub fn kinds(&self, chat: ChatKind) -> AutoKinds {
        match chat {
            ChatKind::Group => self.groups,
            ChatKind::Channel => self.channels,
            ChatKind::User | ChatKind::Bot | ChatKind::Saved => self.private,
        }
    }

    /// Whether a video, GIF, voice message or track in this chat downloads without a click.
    pub fn media(&self, chat: ChatKind, info: &MediaInfo) -> bool {
        let k = self.kinds(chat);
        match info.kind {
            MediaKind::Audio | MediaKind::Voice => k.audio,
            // Size 0 comes from an older cache: let it through as before.
            _ => k.videos && (self.video_mb == 0 || info.bytes <= u64::from(self.video_mb) << 20),
        }
    }

    /// `111,111,011,10`: photos, videos and audio for private chats, groups, channels; the video limit.
    fn code(&self) -> String {
        let b = |v: bool| if v { '1' } else { '0' };
        let k = |k: AutoKinds| [b(k.photos), b(k.videos), b(k.audio)].iter().collect::<String>();
        format!("{},{},{},{}", k(self.private), k(self.groups), k(self.channels), self.video_mb)
    }

    fn parse(v: &str) -> Self {
        let mut s = Self::default();
        let parts: Vec<&str> = v.split(',').collect();
        let k = |p: &str, d: AutoKinds| match p.as_bytes() {
            [a, b, c] => AutoKinds { photos: *a == b'1', videos: *b == b'1', audio: *c == b'1' },
            _ => d,
        };
        if let [p, g, c, mb] = parts[..] {
            s.private = k(p, s.private);
            s.groups = k(g, s.groups);
            s.channels = k(c, s.channels);
            s.video_mb = mb.parse().unwrap_or(s.video_mb);
        }
        s
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub theme: Theme,
    /// Auto-Night Mode: when not `Off`, it overrides `theme` and picks light/dark itself.
    pub auto_night: AutoNight,
    /// The nightly dark window for `AutoNight::Scheduled`, as minutes of the day (local time);
    /// `from > to` means the window runs past midnight (the default, 22:00 → 07:00).
    pub night_from: u16,
    pub night_to: u16,
    pub lang: crate::i18n::Lang,
    /// UI scale (multiplier on top of screen density).
    pub scale: f32,
    pub notifications: bool,
    /// A sound for new messages (`app/sounds.rs`).
    pub sound: bool,
    /// GIFs, round videos and video stickers autoplay.
    pub autoplay: bool,
    /// The proxy in use, one of `proxies`; empty means none.
    pub proxy: String,
    /// Saved proxies as links (`socks5://…`, `tg://proxy?…`), to switch between.
    pub proxies: Vec<String>,
    /// Local passcode (`lock::make`), empty means disabled.
    pub passcode: String,
    /// Lock after this many minutes of inactivity (0 means only at startup).
    pub lock_minutes: u32,
    /// Camera for video messages (`camera::Camera::id`), empty means the first one found.
    pub camera: String,
    /// Folders as a vertical column on the left, as in Telegram Desktop, instead of tabs above the list.
    pub folders_side: bool,
    /// Message text size in points (one of `TEXT_SIZES`).
    pub text_size: f32,
    /// Send with Ctrl+Enter (Cmd+Enter on macOS); Enter then breaks the line.
    pub ctrl_enter: bool,
    /// Video stickers play over and over; off — once each time they come into view.
    pub loop_stickers: bool,
    /// Stickers for an emoji typed alone in the field, above it.
    pub suggest_stickers: bool,
    /// A message of one to three emoji is drawn large, without a bubble.
    pub large_emoji: bool,
    /// The skin tone of emoji without a tone of their own: 0 none, 1…5 light to dark.
    pub emoji_tone: u8,
    /// Tones picked for single emoji in the panel (0 is "none" on purpose), in the order picked.
    pub emoji_tones: Vec<(String, u8)>,
    /// Emoji picked lately, newest first.
    pub recent_emoji: Vec<String>,
    pub density: Density,
    /// Local cache limit in GB; 0 — no limit.
    pub cache_limit_gb: u32,
    pub autodl: AutoDownload,
    /// Opaque glass, as Apple's "Reduce transparency".
    pub reduce_transparency: bool,
    /// Denser surfaces, clear borders and darker secondary text.
    pub increase_contrast: bool,
    /// A still background and no interface animations.
    pub reduce_motion: bool,
    /// The background under every chat without one of its own.
    pub wallpaper: crate::wallpaper::Spec,
    /// Languages the translate bar is never offered for ("Don't translate …"), as codes.
    pub skip_translate: Vec<String>,
    /// Misspelled words in the message field are underlined (`spell.rs`).
    pub spellcheck: bool,
    /// Dictionaries in use, as codes (`en_US`, `uk_UA`…); `None` — the defaults for the languages.
    pub spell_langs: Option<Vec<String>>,
    /// Playback speed of voice messages and of music, kept apart (`player::Mode`).
    pub voice_speed: f32,
    pub music_speed: f32,
    /// Loudness of the player, 0..1.
    pub volume: f32,
    /// Ask GitHub for a newer release on start and once a day (`app/updates.rs`).
    pub update_check: bool,
    /// A release version the user chose to skip; not offered again.
    pub skip_version: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self { theme: Theme::System, auto_night: AutoNight::Off, night_from: 22 * 60, night_to: 7 * 60, lang: crate::i18n::Lang::System, scale: 1.0, notifications: true, sound: true, autoplay: true, proxy: String::new(), proxies: Vec::new(), passcode: String::new(), lock_minutes: 0, camera: String::new(), folders_side: false, text_size: 15.0, ctrl_enter: false, loop_stickers: true, suggest_stickers: true, large_emoji: true, emoji_tone: 0, emoji_tones: Vec::new(), recent_emoji: Vec::new(), density: Density::Standard, cache_limit_gb: 0, autodl: AutoDownload::default(), reduce_transparency: false, increase_contrast: false, reduce_motion: false, wallpaper: crate::wallpaper::Spec::Live, skip_translate: Vec::new(), spellcheck: true, spell_langs: None, voice_speed: 1.0, music_speed: 1.0, volume: 1.0, update_check: true, skip_version: String::new() }
    }
}

/// Recent emoji kept for the top of the panel.
pub const RECENT_EMOJI: usize = 30;
pub const SCALES: [f32; 6] = [0.8, 0.9, 1.0, 1.1, 1.25, 1.5];
pub const TEXT_SIZES: [f32; 4] = [13.0, 15.0, 17.0, 19.0];

/// A saved playback speed, kept to what `ffplay`'s `atempo` takes.
fn speed(v: &str) -> f32 {
    v.parse().unwrap_or(1.0f32).clamp(0.5, 2.0)
}

impl Settings {
    pub fn load() -> Self {
        let mut s = Self::default();
        let Ok(text) = std::fs::read_to_string(data_dir().join("settings")) else { return s };
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let (k, v) = (k.trim(), v.trim());
            let flag = v == "1" || v == "true";
            match k {
                "lang" => {
                    s.lang = crate::i18n::Lang::from_code(v);
                }
                "theme" => {
                    s.theme = match v {
                        "dark" => Theme::Dark,
                        "light" => Theme::Light,
                        _ => Theme::System,
                    }
                }
                "auto_night" => {
                    s.auto_night = match v {
                        "system" => AutoNight::System,
                        "scheduled" => AutoNight::Scheduled,
                        _ => AutoNight::Off,
                    }
                }
                "night_from" => s.night_from = v.parse().ok().filter(|m| *m < 1440).unwrap_or(s.night_from),
                "night_to" => s.night_to = v.parse().ok().filter(|m| *m < 1440).unwrap_or(s.night_to),
                "scale" => s.scale = v.parse().unwrap_or(1.0f32).clamp(0.5, 2.0),
                "notifications" => s.notifications = flag,
                "sound" => s.sound = flag,
                "autoplay" => s.autoplay = flag,
                "proxy" => s.proxy = v.to_owned(),
                "proxies" => s.proxies = v.split_whitespace().map(str::to_owned).collect(),
                "passcode" => s.passcode = v.to_owned(),
                "camera" => s.camera = v.to_owned(),
                "lock_minutes" => s.lock_minutes = v.parse().unwrap_or(0),
                "folders_side" => s.folders_side = flag,
                "text_size" => s.text_size = v.parse().ok().filter(|v| TEXT_SIZES.contains(v)).unwrap_or(15.0),
                "ctrl_enter" => s.ctrl_enter = flag,
                "loop_stickers" => s.loop_stickers = flag,
                "suggest_stickers" => s.suggest_stickers = flag,
                "large_emoji" => s.large_emoji = flag,
                "emoji_tone" => s.emoji_tone = v.parse().ok().filter(|t| *t <= 5).unwrap_or(0),
                "emoji_tones" => {
                    s.emoji_tones = v.split_whitespace().filter_map(|x| x.rsplit_once(':')).filter_map(|(e, t)| Some((e.to_owned(), t.parse().ok().filter(|t| *t <= 5)?))).collect();
                }
                "recent_emoji" => s.recent_emoji = v.split_whitespace().take(RECENT_EMOJI).map(str::to_owned).collect(),
                "cache_limit_gb" => s.cache_limit_gb = v.parse().unwrap_or(0),
                "autodl" => s.autodl = AutoDownload::parse(v),
                "reduce_transparency" => s.reduce_transparency = flag,
                "increase_contrast" => s.increase_contrast = flag,
                "reduce_motion" => s.reduce_motion = flag,
                "wallpaper" => s.wallpaper = crate::wallpaper::Spec::parse(v),
                "skip_translate" => s.skip_translate = v.split_whitespace().map(str::to_owned).collect(),
                "spellcheck" => s.spellcheck = flag,
                "voice_speed" => s.voice_speed = speed(v),
                "music_speed" => s.music_speed = speed(v),
                "volume" => s.volume = v.parse().unwrap_or(1.0f32).clamp(0.0, 1.0),
                "update_check" => s.update_check = flag,
                "skip_version" => s.skip_version = v.to_owned(),
                "spell_langs" => s.spell_langs = Some(v.split_whitespace().map(str::to_owned).collect()),
                "density" => {
                    s.density = match v {
                        "compact" => Density::Compact,
                        "large" => Density::Large,
                        _ => Density::Standard,
                    }
                }
                _ => {}
            }
        }
        // Before the list, a single SOCKS5 proxy was all there was.
        if !s.proxy.is_empty() && !s.proxies.contains(&s.proxy) {
            s.proxies.push(s.proxy.clone());
        }
        s
    }

    pub fn save(&self) {
        let dir = data_dir();
        let _ = std::fs::create_dir_all(&dir);
        let b = |v: bool| if v { "1" } else { "0" };
        let text = format!(
            "lang={}\ntheme={}\nauto_night={}\nnight_from={}\nnight_to={}\nscale={}\nnotifications={}\nautoplay={}\nproxy={}\npasscode={}\nlock_minutes={}\ncamera={}\nfolders_side={}\ntext_size={}\nctrl_enter={}\nloop_stickers={}\nsuggest_stickers={}\ndensity={}\ncache_limit_gb={}\nautodl={}\nreduce_transparency={}\nincrease_contrast={}\nreduce_motion={}\nwallpaper={}\nsound={}\nproxies={}\nskip_translate={}\nspellcheck={}\nlarge_emoji={}\nemoji_tone={}\nemoji_tones={}\nrecent_emoji={}\nvoice_speed={}\nmusic_speed={}\nvolume={}\nupdate_check={}\nskip_version={}\n{}",
            self.lang.code(),
            match self.theme {
                Theme::System => "system",
                Theme::Dark => "dark",
                Theme::Light => "light",
            },
            match self.auto_night {
                AutoNight::Off => "off",
                AutoNight::System => "system",
                AutoNight::Scheduled => "scheduled",
            },
            self.night_from,
            self.night_to,
            self.scale,
            b(self.notifications),
            b(self.autoplay),
            self.proxy.trim(),
            self.passcode,
            self.lock_minutes,
            self.camera,
            b(self.folders_side),
            self.text_size,
            b(self.ctrl_enter),
            b(self.loop_stickers),
            b(self.suggest_stickers),
            self.density.code(),
            self.cache_limit_gb,
            self.autodl.code(),
            b(self.reduce_transparency),
            b(self.increase_contrast),
            b(self.reduce_motion),
            self.wallpaper.code(),
            b(self.sound),
            self.proxies.join(" "),
            self.skip_translate.join(" "),
            b(self.spellcheck),
            b(self.large_emoji),
            self.emoji_tone,
            self.emoji_tones.iter().map(|(e, t)| format!("{e}:{t}")).collect::<Vec<_>>().join(" "),
            self.recent_emoji.join(" "),
            self.voice_speed,
            self.music_speed,
            self.volume,
            b(self.update_check),
            self.skip_version,
            self.spell_langs.as_ref().map(|l| format!("spell_langs={}\n", l.join(" "))).unwrap_or_default()
        );
        // Holds the local passcode hash, so owner-only.
        let _ = std::fs::write(dir.join("settings"), text);
        crate::backend::make_private(&dir.join("settings"));
    }
}

#[cfg(test)]
mod tests {
    use super::AutoDownload;

    #[test]
    fn autodl_round_trip() {
        let mut a = AutoDownload::default();
        a.channels.videos = false;
        a.groups.photos = false;
        a.video_mb = 50;
        assert_eq!(AutoDownload::parse(&a.code()), a);
        assert_eq!(AutoDownload::parse("junk"), AutoDownload::default());
    }

}
