//! Text formatting: Telegram entities ↔ our own spans, Telegram Desktop style markup
//! (`**bold**`, `__italic__`, `~~strike~~`, `||spoiler||`, `` `code` ``, ```` ```block``` ````,
//! `[label](url)`) and building a `LayoutJob` for egui.

use eframe::egui::{Color32, FontFamily, FontId, Stroke, TextFormat, text::LayoutJob};
use grammers_client::tl;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Style {
    Bold,
    Italic,
    Underline,
    Strike,
    Code,
    Pre,
    Spoiler,
    Quote,
    /// Links, mentions, hashtags, etc.: everything highlighted with the accent.
    Link,
    /// A custom emoji drawn over its fallback text; `target` holds the document id.
    CustomEmoji,
}

/// A formatting span in byte offsets of the `Msg::text` string.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub style: Style,
    /// Where a click leads: a URL, `#hashtag` or `@mention`.
    pub target: Option<String>,
}

impl Span {
    /// The document id of a custom emoji span.
    pub fn emoji_id(&self) -> Option<i64> {
        if self.style != Style::CustomEmoji {
            return None;
        }
        self.target.as_deref()?.parse().ok()
    }
}

/// Font family names registered in `install_fonts`.
pub const BOLD: &str = "bold";
pub const ITALIC: &str = "italic";
pub const BOLD_ITALIC: &str = "bold-italic";

/// Converts Telegram UTF-16 offsets to byte offsets.
pub fn utf16_to_byte(text: &str, units: usize) -> usize {
    let mut n = 0;
    for (i, c) in text.char_indices() {
        if n >= units {
            return i;
        }
        n += c.len_utf16();
    }
    text.len()
}

fn utf16_len(text: &str) -> i32 {
    text.encode_utf16().count() as i32
}

/// Message entities → spans; `shift` is how many bytes were added before the text (media label).
pub fn from_entities(text: &str, entities: &[tl::enums::MessageEntity], shift: usize) -> Vec<Span> {
    use tl::enums::MessageEntity as E;
    let body = &text[shift.min(text.len())..];
    entities
        .iter()
        .filter_map(|e| {
            let (offset, length, style, url) = match e {
                E::Bold(x) => (x.offset, x.length, Style::Bold, None),
                E::Italic(x) => (x.offset, x.length, Style::Italic, None),
                E::Underline(x) => (x.offset, x.length, Style::Underline, None),
                E::Strike(x) => (x.offset, x.length, Style::Strike, None),
                E::Code(x) => (x.offset, x.length, Style::Code, None),
                E::Pre(x) => (x.offset, x.length, Style::Pre, None),
                E::Spoiler(x) => (x.offset, x.length, Style::Spoiler, None),
                E::Blockquote(x) => (x.offset, x.length, Style::Quote, None),
                E::TextUrl(x) => (x.offset, x.length, Style::Link, Some(x.url.clone())),
                E::Url(x) => (x.offset, x.length, Style::Link, Some(String::new())),
                E::Email(x) => (x.offset, x.length, Style::Link, Some("mailto:".into())),
                E::Mention(x) => (x.offset, x.length, Style::Link, Some(String::new())),
                // A mention of someone without a username: its target names the user.
                E::MentionName(x) => (x.offset, x.length, Style::Link, Some(format!("tg://user?id={}", x.user_id))),
                E::Hashtag(x) => (x.offset, x.length, Style::Link, Some(String::new())),
                E::Cashtag(x) => (x.offset, x.length, Style::Link, Some(String::new())),
                E::BotCommand(x) => (x.offset, x.length, Style::Link, Some(String::new())),
                E::Phone(x) => (x.offset, x.length, Style::Link, None),
                E::CustomEmoji(x) => (x.offset, x.length, Style::CustomEmoji, Some(x.document_id.to_string())),
                _ => return None,
            };
            let start = utf16_to_byte(body, offset.max(0) as usize);
            let end = utf16_to_byte(body, (offset + length).max(0) as usize);
            if start >= end {
                return None;
            }
            // An empty target means "the entity text itself" (URL, @mention, #hashtag).
            let target = url.map(|u| match u.as_str() {
                "" => body[start..end].to_owned(),
                "mailto:" => format!("mailto:{}", &body[start..end]),
                _ => u,
            });
            Some(Span { start: start + shift, end: end + shift, style, target })
        })
        .collect()
}

