//! A bot's preview media in its profile (`bots.getPreviewMedias`), as Telegram Desktop 7.4.6 shows
//! them: the screenshots and clips a bot's owner put up to show its mini app. The owner also sees
//! them per language (`bots.getPreviewInfo`) and can add, remove and reorder them.

use grammers_client::media::Photo;
use grammers_client::session::types::PeerId;
use grammers_client::{Client, tl};

use super::{Cmd, DocLoc, Emitter, Ev, ImgKey, Loader, PHOTO_PT, Worker, data_dir, reply, upload};
use crate::i18n::{l, lf};

/// One preview: its picture arrives as `ImgKey::Page(id)`.
#[derive(Debug, Clone, PartialEq)]
pub struct BotPreview {
    /// Photo or document id.
    pub id: i64,
    pub video: bool,
}

/// What the server holds for one language.
struct Fetched {
    media: Vec<tl::enums::MessageMedia>,
    /// Languages with their own set (the owner's view only).
    langs: Vec<String>,
    own: bool,
}

impl Worker {
    pub(super) async fn bot_previews_cmd(&mut self, cmd: Cmd) -> Result<(), String> {
        let client = self.client()?;
        let (peer, lang) = match &cmd {
            Cmd::LoadBotPreviews { peer, lang } | Cmd::BotPreviewAdd { peer, lang, .. } | Cmd::BotPreviewDelete { peer, lang, .. } | Cmd::BotPreviewMove { peer, lang, .. } | Cmd::BotPreviewVideo { peer, lang, .. } => (*peer, lang.clone()),
            _ => return Ok(()),
        };
        let bot: tl::enums::InputUser = self.peer_ref(peer)?.into();
        let out = self.out.clone();
        let loader = self.loader.clone();
        tokio::spawn(async move {
            if let Err(e) = run(&client, &out, loader.as_ref(), peer, bot, lang, cmd).await {
                out.send(Ev::Error(e));
            }
        });
        Ok(())
    }
}

async fn run(client: &Client, out: &Emitter, loader: Option<&Loader>, peer: PeerId, bot: tl::enums::InputUser, lang: String, cmd: Cmd) -> Result<(), String> {
    match cmd {
        Cmd::LoadBotPreviews { .. } => {}
        Cmd::BotPreviewVideo { id, .. } => {
            let fetched = fetch(client, &bot, &lang, None).await;
            let doc = fetched.media.iter().find_map(|m| match m {
                tl::enums::MessageMedia::Document(tl::types::MessageMediaDocument { document: Some(tl::enums::Document::Document(d)), .. }) if d.id == id => Some(d.clone()),
                _ => None,
            });
            let doc = doc.ok_or(l!("Відео недоступне", "The clip is unavailable"))?;
            let dir = data_dir().join("media");
            let _ = tokio::fs::create_dir_all(&dir).await;
            let path = dir.join(format!("bp{id}.mp4"));
            if tokio::fs::metadata(&path).await.is_err() {
                let part = path.with_extension("part");
                client.download_media(&DocLoc { doc, thumb: String::new() }, &part).await.map_err(|e| e.to_string())?;
                tokio::fs::rename(&part, &path).await.map_err(|e| e.to_string())?;
            }
            out.send(Ev::BotPreviewVideo { id, path });
            return Ok(());
        }
        Cmd::BotPreviewAdd { path, .. } => {
            let media = upload_media(client, out, &path).await?;
            client.invoke(&tl::functions::bots::AddPreviewMedia { bot: bot.clone(), lang_code: lang.clone(), media }).await.map_err(rpc)?;
        }
        Cmd::BotPreviewDelete { id, .. } => {
            let fetched = fetch(client, &bot, &lang, Some(true)).await;
            let media: Vec<_> = fetched.media.iter().filter(|m| media_id(m) == Some(id)).filter_map(input_of).collect();
            client.invoke(&tl::functions::bots::DeletePreviewMedia { bot: bot.clone(), lang_code: lang.clone(), media }).await.map_err(rpc)?;
        }
        Cmd::BotPreviewMove { id, to, .. } => {
            let fetched = fetch(client, &bot, &lang, Some(true)).await;
            let mut items: Vec<_> = fetched.media.iter().filter_map(|m| Some((media_id(m)?, input_of(m)?))).collect();
            let Some(from) = items.iter().position(|(i, _)| *i == id) else { return Ok(()) };
            let item = items.remove(from);
            items.insert(to.min(items.len()), item);
            let order = items.into_iter().map(|(_, m)| m).collect();
            client.invoke(&tl::functions::bots::ReorderPreviewMedias { bot: bot.clone(), lang_code: lang.clone(), order }).await.map_err(rpc)?;
        }
        _ => return Ok(()),
    }
    let fetched = fetch(client, &bot, &lang, None).await;
    let previews = present(loader, &fetched.media);
    out.send(Ev::BotPreviews { peer, previews, langs: fetched.langs, lang, own: fetched.own });
    Ok(())
}

