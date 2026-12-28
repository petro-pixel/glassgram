# Glassgram

**English** · [Українська](README.uk.md)

A desktop Telegram client in Rust with a **Liquid Glass** style interface.

<!-- progress -->
**Roadmap progress: 85%** `█████████████████░░░` — 148 done, 24 partial, 17 to go ([ROADMAP.md](ROADMAP.md))
<!-- /progress -->

<p>
  <img src="assets/screenshots/dark-en.png" width="49%" alt="Glassgram, dark theme">
  <img src="assets/screenshots/light-en.png" width="49%" alt="Glassgram, light theme">
</p>

[![ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/K8Z3299QVD)

- **MTProto**: [grammers](https://codeberg.org/Lonami/grammers): sign-in by phone number (code via the app, SMS or email) or QR code, 2FA, chats, history, replies, editing and deleting, live updates
- **Media**: avatars, photos, stickers with a disk cache (`~/.local/share/glassgram/cache`); sending files and stickers; voice and audio with a waveform, seeking and speed, a music player bar with the chat's music as its queue (cover art, repeat, shuffle, playlist), voice messages in the same bar, and profile music (also saving your own); GIFs, round videos and webm stickers right in the chat, a video player with full screen and picture-in-picture that streams large videos instead of downloading them first; voice recording (needs ffmpeg with `ffplay`)
- **Chats**: forums with topics, channel comments, folders and archive, pinning, muting, drafts, "online" and "typing…" statuses
- **Search**: global (the field above the chat list, with Chats, Channels, Apps, Posts and Media tabs) and in-chat (🔍 in the header)
- **Formatting**: Telegram entities are shown, markup is converted when sending
- **Messages**: forwarding, multi-select, silent and scheduled sending, bot buttons and games (the game card or its "Play" button opens the game in the browser), giveaway cards (a click says whether you take part or won), Premium gift code links and cards (who gave it, "Use link" activates it), pasting from the clipboard, file progress
- **Notifications**: system ones on Linux, Windows and macOS with "Reply" and "Mark as read" buttons (Linux, Windows), sounds with the account's ringtones and a chat's own sound, a counter in the window title, a tray icon
- **Languages**: Ukrainian and English built into the code (always offline), every language Telegram Desktop offers (Settings → Language lists them with native names, "beta" and how much is translated; a click downloads the pack, caches it and switches at once, no restart), plus localisation files (`locales/*.json`, see below)
- **Accounts**: several accounts, switched in the menu under the name in the header (`src/accounts.rs`)
- **Settings** (⚙): language, theme (dark, light, system) with Auto-Night Mode (follow the system or a nightly schedule) and a quick day/night toggle in the account menu, interface scale, notifications, autoplay, SOCKS5 and MTProto proxies (several, switched on the fly, with ping), privacy, active sessions, local passcode; stored in `~/.local/share/glassgram/settings`
- **Settings layout** as in Telegram Desktop: My Account (name, bio, username with availability check and its QR code, profile photo, name and profile colour with a background pattern and a live preview, emoji status for a chosen term) · My Stories (stories saved to the profile, albums and the archive) · Notifications · Privacy and Security · Chat Settings · Folders · Advanced · Devices · Language · My Stars (balance and history with All / Incoming / Outgoing tabs; a click on a transaction shows its details) · Telegram Business (location, opening hours, quick replies, greeting and away messages, chatbots, links to chat; a promo without Premium)
- **Send queue**: text messages, files, voice and round video messages show up at once (clock), are retried while offline and survive a restart; failed ones get a red mark with Retry / Delete
- **Glass**: real blur via a wgpu shader (`src/blur.rs`, `src/glass.wgsl`); without wgpu — a vector fallback; the specular light tilts with the pointer and drifts ("dynamic glass")
- **UI**: egui / eframe (wgpu), our own glass renderer — `src/glass.rs`

## Installing

Ready builds are on the [Releases](https://github.com/petro-pixel/glassgram/releases) page; they already
contain the Telegram API keys and ffmpeg, so you only sign in with your phone number:
- **Windows**: `Glassgram-<version>-setup.exe`;
- **Linux**: `Glassgram.flatpak` — `flatpak install --user Glassgram.flatpak`, then `flatpak run io.github.petro_pixel.Glassgram`.

### Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).
The Windows installer and `glassgram.exe` are built and signed by GitHub Actions (`.github/workflows/release.yml`)
from this repository; the bundled `ffmpeg.exe` is the upstream build and is not signed by us.

- Committers and reviewers: [petro-pixel](https://github.com/petro-pixel)
- Approvers: [petro-pixel](https://github.com/petro-pixel)

Privacy: this program will not transfer any information to other networked systems unless specifically
requested by the user or the person installing or operating it. It connects only to the Telegram servers to run
your account, and opens bot mini apps and links only when you do.

## Running from source

```sh
cargo run --release -- --demo   # demo with made-up chats (in English), no network
cargo run --release             # real account
```

On Linux the build needs WebKitGTK for mini app windows: `sudo apt install libwebkit2gtk-4.1-dev pkg-config`
(`sudo dnf install webkit2gtk4.1-devel` on Fedora, `sudo pacman -S webkit2gtk-4.1` on Arch); the version from the distribution's repositories is used. Windows (WebView2) and macOS (WKWebView) need nothing extra.

A build from source needs an `api_id` and `api_hash` from <https://my.telegram.org> → *API development tools*.
Enter them in the sign-in window or pass them via the `TG_API_ID` / `TG_API_HASH` variables. To build them
into the binary as the releases do, set `GLASSGRAM_API_ID` / `GLASSGRAM_API_HASH` while building (`build.rs`); add `--features no-key-screen`
to drop the key screen as well (without a connection the app offers "Retry" instead).

The session and credentials are stored in the data folder: `~/.local/share/glassgram/` on Linux,
`%APPDATA%\glassgram\` on Windows, `~/Library/Application Support/glassgram/` on macOS.

Voice, audio, video and recording need ffmpeg (`ffmpeg` and `ffplay`):
- **Linux**: from the distribution (`sudo apt install ffmpeg`, `sudo dnf install ffmpeg`…);
- **Windows**: put `ffmpeg.exe` and `ffplay.exe` next to `glassgram.exe` or anywhere in `PATH`;
- **macOS**: `brew install ffmpeg`.

On Linux the microphone is taken from PipeWire (`pw-record`) when it runs, otherwise from PulseAudio;
`GLASSGRAM_AUDIO=pulse` or `GLASSGRAM_AUDIO=pipewire` forces one. On Windows closing the window hides
Glassgram to the tray; quit from the tray icon's menu.

Windows and macOS builds compile but haven't been tried on real machines yet.

## Translations

Ukrainian and English live in the code. Every other language is a JSON file keyed by the English string:

```json
{ "@name": "Deutsch", "Cancel": "Abbrechen", "{n} votes": { "one": "{n} Stimme", "other": "{n} Stimmen" } }
```

1. Copy [locales/template.json](locales/template.json) (all strings, empty values) to `<code>.json`, e.g. `pl.json`.
2. Set `@name` and translate the values; keep `{placeholders}` as they are. Empty values fall back to English.
   Counted strings (`{"one": "", "other": ""}`) take the [CLDR plural forms](https://www.unicode.org/cldr/charts/latest/supplemental/language_plural_rules.html)
   your language uses: `zero`, `one`, `two`, `few`, `many`, `other`.
3. Put the file into the `locales` folder next to the session and settings (`~/.local/share/glassgram/locales/`)
   and pick the language in Settings → Language. No rebuild needed.
4. To ship it with the app, add it to `locales/` and to `BUILTIN` in `src/i18n.rs`.

Languages from Telegram's list come from translations.telegram.org: their packs are keyed by Telegram Desktop keys, and
[locales/tdesktop-keys.json](locales/tdesktop-keys.json) maps our English strings to those keys (only exact meaning matches;
`{"key", "args"}` renames placeholders; plural keys like `lng_xxx#few` are picked by the language's CLDR rule). A string is looked up in a localisation file first, then in the Telegram pack, then shown in English.

## Structure

| File | What it does |
|---|---|
| `src/backend.rs` | Tokio thread: the `Cmd` / `Ev` protocol with the UI, the `Worker` (connection, dialogs, history) dispatching commands to feature handlers |
| `src/backend/types.rs` | Data handed to the UI: chats, messages, media, folders, privacy, presence |
| `src/backend/loader.rs`, `src/backend/convert.rs` | Background image downloads with a disk cache; Telegram objects → our types (tests on recorded server replies in `convert/tests.rs`) |
| `src/backend/updates.rs`, `src/backend/upload.rs` | Live updates and QR login loops; sending files, downloads, media cache |
| `src/backend/login.rs`, `src/backend/sessions.rs` | Signing in (phone or email code, binding a login email, 2FA, QR) and out; active sessions |
| `src/app/games.rs`, `src/backend/games.rs` | Bot games: the high scores box (`messages.getGameHighScores`) and "Share game" in the message menu |
| `src/backend/sending.rs`, `src/backend/scheduled.rs`, `src/backend/inline.rs` | Sending, editing, deleting, reactions, votes; scheduled messages; inline bots and buttons, bot games |
| `src/backend/dialogs.rs`, `src/backend/folders.rs`, `src/backend/topics.rs`, `src/backend/comments.rs` | Chat list actions, folders, forum topics, channel comments |
| `src/backend/account.rs`, `src/backend/outbox.rs` | Own profile, username and photo; one send attempt from the queue (text, or files uploaded in the background) |
| `src/cache.rs` | Local cache of dialogs, messages and the send queue (SQLite via `libsql`) |
| `src/blur.rs`, `src/blur/content.rs`, `src/glass.wgsl` | GPU blur: background into a texture → Gaussian → glass panels as Liquid Glass slabs: a lensing rim with dispersion, light along the edge and depth, a frosted, slightly magnifying middle that darkens or lightens against the content under it so text stays legible; the clear variant and a scroll edge that softens content under the floating header; the chat content under the header and composer is tessellated again (text as soft pills, pictures from thumbnails) over a copy of the background and blurred for the bars |
| `src/glass.rs`, `src/glass/chat_tone.rs` | Live background, glass panels (gradient, specular rim, refraction halo, shadow; controls inside a glass panel become plain fills, never glass on glass), buttons, fields, avatars, glass behind egui menus and tooltips, accessibility modes, the open chat's theme colours for bubbles; the light direction tilts with the pointer ("dynamic glass") and the theme crossfades |
| `src/glass/palette.rs` | Telegram's peer colours: the 7 built-in name colours, the server's extra and profile colours, multi-tone stripes |
| `src/app.rs` | `App`: state, events (`push_event`), user actions (`apply`), the frame loop |
| `src/app/history.rs`, `src/app/bubbles.rs` | The open chat: history, header, overlays; drawing bubbles, albums, media cards, reactions |
| `src/app/composer.rs`, `src/app/recording.rs` | The message field: text, files, stickers, emoji, inline bots; voice and round video recording |
| `src/app/dictation.rs`, `src/backend/dictation.rs` | Dictation: a recording turned into text at the field's cursor (`transcribeAudioFile`), recognised languages |
| `src/app/bot_previews.rs`, `src/backend/bot_previews.rs` | A bot's preview screenshots and clips in its info (`bots.getPreviewMedias`), opened full-size (clips loop), per language and editable for our own bots (`bots.getPreviewInfo`, add / move / delete) |
| `src/app/media.rs`, `src/app/dialogs.rs` | Audio player, video clips, photo viewer; export, forward, schedule boxes |
| `src/app/videoplayer.rs` | Video player: seek bar, volume, speed, full screen, picture-in-picture |
| `src/backend/stream.rs` | Streaming large videos: a local HTTP server (127.0.0.1) serving byte ranges fetched from Telegram on demand |
| `src/app/login.rs`, `src/app/accounts_ui.rs` | Sign-in screens and the passcode lock; the account menu and the other accounts in the background |
| `src/app/forum.rs`, `src/app/comments.rs`, `src/app/folders.rs` | Forum topics, channel comments, folder editor with tag colours, folder tags on chat rows, recommended folders |
| `src/app/chatview.rs`, `src/backend/chatview.rs` | Chat view extras: pinned bar and list, jump buttons (down / mentions / reactions), "Seen by", view counters, protected content |
| `src/app/chatedit.rs`, `src/backend/chatedit.rs` | "Edit group / channel": photo, title, description, member permissions, slow mode, allowed reactions, hidden members, anti-spam |
| `src/app/birthdays.rs`, `src/backend/birthdays.rs` | Birthdays: reminder above the chat list, birthday in user info and in My Account |
| `src/app/botstart.rs`, `src/backend/botstart.rs` | Bot deep links `t.me/<bot>?start=…`: Start bar with the parameter |
| `src/app/attachbots.rs`, `src/backend/attachbots.rs` | Attachment menu bots: the list in the 📎 menu, adding from `t.me/<bot>?startattach`, removing |
| `src/app/urlauth.rs`, `src/backend/urlauth.rs` | Logging in to websites with Telegram: "Log in" buttons and links (`requestUrlAuth`) |
| `src/app/similar.rs`, `src/backend/similar.rs` | "Similar channels" tab in a channel's info |
| `src/app/music.rs`, `src/backend/music.rs` | Music player bar and playlist: the chat's music as the queue (`messages.search`), repeat, shuffle, cover art, voice messages; a user's profile music (`users.getSavedMusic`), saving our own (`account.saveMusic`), `reportMusicListen` |
| `src/app/sendas.rs`, `src/backend/sendas.rs` | Sending as a channel: the avatar button left of the field and its menu (`channels.getSendAs`, `messages.saveDefaultSendAs`) |
| `src/app/saved.rs`, `src/backend/saved.rs` | Saved Messages split by source: "All" and one tab per chat; reaction tags (custom emoji too) as filters, renaming them |
| `src/app/chatsearch.rs` | In-chat search panel: type and sender filters, results |
| `src/app/searchtabs.rs`, `src/backend/searchtabs.rs` | Global search tabs: channels, apps (popular mini app bots), public posts, media |
| `src/app/stories.rs`, `src/backend/stories.rs` | Stories: strip above the chat list and the viewer (video with sound, replies, reactions, stealth mode) |
| `src/app/story_post.rs`, `src/backend/story_post.rs` | Posting a story: "+" in the strip, the box with preview, caption, privacy with exceptions, albums, duration, profile and channel choice, the photo editor, editing and deleting our stories |
| `src/app/profile_stories.rs`, `src/backend/profile_stories.rs` | Stories in profiles: the pinned grid with album chips in chat info, Settings → My Stories with the archive, views and the viewers list of our own stories (read only) |
| `src/app/confirm.rs` | "Open this link?" for hidden links and "Run this file?" for received programs |
| `src/app/gifts.rs`, `src/backend/gifts.rs` | "Gifts" tab in a profile |
| `src/app/stars.rs`, `src/backend/stars.rs` | Settings → My Stars: balance and transaction history (read only) |
| `src/app/business.rs` (+ `business/`), `src/backend/business.rs` | Settings → Telegram Business: location (with map point), opening hours, quick replies (text & media, live updates), greeting/away messages and intro (with sticker & empty-chat card), chatbot rights/recipients (`bots.rs`), chat links (`t.me/m/…`) |
| `src/app/textures.rs` | Pictures on the GPU with a memory budget; dropped ones come back from the disk cache |
| `src/app/emojikw.rs`, `src/backend/emojikw.rs` | Emoji suggestions while typing `:word` |
| `src/app/custom_emoji.rs`, `src/backend/custom_emoji.rs` | Custom emoji in message text, chat list previews, reactions and tags: pictures drawn over the fallback emoji or on the chip |
| `src/app/emoji_sets.rs` | The user's custom emoji sets (`getEmojiStickers`): tabs of the emoji panel and the longer reaction picker in a message's menu (custom reactions for Premium) |
| `src/app/effects.rs`, `src/backend/effects.rs` | Message effects: the emoji badge by the time, the animation played over the chat, the effects row in the send menu |
| `src/app/viewonce.rs`, `src/backend/viewonce.rs` | View-once and timed photos and videos: the cover, opening once, "expired" afterwards; sending view once |
| `src/app/namecolor.rs`, `src/backend/namecolor.rs` | Name colours of authors and reply stripes, emoji status after names (live, until it runs out), background patterns in quotes, profile covers in info; name colour, profile colour, pattern and emoji status pickers in My Account |
| `src/app/report.rs`, `src/backend/report.rs` | "Report" box for messages |
| `src/app/quote.rs`, `src/backend/reply.rs` | Replies with a quote and in another chat |
| `src/app/newchat.rs`, `src/backend/newchat.rs` | "New chat": contacts, new group, new channel with its type, link and subscribers |
| `src/app/privacy.rs`, `src/backend/privacy.rs` | Privacy rule exceptions (always / never allow) and global switches: new non-contact chats, read time, who can message me (everybody, contacts and Premium, or paid messages with a Stars price); sensitive content filtering |
| `src/app/password.rs`, `src/backend/password.rs` | Two-step verification: turning the cloud password on and off, changing it, its hint and recovery email (SRP, the code sent to the email) |
| `src/app/polls.rs`, `src/backend/polls.rs` | Polls: the card (pictures, country limits), the "New poll" box (polls and quizzes, pictures), voters per answer, adding answers |
| `src/app/todo.rs`, `src/backend/todo.rs` | Checklists: the card, ticking and adding items, the "New checklist" box |
| `src/errlog.rs` | Error log file, panic hook, report for the developer |
| `src/app/selfdestruct.rs`, `src/backend/selfdestruct.rs` | "Delete my account if away for…" |
| `src/app/account_actions.rs`, `src/backend/account_actions.rs` | "Change Number" (warning, new number with its country, code) and "Delete my account" (reason, typed confirmation and the 2FA password, then local logout) |
| `src/app/dice.rs`, `src/backend/dice.rs` | Emoji games (🎲 🎯 🏀 ⚽ 🎰 🎳): sending and outcomes |
| `src/app/storage.rs`, `src/backend/storage.rs` | "Data and storage": cache usage by type, clearing, size limit |
| `src/app/stats.rs`, `src/app/stats_chart.rs`, `src/backend/stats.rs` | Channel and supergroup statistics: overview, graphs drawn from Telegram's chart JSON (tooltip, legend), recent posts and a post's own page (views, reactions, public shares), top members; requests sent to the statistics DC |
| `src/app/adminlog.rs`, `src/backend/adminlog.rs` | "Recent actions" admin log; author signatures and the discussion group of a channel |
| `src/app/manage.rs`, `src/backend/manage.rs` | "Manage" box: administrators and their rights and titles, restricted and removed members |
| `src/app/boosts.rs`, `src/backend/boosts.rs` | Boost box of a channel or supergroup: level and progress, boosting with a Premium slot or reassigning one, boosters and the boost link for admins, `t.me/boost/…` links |
| `src/app/transfer.rs`, `src/backend/transfer.rs` | Transferring a group's or channel's ownership from the admin editor: confirmation, security check, cloud password (SRP) |
| `src/app/takeout.rs`, `src/backend/takeout.rs` (+ `takeout/sections.rs`), `src/app/history_import.rs`, `src/backend/history_import.rs`, `src/demo/takeout.rs` | "Export Telegram data" (Settings → Advanced): takeout session with DC media downloads, chats, left channels, stories archive, profile photos, misc data, HTML / JSON, checkpoint resume, progress/stop, 24-hour wait; chat history import (`initHistoryImport`) |
| `src/app/invites.rs`, `src/backend/invites.rs` | Invite links (name, expiry, limit, approval; revoke, delete) and join requests |
| `src/app/chatlists.rs`, `src/backend/chatlists.rs` | Shared folders by link: adding, new chats, leaving |
| `src/app/stickers.rs`, `src/backend/stickers.rs` | The sticker panel, the sticker set box, set search and order, favourite stickers, saved GIFs |
| `src/app/own_stickers.rs`, `src/backend/own_stickers.rs` | Our own sticker and custom emoji sets: creating one from pictures and videos (WEBP / WEBM conversion), adding, changing, moving and removing stickers, renaming and deleting a set, "Add to sticker set" |
| `src/app/autodl.rs` | Automatic media download by chat type and video size; photos held back in `backend/media.rs` |
| `src/app/autodelete.rs`, `src/backend/autodelete.rs` | Auto-delete timers: the default for new chats, a chat's own |
| `src/app/wallpapers.rs`, `src/backend/wallpapers.rs`, `src/wallpaper.rs` | Chat backgrounds and themes: the gallery, a picture from a file, a chat's own wallpaper (uploaded from a file, for both sides with Premium) and theme, channel wallpapers by boost level; fills and patterns drawn on the CPU |
| `src/app/langpack.rs`, `src/backend/langpack.rs` | Settings → Language: Telegram's language list, downloading and caching packs (`langpacks/`), refreshing them with `getDifference`, live switching |
| `src/app/websites.rs`, `src/backend/websites.rs` | "Logged in with Telegram": connected websites, disconnecting them |
| `src/app/login_security.rs`, `src/backend/login_security.rs` | Login email (the masked address, changing it by a code) and passkeys (list, delete) in Privacy and Security |
| `src/app/calls.rs`, `src/backend/calls.rs` | The "Calls" box (call log) and call cards in history |
| `src/app/communities.rs`, `src/app/communities_list.rs`, `src/app/communities_edit.rs`, `src/backend/communities.rs` | Communities: joined communities and their linked chats/bots, folding rows with unread totals in all chats, folders and archive, pinning/muting, hidden links, join requests, bans, and live updates |
| `src/app/links.rs`, `src/app/botbuttons.rs` | Where a click on a link, mention, hashtag or command goes; bot buttons under messages |
| `src/app/editmedia.rs`, `src/backend/editmedia.rs` | Editing media messages: caption, replacing the photo or file |
| `src/app/richtext.rs` | Formatting bar over selected text in the composer, formatting shortcuts |
| `src/app/updates.rs`, `src/selfupdate.rs`, `src/demo/updates.rs` | Updates of Glassgram itself: the GitHub release check, the "Version X is out" bar with the release notes, "Updates" in Settings → Advanced; on Windows the installer downloaded, checked against its SHA-256 and run as the app quits |
| `src/app/spellcheck.rs`, `src/spell.rs` | Spell checking in the composer: red wavy underlines, the suggestions menu, "Spell checker" in Settings → Advanced; Hunspell dictionaries (`spellbook`) downloaded on demand, the personal dictionary |
| `src/app/sendbox.rs`, `src/app/spoiler.rs`, `src/zip.rs` | "Send files" box (previews, caption, compression, spoiler, caption above, folders and "one archive" packed into zip); spoiler cover over hidden media |
| `src/app/webapp.rs`, `src/backend/webapp.rs`, `src/webview.rs` | Mini apps: server requests, the WebView window process (`glassgram --webview`) and its bridge |
| `src/app/widgets.rs`, `src/backend/widgets.rs` | HTML widgets in bot messages: the card in the bubble, the widget's window in the WebView process (no network, the `TelegramWidget` bridge), requests to the bot, shared-state polling, live state updates |
| `src/app/contacts.rs`, `src/backend/contacts.rs` | "New contact" box, add / delete contact and block from user info, blocked list in Privacy and Security |
| `src/app/translate.rs`, `src/backend/translate.rs` | "Translate" window from the message menu; whole-chat translation: the translate bar under the header, batched `messages.translateText`, `messages.togglePeerTranslations` (`translate/detect.rs` guesses a chat's language) |
| `src/app/aitext.rs`, `src/backend/aitext.rs` | Voice and round video transcription ("→A", live `updateTranscribedAudio`, thumbs, kept in the cache), AI summaries of long posts in another language or tone |
| `src/app/aicompose.rs`, `src/backend/aicompose.rs` | AI editor of the draft: proofread, emoji, translate, tones (`composeMessageWithAI`, `aicompose.getTones`) |
| `src/app/giveaways.rs`, `src/backend/giveaways.rs` | Giveaway and results cards, "About the giveaway" (`payments.getGiveawayInfo`) |
| `src/app/giftcodes.rs`, `src/backend/giftcodes.rs` | Premium gift code box (`t.me/giftcode/…`, `payments.checkGiftCode` / `applyGiftCode`) and gift code cards |
| `src/app/ephemeral.rs`, `src/backend/ephemeral.rs` | Bot replies only you see (ephemeral messages): media/rich cards, buttons, replies (`inputReplyToEphemeralMessage`), forwarding, welcome dismiss, and Guest AI bots (`@` mentions in any chat, `via AI`) |
| `src/app/factcheck.rs`, `src/backend/factcheck.rs` | Fact checks under messages (`getFactCheck` for shown `need_check` messages, folding, country names, kept in the cache), adding and editing them for checkers (`editFactCheck` / `deleteFactCheck`), member tags by author names |
| `src/app/member_tags.rs`, `src/backend/member_tags.rs` | Member tags: "Add tag" / "Edit tag" in a member's menu (`editChatParticipantRank`), tags in the members list from the raw participants, live `updateChatParticipantRank` |
| `src/app/calendar.rs` | "Jump to date" calendar over the chat (the request is `Cmd::JumpToDate` in `src/backend/chatview.rs`) |
| `src/app/notify.rs`, `src/backend/notify.rs` | Notifications for chats: private / groups / channels defaults, exceptions, resolving a chat's mute state from its category |
| `src/app/alerts.rs` | Message notifications: "Reply" and "Mark as read" buttons, a click opens the chat, one notification per chat with a counter (Linux) |
| `src/app/proxy.rs`, `src/backend/proxy.rs` | Proxies: the saved list with pings, switching without a restart, `t.me/proxy` links, proxy-sponsored channel (`help.getPromoData`); a local SOCKS5 bridge for grammers that forwards straight, via SOCKS5 or in MTProxy's obfuscated / fake-TLS (`ee`) transport |
| `src/app/sounds.rs`, `src/backend/sounds.rs` | Notification sounds: the built-in chime, saved ringtones (list, add, delete, cached files), a chat's own sound, reaction notification settings |
| `src/app/sponsored.rs`, `src/backend/sponsored.rs` | Sponsored messages in channel history (after the newest post and between posts, media ads): "Ad" bubble, view and click reports, "About this ad", reporting, hiding for Premium |
| `src/app/suggest.rs`, `src/backend/suggest.rs` | Link previews (in bubbles and above the composer), @mention and bot command suggestions, "Start" for bots |
| `src/backend/invoices.rs` | Bot invoices as cards (no paying) |
| `src/app/share.rs`, `src/backend/share.rs` | "Location" and "Contact" in the 📎 menu |
| `src/app/paid.rs`, `src/backend/paid.rs` | Paid messages beyond the own price: the bar and "Remove fee" (with a refund) for someone who pays us, people exempt from the fee and the link for free messages in Privacy → Messages, opening such links, a group's price or a channel's direct messages in its Edit box, the service messages about them (no paying) |
| `src/app/instant_view.rs`, `src/backend/instant_view.rs` | Instant View: the "Instant View" button on link previews and the article reader (`messages.getWebPage`, `Page` blocks incl. tables, maps, channel cards, inline emoji/images) |
| `src/app/rich_message.rs`, `src/backend/rich_message.rs` | Rich messages in the bubble: layout, tables, maps, channel cards, inline emoji/images, files, music playlist (profile save & listen reporting), buttons, translation (`translateRichMessage`), and formatted rich quotes |
| `src/app/info.rs`, `src/backend/info.rs` | Chat info column: profile, members, shared media, per-chat notifications, leave / clear / delete |
| `src/app/settings_pages.rs` | Settings pages (Telegram Desktop layout), My Account editor |
| `src/app/photoedit.rs`, `src/app/photoedit/` | Photo and clip editor in the "Send files" box and for sent photos: crop with aspect presets, rotate, straighten, flip, drawing with blur and an eraser (`brush.rs`), text in three styles and fonts, emoji (`stickers.rs`); rendered on a thread (`render.rs`, `vello_cpu`) into a temporary file; GIFs and videos trimmed, muted and rendered through ffmpeg (`clip.rs`) |
| `src/app/userqr.rs`, `src/draw.rs` | QR code of a public username in six designs, drawn on the CPU (`vello_cpu`): copy, save as PNG |
| `src/app/layout.rs` | Window layout modes: narrow (one column), normal, wide (chat info as a third column) |
| `src/app/motion.rs` | Spring animations (Apple-style, 150–350 ms): new bubbles, the folder tab capsule and list slide, column transitions; "Reduce motion" snaps them |
| `src/app/theme.rs` | Which of light/dark is in force: Auto-Night Mode (off, follow system, or a nightly schedule), the day/night crossfade, and the pointer-driven "dynamic glass" light |
| `src/app/premium.rs` | The "Telegram Premium" offer box shown where a feature needs Premium |
| `src/app/hotkeys.rs` | Keyboard shortcuts |
| `src/app/a11y.rs` | Accessibility: screen reader names for chat rows, messages and dialogs (AccessKit), the keyboard focus ring, Esc and arrows in menus, focus trapped inside open dialogs |
| `src/app/outbox.rs` | Send queue: pending/failed bubbles, retries with backoff |
| `src/app/chatlist.rs` | Folder column and tabs, dragging pinned chats and folders |
| `src/player.rs` | Voice, audio and video sound via `ffplay`: pause, seeking, speed, volume |
| `src/video.rs` | Video frames via `ffmpeg` into an egui texture: GIFs, round videos, videos, webm stickers; `.tgs` stickers from `src/lottie.rs` |
| `src/lottie.rs` | Animated (Lottie) stickers drawn on the CPU: `velato` + `vello_cpu`, with limits for untrusted files |
| `src/camera.rs` | Video message recording: camera + microphone → MP4, round preview; the microphone for all recordings (`Mic`) |
| `src/recorder.rs` | Voice recording via `ffmpeg`, level and waveform |
| `src/export.rs` | HTML and JSON writers for chat history and the account export |
| `src/platform.rs`, `src/platform/portal.rs` | Everything that differs between Linux, Windows and macOS: folders, ffmpeg/ffplay, notifications; the safe openers for links (`open_url`) and received files (`open_file`, `safe_file_name`), private temp files; inside Flatpak notifications and opening go through the XDG portals |
| `src/settings.rs` | Settings and saving them |
| `src/lock.rs` | Local passcode (salt + SHA-256) |
| `src/tray.rs`, `src/logo.rs`, `src/badge.rs` | Tray icon (`ksni` on Linux, `tray-icon` on Windows and macOS), the app logo, and the unread badge on the taskbar or dock icon |
| `src/icons.rs`, `assets/icons/` | Vector icons: Lucide SVG files (24×24), parsed with `roxmltree` and flattened with `kurbo` |
| `src/i18n.rs`, `src/i18n/plural.rs`, `locales/` | UI language: `l!`/`lf!`/`lp!` (counted, CLDR plural rules) for Ukrainian and English, JSON localisation files and Telegram packs (via `tdesktop-keys.json`) for the rest |
| `src/format.rs` | Telegram entities ↔ markup, formatted text for egui, fonts (Ubuntu, Noto Color Emoji) |
| `src/emoji.rs`, `assets/emoji.txt`, `src/app/emojipanel.rs` | Emoji 17.0: the panel list by category (generated from Unicode's `emoji-test.txt`), skin tones, the emoji tab and big-emoji messages |
| `src/demo.rs`, `src/demo/` | Demo data; `demo::handle` only dispatches, each group of commands is answered in `src/demo/<feature>.rs` |
| `build.rs` | Telegram API keys from the build environment (masked), the Windows exe icon |
| `packaging/`, `.github/workflows/release.yml` | Windows installer (Inno Setup), Flatpak manifest, `.desktop`, metainfo, icons; release builds |
| `.github/workflows/ci.yml` | Build and tests on Linux, Windows and macOS for every push and pull request |

## Controls

- Right-click a message for the menu: reply, copy, edit, delete.
- Double-click — reply. Click the reply bar above the field to quote a part of the message or to reply in another chat.
- Esc cancels a reply or edit and closes the sticker panel.
- 📎 — send files (or drag them into the window, or paste them): a box shows what goes, with the caption (the composer text), "Compress images", "Hide with spoiler", "Caption above media" and (one photo or video in a private chat) "View once"; more files dropped on it join it. A dropped folder goes as a zip archive; with several items, "Send as one archive" packs them all into one. Right click on 📎: send without compression, create a poll or quiz, create a checklist, and the attachment menu bots allowed in this chat (a click opens the bot's mini app for the chat, a right click removes it from the menu); a `t.me/<bot>?startattach` link asks to add its bot there first. A "Log in" button under a bot message (or a link to a site that supports it) asks "Log in to <domain> as <name>?", optionally letting the bot message you; "Don't log in" opens the plain address. A click on a checklist item ticks it; "View results" under a public poll lists who voted for what; a poll's menu retracts your vote or stops your own poll. A poll can carry a picture and a picture per answer (attach them in the "New poll" box with the picture buttons), and one limited to some countries says so under its title. A photo or video under a spoiler opens with a click. A view-once or timed photo or video shows a cover: a click opens it once, then it expires. Editing a photo or file ("Edit" in its menu): ⟳ in the "Editing" bar replaces it (right click — without compression), or drop a file on the chat.
- 🙂 — sticker panel: emoji (a search field and the recent emoji on top; right click or a long press on 👋 and other people picks the skin tone, remembered for that emoji; below the field a strip of your custom emoji sets, and with Premium a click on one inserts it as `![😀](tg://emoji?id=…)`; Settings → Chat Settings has the default tone and the "Large emoji" switch; the ⌄ button in a message's menu shows more reactions, custom ones for Premium), GIF (saved GIFs), 🔍 (search sticker sets; empty — trending), ★ favourite and 🕒 recent stickers, then the installed sets; ⚙ — your sets: order (↑/↓) and removing; "Your sets" lists the sets you made and ＋ creates a new one: a name, a `t.me/addstickers/…` link checked as you type, stickers or custom emoji, pictures and videos with an emoji each (converted to 512 px WEBP / WEBM, 100×100 for emoji). In your set, right click on a sticker: change emoji, move left / right, remove; ＋ adds one; ✎ renames, 🔗 copies the link, 🗑 deletes the set. Right click on a sticker: add to / remove from favourites, view its set. A click on a sticker in a chat (or a `t.me/addstickers/…` link) opens its set: all stickers, "Add" / "Remove", copy link; right click on a sticker in a chat — "View sticker set", "Add to Favourites", "Add to sticker set" (also on a photo), on a GIF — "Save GIF". An emoji typed alone offers matching stickers above the field.
- Click a photo or file — download it to Downloads and open it.
- Right-click a chat: pin, mute, mark as read, archive.
- A wide window shows chat info as a third column beside the chat; a narrow one shows the chat list or the open chat alone, with a back arrow in the chat header (Esc also returns to the list).
- "+" on your avatar at the head of the story strip (or "Add story" in Settings → My Stories) picks a photo or video for a new story: the box previews it and sets the caption, who can see it, how long it stays, screenshots, keeping it on the profile and posting as a channel.
- The eye-off button by the story viewer's close button turns on stealth mode (Premium): after a confirmation, owners won't see your views of the last 5 minutes and the next 25; while it is on the button is highlighted and its tooltip counts down, and during the cooldown it says when the mode comes back.
- Click the chat title in the header to open chat info (Esc closes it): bio/description, links, notifications, members (click opens a private chat; admins right-click a member to promote, restrict or remove them), shared media tabs, a "Stories" tab with a person's or channel's pinned stories (album chips filter them; a click opens the viewer at that story), leave / clear history / delete chat. Admins open invite links, join requests, administrators, restricted and removed users from the "Edit" box (pencil) or, without the right to edit, from the people icon in the header. "Boost channel" / "Boost group" (admins: "Boosts") in a channel's or supergroup's info opens the boost box; so do `t.me/boost/<name>` and `t.me/<name>?boost` links. The owner sees "Transfer channel ownership" / "Transfer group ownership" in an admin's rights editor once every right is ticked. Channels and supergroups whose statistics you may see have "Statistics" there: overview numbers, graphs (hover for the values of a day, click a legend chip to hide a line), recent posts (a click opens a post's own statistics and public shares) and, in groups, the most active members.
- Composer markup: `**bold**`, `__italic__`, `<u>underline</u>`, `~~strike~~`, `||spoiler||`, `<q>quote</q>`, `` `code` ``, ```` ```block``` ````, `[text](https://…)`; the field shows it styled with the markers faded. Selecting text shows a formatting bar above it; shortcuts: Ctrl+B bold, Ctrl+I italic, Ctrl+U underline, Ctrl+Shift+X strikethrough, Ctrl+Shift+M monospace, Ctrl+Shift+P spoiler, Ctrl+Shift+. quote, Ctrl+K link, Ctrl+Shift+N clear formatting.
- Spell checking: misspelled words in the composer get a red wavy underline; a right click on one offers up to five corrections, "Add to dictionary" and "Ignore". Settings → Advanced → "Spell checker" turns it on and off; "Manage dictionaries" picks the languages and downloads their Hunspell dictionaries (the interface and system language and English by default) into `dictionaries/` in the data folder.
- Clicking a hashtag searches for it in the chat; clicking a bot command sends it.
- `@` in a group (and in private chats for Guest AI bots) and `/` at the start of the composer open suggestions (members, AI bots, bot commands): ↑/↓ — select, Enter or click — insert (a command is sent), Tab — insert, Esc — close. The "/" button next to the composer in a bot chat opens the command menu. `:word` (two letters or more, e.g. `:heart`, `:серце`) suggests emoji the same way. In a private chat `/` also lists your Telegram Business quick replies: Enter or a click sends the shortcut's messages (typing `/shortcut` + Enter sends it directly too), Tab inserts `/name`.
- A link preview appears above the composer; ✕ sends the message without it.
- A link preview with an Instant View has an "INSTANT VIEW" button: a click opens the article in a reading window over the chat (links inside open in the browser, 🌐 opens the whole page there); Esc or ✕ closes it.
- Right-click "Send": in a private chat, a row of message effects on top (★ — Premium) sends the message with that effect; then send silently, schedule, or (in a private chat whose last seen time is visible) send when online; "AI editor…" opens a window with the draft rewritten by Telegram's AI (proofread, with emoji, translated or in one of the server's tones), and "Apply" puts it into the field. A message with an effect plays it when it first appears; a click on the effect's emoji by the time plays it again. Hovering an effect previews it over the chat; the "Send files" box has the same row in private chats.
- A chat where every message costs Stars (`send_paid_messages_stars`) shows the price as "⭐ N" at the right of the message field; sending there says that Glassgram can't send paid messages yet instead of failing. Your own price is set in Settings → Privacy and Security → "Who can message me" → "Paid messages".
- In a group or channel that lets you post as a channel you run, a round avatar left of 📎 shows who messages go as; a click lists your account and those channels (Premium-only ones are marked) and picks the default for that chat.
- Right-click 📎: "Location" sends typed or pasted coordinates, "Contact" sends one of your contacts.
- A rich message is drawn in its bubble: headings, lists, quotes, code, inline custom emoji and images, tables, maps, channel cards, pictures, files, music and buttons. A click on a file saves it to Downloads; ▶ on a track plays the message's tracks as a playlist in the music bar (with listen reporting and "Add to profile"); a button with a link shows the address in a tooltip and opens it in the browser; rich messages translate both in the Translate window and inline. A click on a picture, or "Open in full" under a message the server sent only the start of, opens the whole layout in the Instant View reader.
- A chat in another language (where Telegram allows it) shows "Translate to …" under the header: a click shows its messages translated in place, marked "translated" by the time (Telegram Premium), "Show original" switches back. ⚙ on the bar picks the language, "Don't translate …" stops offering that language, "Hide the bar" hides it for the chat; "Translate chat" in the chat's menu in the list brings it back.
- "Select" in the message menu turns on selection mode; Esc leaves it.
- A message of just 🎲 🎯 🏀 ⚽ 🎰 or 🎳 is sent as a game.
- A `t.me/addlist/…` link adds a shared folder; its right-click menu checks for new chats, and deleting it offers to leave its chats.
- Settings → Chat Settings → Chat background: the server gallery (pictures, patterns, colours and gradients), a picture from a file, or the live background; a private chat's info → "Chat wallpaper and theme" sets that chat's own wallpaper (from the gallery or a file; "Also for …" sets it for both, with Premium) and emoji or gift theme, whose colours tint the chat's bubbles. Channel and group admins get the same row once the boost level allows it; below that the box says which level is needed and offers "Boost".
- Settings → Chat Settings → Accessibility: reduce transparency (solid glass), increase contrast, reduce motion (a still background).
- Settings → My Account → "Change Number" moves the account to a new number: a warning, the number with its country (picked from the list or recognised from the code), then the code sent to it. "Delete my account" at the bottom of My Account and of Privacy and Security takes two steps: what is lost with an optional reason, then typing DELETE (and the two-step verification password, if set) unlocks the red button; Enter never confirms it. In `--demo` nothing is deleted.
- Updates: on start and once a day Glassgram asks GitHub for the latest release; a newer one shows a bar at the bottom of the chat list with "What's new", "Skip" and "Update". On Windows "Update" downloads the installer, checks its SHA-256 against the release and installs it when you press "Restart"; on Linux and macOS it opens the release page. Settings → Advanced → "Updates" turns the check off (GitHub sees your IP address) and has "Check now".
- Settings → Advanced → "Automatic media download" picks what loads on its own in private chats, groups and channels; other media show an arrow and load on a click.
- Settings → Advanced → "Export Telegram data": tick the account info, contacts, sessions, chat types (public groups can be limited to your own messages), left channels, archived stories, profile photos, misc data (stickers, saved GIFs, drafts), and media types with a size limit, pick HTML, JSON or both and the folder (Downloads by default); the export runs in the background with takeout-wrapped media downloads, checkpoint resume, a progress bar and a Stop button and ends with "Show my data". On first use Telegram makes you wait 24 hours and says when to come back. "Import chat history…" in the same section imports `.txt` exports from other messengers into a chosen chat. In the demo it writes the demo data to a temporary folder.
- Enter sends, Shift+Enter — new line.
- Jump to a date: the calendar button in chat search, or click a date chip between messages.
- Enter sends, Shift+Enter starts a new line; Settings → Chat Settings switches sending to Ctrl+Enter (Cmd+Enter on macOS) and sets the message text size and the chat list density (compact, standard, large).
- Hotkeys (as in Telegram Desktop): Ctrl+F — search in the chat (or the chat list), Ctrl+K — chat list search, Ctrl+1…9 — folders, Alt+↑/↓ or Ctrl+Tab / Ctrl+Shift+Tab — previous/next chat, Ctrl+E or ↑ in an empty composer — edit your last message, Esc — close the topmost menu or panel, then the chat.
- Keyboard navigation: Tab / Shift+Tab move through the controls (the focused one gets an accent ring), Enter or Space presses it, arrows move between neighbours and step into an open context menu. Screen readers (Orca, NVDA, Narrator, VoiceOver) get names through AccessKit: buttons, chats with their unread count and last message, messages with author, text and time; every row of Settings, the info panel and the media viewer is named too. While a dialog is open, Tab stays inside it, Esc closes it and focus returns to where it was.
- In `--demo`, a message containing `#offline` pretends there is no network (clock → retries → red mark).
- Folders: "+" to the right of the tabs (or at the bottom of the column) — new; right-click a folder — edit or delete; dragging changes the order. Tabs on top or a column on the left — in Settings.
- Pinned chats can be dragged to change their order (in folders and in the archive too).
- ✎ next to search — "New group", "New channel", "Contacts", "Calls" (the call log with "All" and "Missed" tabs, new calls appear live; right-click to delete), "Communities" (the communities you are in; a click unfolds the description and linked chats/bots, a chat opens on click; + creates one, managers link/unlink chats or bots including hidden links, handle join requests, view a member's joined chats and ban/unban, each after a confirmation). In "All chats", folders and the archive a community is a row with the unread total: a click folds or unfolds its chats, right-click to expand, manage, pin or mute.
- Typing in the chat list search shows tabs under it: Chats, Channels, Apps, Posts, Media. Posts are searched with Enter or the "Search posts" button (free searches a day are limited); Esc clears the search and returns to Chats.
- Ctrl+V with an image or copied files sends them.
- ▶ on a voice or audio message plays it; clicking the waveform seeks, the "1×" chip changes the speed. Clicking a video opens the player: the seek bar, volume, speed (0.5–2×), full screen and picture-in-picture (a small window in a corner that keeps playing while you browse chats; drag it to another corner). Keys: Space — play/pause, ←/→ — 5 s back/forward, F — full screen, Esc — leave full screen, then close. "Open in player" (the system one) is in the menu.
- "→A" by a voice message's waveform (beside a round video) transcribes it (Telegram Premium; without it the server's few free tries): a spinner while the server works, then the text under the waveform; a second click folds it. A finished text has thumbs under it (`rateTranscribedAudio`), is kept across restarts, and "→A" also sits on the rows of the Voice tab in the chat info.
- A long channel post shows a "Summary" capsule above its text: a click puts the AI summary in its place, "Show original" in its header brings the text back, and the header's arrow asks for the summary in another language or a tone.
- Playing a music file shows the player bar under the chat header: ⏮ / ⏭ — previous / next track (⏮ after 3 s restarts the track), the line along its bottom seeks, then volume, speed, repeat (playlist → track → off), shuffle and ✕ to close. The bar stays while you switch chats; the next track of the chat starts on its own. Clicking the title opens the playlist. A voice message uses the same bar. Voice messages and music keep their own speed and the volume is remembered. A track shows its cover art when it has one. A music message's menu and the bookmark in the bar add the track to your profile music or remove it; who sees that music is set in Privacy and Security → Music in profile. A user's profile music is a row in their info: a click plays it.
- The pencil on a photo in the "Send files" box opens the photo editor: "Crop" (drag the corners or edges, move the frame; rotate left, flip, aspect presets, the angle slider above the bar), "Draw" (brush, blur or eraser; colour, size, undo), "Text" (click the photo to add text, drag it to move; style, font, colour and size; the smile adds an emoji). Ctrl+Z — undo, Enter — done, Esc — cancel. The edited photo replaces the original in the box; the pencil again continues the same edit. GIFs and videos have the same pencil and a "Trim" tab (start, end, sound). While editing a sent photo, the pencil in the "Editing" bar opens it in the editor.
- 🎤 (the "Send" button when the composer is empty) starts voice recording; ➤ sends, ■ stops for review, Esc cancels.
- Right-click the microphone — record a video message (camera — in Settings or `GLASSGRAM_CAMERA`) or dictate: the speech comes back as text at the field's cursor; "Recognised languages" in the same menu lists what Telegram understands.

## What's done and what's next

The full roadmap with priorities and time estimates is in [ROADMAP.md](ROADMAP.md).
Rules for agents and the design code are in [AGENTS.md](AGENTS.md).

## License

GPL-3.0-or-later, like Telegram Desktop. See [LICENSE](LICENSE).
The Ubuntu font is under the Ubuntu Font Licence, see [assets/fonts/UFL.txt](assets/fonts/UFL.txt).
Colour emoji are [Noto Color Emoji](https://github.com/googlefonts/noto-emoji) under the SIL Open Font License 1.1, see [assets/fonts/OFL-NotoColorEmoji.txt](assets/fonts/OFL-NotoColorEmoji.txt).
Icons are from [Lucide](https://lucide.dev) under the ISC licence, see [assets/icons/LUCIDE-LICENSE.txt](assets/icons/LUCIDE-LICENSE.txt).
Glassgram is an unofficial client and is not affiliated with Telegram FZ-LLC.