/// The custom emoji of a message, moved onto its one-line preview in the chat list (`preview` ends
/// with the message text, after a sender or a media label). Those under a spoiler stay hidden.
pub fn preview_spans(preview: &str, text: &str, spans: &[Span]) -> Vec<Span> {
    let flat = text.replace('\n', " ");
    if flat.is_empty() || !preview.ends_with(&flat) {
        return Vec::new();
    }
    let shift = preview.len() - flat.len();
    let hidden = |e: &Span| spans.iter().any(|o| o.style == Style::Spoiler && o.start < e.end && e.start < o.end);
    spans
        .iter()
        .filter(|s| s.style == Style::CustomEmoji && !hidden(s))
        .map(|s| Span { start: s.start + shift, end: s.end + shift, ..s.clone() })
        .collect()
}

/// Markup markers: (opener, closer, style). Order matters: ``` before `.
/// Underline and quote are tags: a symmetric `++` would fire on plain "C++ and C++".
const MARKERS: [(&str, &str, Style); 8] = [
    ("```", "```", Style::Pre),
    ("`", "`", Style::Code),
    ("**", "**", Style::Bold),
    ("__", "__", Style::Italic),
    ("~~", "~~", Style::Strike),
    ("||", "||", Style::Spoiler),
    ("<u>", "</u>", Style::Underline),
    ("<q>", "</q>", Style::Quote),
];

/// Parses markup from the input field. Returns plain text and entities for Telegram.
pub fn parse(input: &str) -> (String, Vec<tl::enums::MessageEntity>) {
    let mut out = String::new();
    let mut ents = Vec::new();
    parse_into(input, &mut out, &mut ents);
    (out, ents)
}

fn entity(style: Style, offset: i32, length: i32, url: Option<String>) -> tl::enums::MessageEntity {
    use tl::types as t;
    match (style, url) {
        (Style::Link, Some(url)) => t::MessageEntityTextUrl { offset, length, url }.into(),
        (Style::Bold, _) => t::MessageEntityBold { offset, length }.into(),
        (Style::Italic, _) => t::MessageEntityItalic { offset, length }.into(),
        (Style::Underline, _) => t::MessageEntityUnderline { offset, length }.into(),
        (Style::Strike, _) => t::MessageEntityStrike { offset, length }.into(),
        (Style::Code, _) => t::MessageEntityCode { offset, length }.into(),
        (Style::Pre, _) => t::MessageEntityPre { offset, length, language: String::new() }.into(),
        (Style::Spoiler, _) => t::MessageEntitySpoiler { offset, length }.into(),
        (Style::Quote, _) => t::MessageEntityBlockquote { collapsed: false, offset, length }.into(),
        (Style::Link, None) => t::MessageEntityUnknown { offset, length }.into(),
        (Style::CustomEmoji, id) => match id.and_then(|id| id.parse().ok()) {
            Some(document_id) => t::MessageEntityCustomEmoji { offset, length, document_id }.into(),
            None => t::MessageEntityUnknown { offset, length }.into(),
        },
    }
}

/// Prefix of the address that makes `![😀](tg://emoji?id=…)` a custom emoji in the input field.
const EMOJI_LINK: &str = "](tg://emoji?id=";