/// The bot's previews in `lang`. The owner asks `getPreviewInfo` (which also names the languages);
/// everyone else gets the public list. `own` skips the check when the caller already knows it.
/// Most bots have none and some refuse the request: either way an empty list, no error.
async fn fetch(client: &Client, bot: &tl::enums::InputUser, lang: &str, own: Option<bool>) -> Fetched {
    let own = match own {
        Some(o) => o,
        None => owns(client, bot).await,
    };
    if own {
        let info = client.invoke(&tl::functions::bots::GetPreviewInfo { bot: bot.clone(), lang_code: lang.to_owned() }).await;
        if let Ok(tl::enums::bots::PreviewInfo::Info(i)) = info {
            let media = i.media.into_iter().map(|tl::enums::BotPreviewMedia::Media(m)| m.media).collect();
            return Fetched { media, langs: i.lang_codes, own };
        }
    }
    let list = client.invoke(&tl::functions::bots::GetPreviewMedias { bot: bot.clone() }).await.unwrap_or_default();
    Fetched { media: list.into_iter().map(|tl::enums::BotPreviewMedia::Media(m)| m.media).collect(), langs: Vec::new(), own: false }
}

/// Whether the bot is ours to edit (`bot_can_edit` on its user).
async fn owns(client: &Client, bot: &tl::enums::InputUser) -> bool {
    let users = client.invoke(&tl::functions::users::GetUsers { id: vec![bot.clone()] }).await.unwrap_or_default();
    users.iter().any(|u| matches!(u, tl::enums::User::User(u) if u.bot_can_edit))
}

/// Starts the pictures' downloads and lists what the profile shows.
fn present(loader: Option<&Loader>, media: &[tl::enums::MessageMedia]) -> Vec<BotPreview> {
    let mut previews = Vec::new();
    for m in media {
        match m {
            tl::enums::MessageMedia::Photo(tl::types::MessageMediaPhoto { photo: Some(photo @ tl::enums::Photo::Photo(_)), .. }) => {
                let id = photo_id(photo);
                if let Some(loader) = loader {
                    loader.page_photo(ImgKey::Page(id), format!("bp{id}.jpg"), Photo::from_raw(photo.clone()));
                }
                previews.push(BotPreview { id, video: false });
            }
            tl::enums::MessageMedia::Document(tl::types::MessageMediaDocument { document: Some(tl::enums::Document::Document(doc)), .. }) => {
                let Some(thumb) = largest_thumb(doc) else { continue };
                let id = doc.id;
                if let Some(loader) = loader {
                    loader.fetch(ImgKey::Page(id), format!("bp{id}.jpg"), PHOTO_PT, DocLoc { doc: doc.clone(), thumb });
                }
                previews.push(BotPreview { id, video: true });
            }
            _ => {}
        }
    }
    previews
}