/// A custom emoji written in the field: (fallback emoji, document id, bytes the whole markup takes).
fn custom_emoji_markup(rest: &str) -> Option<(&str, i64, usize)> {
    let after = rest.strip_prefix("![")?;
    let close = after.find(EMOJI_LINK).filter(|&c| c > 0 && c <= 32)?;
    let fallback = &after[..close];
    let tail = &after[close + EMOJI_LINK.len()..];
    let digits = tail.find(')')?;
    let id = tail[..digits].parse::<i64>().ok().filter(|_| !fallback.contains(['[', ']', '\n']))?;
    Some((fallback, id, 2 + close + EMOJI_LINK.len() + digits + 1))
}

fn parse_into(input: &str, out: &mut String, ents: &mut Vec<tl::enums::MessageEntity>) {
    let mut rest = input;
    'outer: while !rest.is_empty() {
        if let Some((fallback, id, len)) = custom_emoji_markup(rest) {
            let offset = utf16_len(out);
            out.push_str(fallback);
            ents.push(entity(Style::CustomEmoji, offset, utf16_len(fallback), Some(id.to_string())));
            rest = &rest[len..];
            continue;
        }
        // [label](url)
        // The label runs to the first `]`, and `(` must follow right after it: otherwise «[тег] … [x](url)»
        // would swallow all the text between the brackets.
        if let Some(after) = rest.strip_prefix('[')
            && let Some(close) = after.find(']')
            && after[close + 1..].starts_with('(')
            && let Some(end) = after[close + 2..].find(')')
        {
            let (label, url) = (&after[..close], &after[close + 2..close + 2 + end]);
            if !label.is_empty() && !url.is_empty() && !url.contains(char::is_whitespace) {
                let offset = utf16_len(out);
                parse_into(label, out, ents);
                ents.push(entity(Style::Link, offset, utf16_len(out) - offset, Some(url.to_owned())));
                rest = &after[close + 3 + end..];
                continue;
            }
        }
        for (opener, closer, style) in MARKERS {
            let Some(after) = rest.strip_prefix(opener) else { continue };
            let Some(close) = after.find(closer).filter(|&c| c > 0) else { continue };
            let inner = &after[..close];
            // Code and code blocks are not parsed further, the rest recursively.
            let code = matches!(style, Style::Code | Style::Pre);
            if inner.trim().is_empty() {
                continue;
            }
            let inner = if style == Style::Pre { inner.strip_prefix('\n').unwrap_or(inner) } else { inner };
            let inner = if style == Style::Pre { inner.strip_suffix('\n').unwrap_or(inner) } else { inner };
            let offset = utf16_len(out);
            if code {
                out.push_str(inner);
            } else {
                parse_into(inner, out, ents);
            }
            ents.push(entity(style, offset, utf16_len(out) - offset, None));
            rest = &after[close + closer.len()..];
            continue 'outer;
        }
        let c = rest.chars().next().unwrap();
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
}

/// Reverse conversion for editing: text + spans → markup.
pub fn to_markup(text: &str, spans: &[Span]) -> String {
    let marker = |s: &Span| match s.style {
        Style::Bold => Some(("**", "**".to_owned())),
        Style::Italic => Some(("__", "__".to_owned())),
        Style::Strike => Some(("~~", "~~".to_owned())),
        Style::Spoiler => Some(("||", "||".to_owned())),
        Style::Code => Some(("`", "`".to_owned())),
        Style::Pre => Some(("```\n", "\n```".to_owned())),
        Style::Link => match &s.target {
            Some(url) if url != &text[s.start..s.end] && !url.starts_with('#') && !url.starts_with('@') => {
                Some(("[", format!("]({url})")))
            }
            _ => None,
        },
        Style::Underline => Some(("<u>", "</u>".to_owned())),
        Style::Quote => Some(("<q>", "</q>".to_owned())),
        Style::CustomEmoji => s.emoji_id().map(|id| ("![", format!("{EMOJI_LINK}{id})"))),
    };
    let mut inserts: Vec<(usize, bool, String)> = Vec::new();
    for s in spans {
        if let Some((open, close)) = marker(s) {
            inserts.push((s.start, true, open.to_owned()));
            inserts.push((s.end, false, close));
        }
    }
    // Closers come before openers at the same position.
    inserts.sort_by_key(|(pos, open, _)| (*pos, *open));
    let mut out = String::with_capacity(text.len() + inserts.len() * 2);
    let mut last = 0;
    for (pos, _, m) in inserts {
        out.push_str(&text[last..pos]);
        out.push_str(&m);
        last = pos;
    }
    out.push_str(&text[last..]);
    out
}