fn media_id(m: &tl::enums::MessageMedia) -> Option<i64> {
    match m {
        tl::enums::MessageMedia::Photo(tl::types::MessageMediaPhoto { photo: Some(p), .. }) => Some(photo_id(p)),
        tl::enums::MessageMedia::Document(tl::types::MessageMediaDocument { document: Some(tl::enums::Document::Document(d)), .. }) => Some(d.id),
        _ => None,
    }
}

/// A stored preview as the requests name it.
fn input_of(m: &tl::enums::MessageMedia) -> Option<tl::enums::InputMedia> {
    match m {
        tl::enums::MessageMedia::Photo(tl::types::MessageMediaPhoto { photo: Some(tl::enums::Photo::Photo(p)), .. }) => Some(
            tl::types::InputMediaPhoto { spoiler: false, live_photo: false, id: tl::types::InputPhoto { id: p.id, access_hash: p.access_hash, file_reference: p.file_reference.clone() }.into(), ttl_seconds: None, video: None }.into(),
        ),
        tl::enums::MessageMedia::Document(tl::types::MessageMediaDocument { document: Some(tl::enums::Document::Document(d)), .. }) => Some(
            tl::types::InputMediaDocument { spoiler: false, id: super::stickers::input_doc(d), video_cover: None, video_timestamp: None, ttl_seconds: None, query: None }.into(),
        ),
        _ => None,
    }
}

/// Uploads a picture or clip and returns it as stored media, which the preview requests take.
async fn upload_media(client: &Client, out: &Emitter, path: &std::path::Path) -> Result<tl::enums::InputMedia, String> {
    let media = if super::story_post::is_story_video(path) {
        let src = path.to_owned();
        let (secs, w, h) = tokio::task::spawn_blocking(move || super::story_post::probe_video(&src)).await.ok().flatten().ok_or(l!("Не вдалося прочитати відео (потрібен ffmpeg)", "Could not read the video (ffmpeg is needed)"))?;
        let (up, _) = upload::upload(client, path, 0, 0, 0, out).await?;
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "preview.mp4".into());
        let attr = tl::types::DocumentAttributeVideo { round_message: false, supports_streaming: true, nosound: false, duration: secs, w, h, preload_prefix_size: None, video_start_ts: None, video_codec: None };
        reply::document(up, &name, None, vec![attr.into()])
    } else {
        let src = path.to_owned();
        let small = tokio::task::spawn_blocking(move || upload::compress_photo(&src)).await.ok().flatten();
        let (up, _) = upload::upload(client, small.as_deref().unwrap_or(path), 0, 0, 0, out).await?;
        if let Some(p) = small {
            let _ = tokio::fs::remove_file(p).await;
        }
        reply::photo(up, false)
    };
    let stored = client.invoke(&tl::functions::messages::UploadMedia { business_connection_id: None, peer: tl::enums::InputPeer::PeerSelf, media }).await.map_err(rpc)?;
    input_of(&stored).ok_or_else(|| l!("Сервер не прийняв файл", "The server did not accept the file").to_owned())
}

fn rpc(e: grammers_client::InvocationError) -> String {
    lf!("Прев'ю: {e}", "Preview: {e}")
}

fn photo_id(p: &tl::enums::Photo) -> i64 {
    match p {
        tl::enums::Photo::Photo(p) => p.id,
        tl::enums::Photo::Empty(p) => p.id,
    }
}

/// The video's biggest cover size.
fn largest_thumb(doc: &tl::types::Document) -> Option<String> {
    doc.thumbs.iter().flatten().filter_map(|t| match t {
        tl::enums::PhotoSize::Size(s) => Some((s.w, s.r#type.clone())),
        tl::enums::PhotoSize::Progressive(s) => Some((s.w, s.r#type.clone())),
        _ => None,
    }).max_by_key(|t| t.0).map(|t| t.1)
}