/// Builds a `LayoutJob` taking spans into account. `revealed`: whether spoilers are shown.
pub fn layout(text: &str, spans: &[Span], size: f32, color: Color32, link: Color32, wrap: f32, revealed: bool) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap;
    let mut cuts: Vec<usize> = vec![0, text.len()];
    for s in spans {
        cuts.push(s.start.min(text.len()));
        cuts.push(s.end.min(text.len()));
    }
    cuts.sort_unstable();
    cuts.dedup();
    for w in cuts.windows(2) {
        let (a, b) = (w[0], w[1]);
        if a >= b || !text.is_char_boundary(a) || !text.is_char_boundary(b) {
            continue;
        }
        let has = |st: Style| spans.iter().any(|s| s.style == st && s.start <= a && s.end >= b);
        let mut f = segment_format(&has, size, color, link);
        if has(Style::Spoiler) && !revealed {
            f.color = Color32::TRANSPARENT;
            f.background = crate::glass::veil(70);
            f.underline = Stroke::NONE;
            f.strikethrough = Stroke::NONE;
        }
        job.append(&text[a..b], 0.0, f);
    }
    job
}

/// How a piece of text covered by the styles `has` reports looks.
fn segment_format(has: &dyn Fn(Style) -> bool, size: f32, color: Color32, link: Color32) -> TextFormat {
    let mono = has(Style::Code) || has(Style::Pre);
    let italic = has(Style::Italic) || has(Style::Quote);
    let family = match (mono, has(Style::Bold), italic) {
        (true, ..) => FontFamily::Monospace,
        (false, true, true) => FontFamily::Name(BOLD_ITALIC.into()),
        (false, true, false) => FontFamily::Name(BOLD.into()),
        (false, false, true) => FontFamily::Name(ITALIC.into()),
        (false, false, false) => FontFamily::Proportional,
    };
    let mut f = TextFormat::simple(FontId::new(if mono { size - 1.0 } else { size }, family), color);
    if has(Style::Link) {
        f.color = link;
    }
    if mono {
        let light = crate::glass::is_light();
        f.color = if light { Color32::from_rgb(178, 70, 20) } else { Color32::from_rgb(255, 196, 140) };
        f.background = Color32::from_black_alpha(if light { 16 } else { 70 });
    }
    if has(Style::Underline) {
        f.underline = Stroke::new(1.0, f.color);
    }
    if has(Style::Strike) {
        f.strikethrough = Stroke::new(1.0, f.color);
    }
    f
}

/// Where the markup in the input field is: styled stretches and the markers themselves, both in
/// byte offsets of the raw input. Follows `parse_into` exactly, so the field shows what will be sent.
pub fn markup_ranges(input: &str) -> (Vec<Span>, Vec<(usize, usize)>) {
    let (mut spans, mut marks) = (Vec::new(), Vec::new());
    scan_markup(input, 0, &mut spans, &mut marks);
    (spans, marks)
}

fn scan_markup(input: &str, base: usize, spans: &mut Vec<Span>, marks: &mut Vec<(usize, usize)>) {
    let mut i = 0;
    'outer: while i < input.len() {
        let rest = &input[i..];
        if let Some((fallback, id, len)) = custom_emoji_markup(rest) {
            // Only the frame around the emoji fades; the fallback keeps its slot for the picture.
            let at = base + i;
            marks.push((at, at + 2));
            spans.push(Span { start: at + 2, end: at + 2 + fallback.len(), style: Style::CustomEmoji, target: Some(id.to_string()) });
            marks.push((at + 2 + fallback.len(), at + len));
            i += len;
            continue;
        }
        if let Some(after) = rest.strip_prefix('[')
            && let Some(close) = after.find(']')
            && after[close + 1..].starts_with('(')
            && let Some(end) = after[close + 2..].find(')')
        {
            let (label, url) = (&after[..close], &after[close + 2..close + 2 + end]);
            if !label.is_empty() && !url.is_empty() && !url.contains(char::is_whitespace) {
                let at = base + i;
                marks.push((at, at + 1));
                spans.push(Span { start: at + 1, end: at + 1 + close, style: Style::Link, target: Some(url.to_owned()) });
                scan_markup(label, at + 1, spans, marks);
                marks.push((at + 1 + close, at + close + 4 + end));
                i += close + 4 + end;
                continue;
            }
        }
        for (opener, closer, style) in MARKERS {
            let Some(after) = rest.strip_prefix(opener) else { continue };
            let Some(close) = after.find(closer).filter(|&c| c > 0) else { continue };
            let inner = &after[..close];
            if inner.trim().is_empty() {
                continue;
            }
            let (at, m, n) = (base + i, opener.len(), closer.len());
            marks.push((at, at + m));
            spans.push(Span { start: at + m, end: at + m + close, style, target: None });
            if !matches!(style, Style::Code | Style::Pre) {
                scan_markup(inner, at + m, spans, marks);
            }
            marks.push((at + m + close, at + m + close + n));
            i += m + close + n;
            continue 'outer;
        }
        i += rest.chars().next().map_or(1, char::len_utf8);
    }
}

/// The input field's text with its markup applied, markers kept but faded: the text stays exactly
/// what was typed (the cursor depends on it), only its look changes.
pub fn markup_layout(input: &str, size: f32, color: Color32, faded: Color32, link: Color32, wrap: f32) -> LayoutJob {
    if input.is_empty() {
        return LayoutJob::simple(String::new(), FontId::proportional(size), color, wrap);
    }
    let (spans, marks) = markup_ranges(input);
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap;
    let mut cuts: Vec<usize> = vec![0, input.len()];
    for s in &spans {
        cuts.extend([s.start, s.end]);
    }
    for (a, b) in &marks {
        cuts.extend([*a, *b]);
    }
    cuts.sort_unstable();
    cuts.dedup();
    for w in cuts.windows(2) {
        let (a, b) = (w[0], w[1]);
        if a >= b || !input.is_char_boundary(a) || !input.is_char_boundary(b) {
            continue;
        }
        let f = if marks.iter().any(|(x, y)| *x <= a && *y >= b) {
            TextFormat::simple(FontId::proportional(size), faded)
        } else {
            let has = |st: Style| spans.iter().any(|s| s.style == st && s.start <= a && s.end >= b);
            let mut f = segment_format(&has, size, color, link);
            if has(Style::Spoiler) {
                f.background = crate::glass::veil(50);
            }
            f
        };
        job.append(&input[a..b], 0.0, f);
    }
    job
}

/// The span under a byte position (for clicks on links and spoilers).
/// A link whose visible text is not its own address (`[text](url)`): clicking it asks first.
/// Same address written differently (scheme, `www.`, a trailing slash, case) is not hidden.
pub fn hidden_link(text: &str, url: &str) -> bool {
    let bare = |s: &str| {
        let s = s.trim().to_lowercase();
        let s = s.strip_prefix("https://").or_else(|| s.strip_prefix("http://")).map(str::to_owned).unwrap_or(s);
        let s = s.strip_prefix("www.").map(str::to_owned).unwrap_or(s);
        s.trim_end_matches('/').to_owned()
    };
    // Mentions (by username or by id), hashtags and bot commands are not web links.
    !url.starts_with(['@', '#', '$', '/']) && !url.starts_with("tg://user?id=") && bare(text) != bare(url)
}

pub fn span_at(spans: &[Span], byte: usize) -> Option<&Span> {
    spans
        .iter()
        .filter(|s| s.start <= byte && byte < s.end)
        .find(|s| matches!(s.style, Style::Link | Style::Spoiler))
}

/// Byte position of a character by its index.
pub fn char_to_byte(text: &str, chars: usize) -> usize {
    text.char_indices().nth(chars).map_or(text.len(), |(i, _)| i)
}

/// Ubuntu faces, also drawn on the CPU (the username QR picture, text in the photo editor).
pub const UBUNTU_BOLD: &[u8] = include_bytes!("../assets/fonts/Ubuntu-Bold.ttf");
pub const UBUNTU_REGULAR: &[u8] = include_bytes!("../assets/fonts/Ubuntu-Regular.ttf");
pub const UBUNTU_ITALIC: &[u8] = include_bytes!("../assets/fonts/Ubuntu-Italic.ttf");

/// Noto Color Emoji (SIL OFL 1.1, `assets/fonts/OFL-NotoColorEmoji.txt`), the COLRv1 build of
/// release v2.051: Emoji 17.0, with ZWJ sequences, skin tones and flags shaped as ligatures.
pub(crate) const NOTO_COLOR_EMOJI: &[u8] = include_bytes!("../assets/fonts/NotoColorEmoji-COLRv1.ttf");

/// Ubuntu font (Ubuntu Font Licence, `assets/fonts/UFL.txt`), embedded in the program.
/// The default egui fonts stay as fallbacks, for symbols missing from Ubuntu and the emoji font.
pub fn install_fonts(ctx: &eframe::egui::Context) {
    use eframe::egui::{FontData, FontDefinitions};
    use std::sync::Arc;
    const FACES: [(&str, &[u8]); 4] = [
        ("ubuntu", UBUNTU_REGULAR),
        (BOLD, UBUNTU_BOLD),
        (ITALIC, UBUNTU_ITALIC),
        (BOLD_ITALIC, include_bytes!("../assets/fonts/Ubuntu-BoldItalic.ttf")),
    ];
    const EMOJI: &str = "noto-color-emoji";
    let mut fonts = FontDefinitions::default();
    // Colour emoji go before egui's old monochrome ones but after Ubuntu: the emoji font also
    // has digits, `#` and `*` (for keycaps), which must stay plain text.
    fonts.font_data.insert(EMOJI.into(), Arc::new(FontData::from_static(NOTO_COLOR_EMOJI)));
    let fallback: Vec<String> = std::iter::once(EMOJI.to_owned())
        .chain(fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default())
        .collect();
    for (name, bytes) in FACES {
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
        let chain = std::iter::once(name.to_owned()).chain(fallback.iter().cloned()).collect();
        let family = if name == "ubuntu" { FontFamily::Proportional } else { FontFamily::Name(name.into()) };
        fonts.families.insert(family, chain);
    }
    ctx.set_fonts(fonts);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markup_in_the_field() {
        let (spans, marks) = markup_ranges("a **b __c__** [d](x.io) `**`");
        let got: Vec<_> = spans.iter().map(|s| (s.start, s.end, s.style)).collect();
        assert_eq!(got, vec![(4, 11, Style::Bold), (8, 9, Style::Italic), (15, 16, Style::Link), (25, 27, Style::Code)]);
        assert_eq!(marks, vec![(2, 4), (6, 8), (9, 11), (11, 13), (14, 15), (16, 23), (24, 25), (27, 28)]);
        // Unclosed markers stay plain text, as when sending.
        assert_eq!(markup_ranges("**a ~~"), (vec![], vec![]));
        // Custom emoji markup exposes its span so the field can draw the picture over the fallback.
        let (spans, marks) = markup_ranges("hi ![😀](tg://emoji?id=42)");
        assert_eq!(spans.len(), 1);
        assert_eq!((spans[0].start, spans[0].end, spans[0].style, spans[0].emoji_id()), (5, 9, Style::CustomEmoji, Some(42)));
        assert_eq!(marks, vec![(3, 5), (9, 28)]);
    }

    fn styles(input: &str) -> (String, Vec<(i32, i32, &'static str)>) {
        use tl::enums::MessageEntity as E;
        let (text, ents) = parse(input);
        let ents = ents
            .iter()
            .map(|e| match e {
                E::Bold(x) => (x.offset, x.length, "b"),
                E::Italic(x) => (x.offset, x.length, "i"),
                E::Strike(x) => (x.offset, x.length, "s"),
                E::Underline(x) => (x.offset, x.length, "u"),
                E::Blockquote(x) => (x.offset, x.length, "q"),
                E::Spoiler(x) => (x.offset, x.length, "sp"),
                E::Code(x) => (x.offset, x.length, "c"),
                E::Pre(x) => (x.offset, x.length, "pre"),
                E::TextUrl(x) => (x.offset, x.length, "url"),
                _ => (0, 0, "?"),
            })
            .collect();
        (text, ents)
    }

    #[test]
    fn bracketed_text_before_link_stays_text() {
        let (text, ents) = super::parse("[тег] **ж** [посилання](https://example.com)");
        assert_eq!(text, "[тег] ж посилання");
        assert_eq!(ents.len(), 2);
        assert!(matches!(&ents[1], tl::enums::MessageEntity::TextUrl(u) if u.offset == 8 && u.length == 9));
    }

    #[test]
    fn plain_text_untouched() {
        assert_eq!(styles("snake_case і 2*3*4 #тег"), ("snake_case і 2*3*4 #тег".into(), vec![]));
        assert_eq!(styles("** не жирне"), ("** не жирне".into(), vec![]));
    }

    #[test]
    fn markers() {
        assert_eq!(styles("так **жирно** і __курсив__"), ("так жирно і курсив".into(), vec![(4, 5, "b"), (12, 6, "i")]));
        assert_eq!(styles("`a**b**`"), ("a**b**".into(), vec![(0, 6, "c")]));
        assert_eq!(styles("```\nfn x()\n```"), ("fn x()".into(), vec![(0, 6, "pre")]));
        assert_eq!(styles("||таємниця|| ~~ні~~"), ("таємниця ні".into(), vec![(0, 8, "sp"), (9, 2, "s")]));
        assert_eq!(styles("**жир __курс__**"), ("жир курс".into(), vec![(4, 4, "i"), (0, 8, "b")]));
    }

    #[test]
    fn underline_and_quote_tags() {
        assert_eq!(styles("так <u>лінія</u>"), ("так лінія".into(), vec![(4, 5, "u")]));
        assert_eq!(styles("<q>цитата **жир**</q>"), ("цитата жир".into(), vec![(7, 3, "b"), (0, 10, "q")]));
        // Unclosed tags and plain "C++" stay text.
        assert_eq!(styles("<u>ні і C++ та C++"), ("<u>ні і C++ та C++".into(), vec![]));
        let (spans, marks) = markup_ranges("a <u>b</u>");
        assert_eq!(spans.iter().map(|s| (s.start, s.end, s.style)).collect::<Vec<_>>(), vec![(5, 6, Style::Underline)]);
        assert_eq!(marks, vec![(2, 5), (6, 10)]);
        let (text, ents) = parse("<q>цитата</q> і <u>лінія</u>");
        assert_eq!(to_markup(&text, &from_entities(&text, &ents, 0)), "<q>цитата</q> і <u>лінія</u>");
    }

    #[test]
    fn links_and_utf16() {
        assert_eq!(styles("🦀 [сайт](https://x.ua)"), ("🦀 сайт".into(), vec![(3, 4, "url")]));
        assert_eq!(styles("[не](посилання з пробілом)"), ("[не](посилання з пробілом)".into(), vec![]));
    }

    #[test]
    fn entities_roundtrip() {
        let (text, ents) = parse("🦀 **жир** [сайт](https://x.ua) `код`");
        let spans = from_entities(&text, &ents, 0);
        assert_eq!(&text[spans[0].start..spans[0].end], "жир");
        assert_eq!(&text[spans[1].start..spans[1].end], "сайт");
        assert_eq!(spans[1].target.as_deref(), Some("https://x.ua"));
        assert_eq!(to_markup(&text, &spans), "🦀 **жир** [сайт](https://x.ua) `код`");
    }

    #[test]
    fn custom_emoji_entities() {
        let text = "так 🦀 і 🔥";
        let ents = vec![
            tl::types::MessageEntityCustomEmoji { offset: 4, length: 2, document_id: 77 }.into(),
            tl::types::MessageEntityCustomEmoji { offset: 9, length: 2, document_id: 78 }.into(),
        ];
        let spans = from_entities(text, &ents, 0);
        assert_eq!(&text[spans[0].start..spans[0].end], "🦀");
        assert_eq!(spans.iter().map(|s| s.emoji_id()).collect::<Vec<_>>(), vec![Some(77), Some(78)]);
        // Editing writes them as `![🦀](tg://emoji?id=77)`, and sending turns that back into entities.
        let markup = to_markup(text, &spans);
        assert_eq!(markup, "так ![🦀](tg://emoji?id=77) і ![🔥](tg://emoji?id=78)");
        let (plain, back) = parse(&markup);
        assert_eq!(plain, text);
        assert_eq!(back, ents);
        // Not an emoji: no id, or a long label.
        assert!(!parse("![x](tg://emoji?id=ab)").1.iter().any(|e| matches!(e, tl::enums::MessageEntity::CustomEmoji(_))));
    }

    #[test]
    fn preview_keeps_custom_emoji() {
        let emoji = |start, end, id: i64| Span { start, end, style: Style::CustomEmoji, target: Some(id.to_string()) };
        let text = "a\n🦀 b 🔥";
        let spans = vec![emoji(2, 6, 7), emoji(9, 13, 8), Span { start: 9, end: 13, style: Style::Spoiler, target: None }];
        let preview = "Ви: a 🦀 b 🔥";
        let got = preview_spans(preview, text, &spans);
        // The one under the spoiler is left out, the other moves past "Ви: ".
        assert_eq!(got.len(), 1);
        assert_eq!(&preview[got[0].start..got[0].end], "🦀");
        assert_eq!(got[0].emoji_id(), Some(7));
        assert!(preview_spans("Фото", text, &spans).is_empty());
    }

    #[test]
    fn shifted_entities() {
        let text = "📎 Файл\nпідпис";
        let shift = "📎 Файл\n".len();
        let ents = vec![tl::types::MessageEntityBold { offset: 0, length: 6 }.into()];
        let spans = from_entities(text, &ents, shift);
        assert_eq!(&text[spans[0].start..spans[0].end], "підпис");
    }

    #[test]
    fn hidden_links() {
        assert!(!super::hidden_link("example.com", "https://example.com"));
        assert!(!super::hidden_link("https://www.Example.com/", "https://example.com"));
        assert!(!super::hidden_link("t.me/durov", "https://t.me/durov"));
        assert!(super::hidden_link("click here", "https://evil.example"));
        assert!(super::hidden_link("https://bank.com", "https://bank.com.evil.example"));
        assert!(!super::hidden_link("@durov", "@durov"));
        assert!(!super::hidden_link("#rust", "#rust"));
        assert!(!super::hidden_link("Олена", "tg://user?id=42"));
        let (text, ents) = super::parse("[Олена](tg://user?id=42) привіт");
        assert_eq!(text, "Олена привіт");
        assert!(matches!(&ents[0], tl::enums::MessageEntity::TextUrl(u) if u.url == "tg://user?id=42" && u.length == 5));
    }
}

