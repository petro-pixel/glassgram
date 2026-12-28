//! Extended takeout export sections (left channels, archived stories, profile photos, misc)
//! and takeout-wrapped DC media downloading via `upload.getFile`.

use std::collections::HashSet;
use std::path::Path;

use grammers_client::media::Media;
use grammers_client::{Client, InvocationError, tl};
use tokio::io::AsyncWriteExt;

use super::{Chat, Job, PAGE_SIZE, Stop, channel_kind, file_kind, media_label, peer_key};
use crate::backend::human_size;
use crate::export::{self, Entry};
use crate::i18n::{l, lf, lp};

/// Download chunk size for `upload.getFile` (aligned to 4 KB).
const TAKEOUT_CHUNK: i32 = 512 * 1024;

/// Builds `InputPhotoFileLocation` for the largest downloadable size of `p`.
pub(super) fn photo_file_location(p: &tl::types::Photo) -> Option<(tl::enums::InputFileLocation, i32, u64)> {
    let (thumb_size, size) = p
        .sizes
        .iter()
        .filter_map(|s| match s {
            tl::enums::PhotoSize::Size(x) => Some((x.r#type.clone(), x.size.max(0) as u64)),
            tl::enums::PhotoSize::Progressive(x) => Some((x.r#type.clone(), x.sizes.iter().copied().max().unwrap_or(0).max(0) as u64)),
            _ => None,
        })
        .max_by_key(|(_, sz)| *sz)?;
    let loc = tl::types::InputPhotoFileLocation { id: p.id, access_hash: p.access_hash, file_reference: p.file_reference.clone(), thumb_size }.into();
    Some((loc, p.dc_id, size))
}

/// Builds `InputDocumentFileLocation` for downloading a full document.
pub(super) fn doc_file_location(d: &tl::types::Document) -> (tl::enums::InputFileLocation, i32, u64) {
    let loc = tl::types::InputDocumentFileLocation { id: d.id, access_hash: d.access_hash, file_reference: d.file_reference.clone(), thumb_size: String::new() }.into();
    (loc, d.dc_id, d.size.max(0) as u64)
}

pub(super) fn doc_filename(d: &tl::types::Document, fallback: &str) -> String {
    if let Some(name) = d.attributes.iter().find_map(|a| match a {
        tl::enums::DocumentAttribute::Filename(f) if !f.file_name.is_empty() => Some(f.file_name.clone()),
        _ => None,
    }) {
        return name;
    }
    if d.attributes.iter().any(|a| matches!(a, tl::enums::DocumentAttribute::Sticker(_))) {
        return match d.mime_type.as_str() {
            "application/x-tgsticker" => "sticker.tgs",
            "video/webm" => "sticker.webm",
            _ => "sticker.webp",
        }
        .to_owned();
    }
    fallback.to_owned()
}

/// Sends a takeout-wrapped `upload.getFile` to `dc`, following `FILE_MIGRATE_X` and copying
/// authorization when a target DC replies `AUTH_KEY_UNREGISTERED`.
async fn invoke_get_file_takeout(client: &Client, takeout_id: i64, mut dc: i32, req: tl::functions::upload::GetFile) -> Result<(tl::enums::upload::File, i32), InvocationError> {
    let mut imported = false;
    for _ in 0..6 {
        let wrapped = tl::functions::InvokeWithTakeout { takeout_id, query: req.clone() };
        match client.invoke_in_dc(dc, &wrapped).await {
            Ok(r) => return Ok((r, dc)),
            Err(InvocationError::Rpc(e)) if e.is("FILE_MIGRATE") && e.value.is_some() => {
                if let Some(d) = e.value {
                    dc = d as i32;
                    imported = false;
                }
            }
            Err(InvocationError::Rpc(e)) if e.is("AUTH_KEY_UNREGISTERED") && !imported => {
                imported = true;
                let tl::enums::auth::ExportedAuthorization::Authorization(a) = client.invoke(&tl::functions::auth::ExportAuthorization { dc_id: dc }).await?;
                client.invoke_in_dc(dc, &tl::functions::auth::ImportAuthorization { id: a.id, bytes: a.bytes }).await?;
            }
            Err(e) => return Err(e),
        }
    }
    Err(InvocationError::Dropped("takeout: too many DC redirects"))
}

impl Job {
    /// Paginated `channels.getLeftChannels`, exporting each channel's history into `left_channels/`.
    pub(super) async fn left_channels(&mut self) -> Result<(), Stop> {
        self.step(l!("Покинуті канали", "Left channels"));
        let mut list = Vec::new();
        let mut seen = HashSet::new();
        let mut offset = 0;
        loop {
            self.check()?;
            let (raw, total) = match self.call(tl::functions::channels::GetLeftChannels { offset }).await? {
                tl::enums::messages::Chats::Chats(c) => (c.chats, None),
                tl::enums::messages::Chats::Slice(c) => (c.chats, Some(c.count)),
            };
            if raw.is_empty() {
                break;
            }
            let count = raw.len();
            self.remember(&[], &raw);
            let mut added = 0;
            for c in raw {
                if let tl::enums::Chat::Channel(ch) = c
                    && let Some(hash) = ch.access_hash
                    && seen.insert(ch.id)
                {
                    let kind = channel_kind(&ch);
                    list.push(Chat { key: (2, ch.id), title: ch.title, input: tl::types::InputPeerChannel { channel_id: ch.id, access_hash: hash }.into(), kind });
                    added += 1;
                }
            }
            offset += count as i32;
            if added == 0 || total.is_some_and(|t| offset >= t) {
                break;
            }
        }
        // Compute from persisted chat keys so resuming mid-section never double-counts totals.
        let dialogs_done = self.state.done_chats.iter().filter(|k| k.starts_with("chat:")).count();
        let left_done = list.iter().filter(|c| self.state.has_chat(&format!("left:{}", c.key.1))).count();
        self.state.progress.chats_total = dialogs_done + list.len();
        self.state.progress.chats_done = dialogs_done + left_done;
        for chat in &list {
            let key = format!("left:{}", chat.key.1);
            if self.state.has_chat(&key) {
                continue;
            }
            self.check()?;
            let rel = format!("left_channels/channel_{}", chat.key.1);
            self.chat(&rel, chat).await?;
            self.state.mark_chat(&key);
            self.state.progress.chats_done += 1;
            self.checkpoint()?;
            self.report();
        }
        Ok(())
    }

    /// Archived own stories (`stories.getStoriesArchive`) with media saved via takeout.
    pub(super) async fn stories(&mut self) -> Result<(), Stop> {
        self.step(l!("Архів історій", "Archived stories"));
        let files = self.dir.join("stories").join("files");
        let mut entries = Vec::new();
        let mut offset_id = 0;
        loop {
            self.check()?;
            let tl::enums::stories::Stories::Stories(s) = self
                .call(tl::functions::stories::GetStoriesArchive { peer: tl::enums::InputPeer::PeerSelf, offset_id, limit: PAGE_SIZE })
                .await?;
            self.remember(&s.users, &s.chats);
            let min_id = s.stories.iter().filter_map(|it| match it {
                tl::enums::StoryItem::Item(x) => Some(x.id),
                tl::enums::StoryItem::Skipped(x) => Some(x.id),
                tl::enums::StoryItem::Deleted(x) => Some(x.id),
            }).min();
            for it in s.stories {
                let tl::enums::StoryItem::Item(x) = it else { continue };
                self.check()?;
                let label = media_label(&x.media);
                let mut file = None;
                if let Some((kind, size)) = file_kind(&x.media)
                    && self.o.wants_file(kind, size)
                {
                    std::fs::create_dir_all(&files).map_err(|e| e.to_string())?;
                    file = self.save_to(x.id, x.media, &files, "stories/files").await?;
                }
                entries.push(Entry { id: x.id, date: export::date(x.date as i64), from: self.my_name.clone(), text: x.caption.unwrap_or_default(), reply_to: None, media: file.is_none().then_some(label), file });
            }
            let Some(next) = min_id.filter(|&id| id != offset_id) else { break };
            offset_id = next;
        }
        entries.reverse();
        let title = l!("Архів історій", "Archived stories");
        export::write_media_list(&self.dir, "stories", title, &entries, self.o.format)?;
        self.state.index.push((title.to_owned(), "stories".into(), lp!(entries.len(), ["{n} історія", "{n} історії", "{n} історій"], ["{n} story", "{n} stories"])));
        Ok(())
    }

    /// Own profile photos (`photos.getUserPhotos`) downloaded to `profile_pictures/`.
    pub(super) async fn profile_photos(&mut self) -> Result<(), Stop> {
        self.step(l!("Фото профілю", "Profile photos"));
        let files = self.dir.join("profile_pictures");
        let mut entries = Vec::new();
        let mut seen = HashSet::new();
        let mut offset = 0;
        loop {
            self.check()?;
            let (photos, users, total) = match self
                .call(tl::functions::photos::GetUserPhotos { user_id: tl::enums::InputUser::UserSelf, offset, max_id: 0, limit: PAGE_SIZE })
                .await?
            {
                tl::enums::photos::Photos::Photos(p) => (p.photos, p.users, None),
                tl::enums::photos::Photos::Slice(p) => (p.photos, p.users, Some(p.count)),
            };
            self.remember(&users, &[]);
            if photos.is_empty() {
                break;
            }
            let count = photos.len();
            let mut added = 0;
            for p in photos {
                let tl::enums::Photo::Photo(ph) = p else { continue };
                if !seen.insert(ph.id) {
                    continue;
                }
                added += 1;
                self.check()?;
                let mut file = None;
                if let Some((loc, dc, _)) = photo_file_location(&ph) {
                    std::fs::create_dir_all(&files).map_err(|e| e.to_string())?;
                    let name = format!("photo_{}.jpg", ph.id);
                    let path = files.join(&name);
                    let fallback = tl::enums::MessageMedia::Photo(tl::types::MessageMediaPhoto { spoiler: false, live_photo: false, photo: Some(tl::enums::Photo::Photo(ph.clone())), ttl_seconds: None, video: None });
                    if let Some(n) = self.download_to(loc, dc, &path, Some(&fallback)).await? {
                        self.state.progress.files += 1;
                        self.state.progress.bytes += n;
                        file = Some(format!("profile_pictures/{name}"));
                    }
                }
                entries.push(Entry { id: (entries.len() + 1) as i32, date: export::date(ph.date as i64), from: self.my_name.clone(), text: String::new(), reply_to: None, media: file.is_none().then_some(l!("Фото", "Photo")), file });
            }
            offset += count as i32;
            if added == 0 || total.is_some_and(|t| offset >= t) {
                break;
            }
        }
        let title = l!("Фото профілю", "Profile photos");
        export::write_media_list(&self.dir, "profile_pictures", title, &entries, self.o.format)?;
        self.state.index.push((title.to_owned(), "profile_pictures".into(), lp!(entries.len(), ["{n} фото", "{n} фото", "{n} фото"], ["{n} photo", "{n} photos"])));
        Ok(())
    }

    /// Installed sticker sets, saved GIFs, and synced drafts written to `misc`.
    pub(super) async fn misc(&mut self) -> Result<(), Stop> {
        self.step(l!("Інші дані", "Miscellaneous data"));
        let stickers = match self.call(tl::functions::messages::GetAllStickers { hash: 0 }).await? {
            tl::enums::messages::AllStickers::Stickers(s) => s
                .sets
                .into_iter()
                .map(|tl::enums::StickerSet::Set(st)| {
                    vec![(l!("Назва", "Title"), st.title), (l!("Коротке ім'я", "Short name"), st.short_name), (l!("Кількість", "Count"), st.count.to_string())]
                })
                .collect(),
            tl::enums::messages::AllStickers::NotModified => Vec::new(),
        };
        let gifs = match self.call(tl::functions::messages::GetSavedGifs { hash: 0 }).await? {
            tl::enums::messages::SavedGifs::Gifs(g) => g
                .gifs
                .into_iter()
                .filter_map(|d| match d {
                    tl::enums::Document::Document(doc) => Some(vec![
                        (l!("Файл", "File"), doc_filename(&doc, &format!("gif_{}.mp4", doc.id))),
                        (l!("Тип", "Type"), doc.mime_type),
                        (l!("Розмір", "Size"), human_size(doc.size.max(0) as usize)),
                        (l!("Дата", "Date"), export::date(doc.date as i64)),
                    ]),
                    _ => None,
                })
                .collect(),
            tl::enums::messages::SavedGifs::NotModified => Vec::new(),
        };
        let (list, users, chats) = match self.call(tl::functions::messages::GetAllDrafts {}).await? {
            tl::enums::Updates::Updates(u) => (u.updates, u.users, u.chats),
            tl::enums::Updates::Combined(u) => (u.updates, u.users, u.chats),
            tl::enums::Updates::UpdateShort(u) => (vec![u.update], Vec::new(), Vec::new()),
            _ => (Vec::new(), Vec::new(), Vec::new()),
        };
        self.remember(&users, &chats);
        let mut drafts = Vec::new();
        for upd in list {
            if let tl::enums::Update::DraftMessage(d) = upd
                && let tl::enums::DraftMessage::Message(m) = d.draft
            {
                let chat = self.names.get(&peer_key(&d.peer)).cloned().unwrap_or_default();
                drafts.push(vec![(l!("Чат", "Chat"), chat), (l!("Дата", "Date"), export::date(m.date as i64)), (l!("Текст", "Text"), m.message)]);
            }
        }
        let title = l!("Інші дані", "Miscellaneous data");
        let sections = [
            ("sticker_sets", l!("Набори стікерів", "Sticker sets"), stickers.as_slice()),
            ("saved_gifs", l!("Збережені GIF", "Saved GIFs"), gifs.as_slice()),
            ("drafts", l!("Чернетки", "Drafts"), drafts.as_slice()),
        ];
        export::write_sections(&self.dir, "misc", title, &sections, self.o.format)?;
        let note = lf!("Стікери: {}, GIF: {}, чернетки: {}", "Stickers: {}, GIFs: {}, drafts: {}", stickers.len(), gifs.len(), drafts.len());
        self.state.index.push((title.to_owned(), "misc".into(), note));
        Ok(())
    }

    pub(super) async fn save_to(&mut self, id: i32, md: tl::enums::MessageMedia, files: &Path, rel_prefix: &str) -> Result<Option<String>, Stop> {
        let (loc, dc, name) = match &md {
            tl::enums::MessageMedia::Photo(p) => {
                let Some(tl::enums::Photo::Photo(ph)) = &p.photo else { return Ok(None) };
                let Some((loc, dc, _)) = photo_file_location(ph) else { return Ok(None) };
                (loc, dc, format!("photo_{id}.jpg"))
            }
            tl::enums::MessageMedia::Document(d) => {
                let Some(tl::enums::Document::Document(doc)) = &d.document else { return Ok(None) };
                let (loc, dc, _) = doc_file_location(doc);
                let name = format!("{id}_{}", crate::platform::safe_file_name(&doc_filename(doc, "file")));
                (loc, dc, name)
            }
            _ => return Ok(None),
        };
        let path = files.join(&name);
        let Some(bytes) = self.download_to(loc, dc, &path, Some(&md)).await? else { return Ok(None) };
        self.state.progress.files += 1;
        self.state.progress.bytes += bytes;
        Ok(Some(format!("{rel_prefix}/{name}")))
    }

    /// Downloads via takeout-wrapped `upload.getFile` on `dc`, falling back to `client.download_media`
    /// only on `FileCdnRedirect`.
    pub(super) async fn download_to(&self, loc: tl::enums::InputFileLocation, mut dc: i32, path: &Path, fallback: Option<&tl::enums::MessageMedia>) -> Result<Option<u64>, Stop> {
        let mut out = match tokio::fs::File::create(path).await {
            Ok(f) => f,
            Err(_) => return Ok(None),
        };
        let mut offset = 0i64;
        let mut total = 0u64;
        loop {
            if let Err(stop) = self.check() {
                drop(out);
                let _ = std::fs::remove_file(path);
                return Err(stop);
            }
            let req = tl::functions::upload::GetFile { precise: false, cdn_supported: true, location: loc.clone(), offset, limit: TAKEOUT_CHUNK };
            match invoke_get_file_takeout(&self.client, self.id, dc, req).await {
                Ok((tl::enums::upload::File::File(f), used_dc)) => {
                    dc = used_dc;
                    let len = f.bytes.len();
                    if len == 0 {
                        break;
                    }
                    if out.write_all(&f.bytes).await.is_err() {
                        drop(out);
                        let _ = std::fs::remove_file(path);
                        return Ok(None);
                    }
                    offset += len as i64;
                    total += len as u64;
                    if (len as i32) < TAKEOUT_CHUNK {
                        break;
                    }
                }
                Ok((tl::enums::upload::File::CdnRedirect(_), _)) => {
                    drop(out);
                    let _ = std::fs::remove_file(path);
                    let Some(media) = fallback.cloned().and_then(Media::from_raw) else { return Ok(None) };
                    if self.client.download_media(&media, path).await.is_err() {
                        let _ = std::fs::remove_file(path);
                        return Ok(None);
                    }
                    return Ok(Some(std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)));
                }
                Err(_) => {
                    drop(out);
                    let _ = std::fs::remove_file(path);
                    return Ok(None);
                }
            }
        }
        let _ = out.flush().await;
        Ok(Some(total))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takeout_file_location_builders() {
        let photo = tl::types::Photo {
            has_stickers: false,
            id: 11,
            access_hash: 22,
            file_reference: vec![1, 2],
            date: 100,
            sizes: vec![
                tl::enums::PhotoSize::Size(tl::types::PhotoSize { r#type: "m".into(), w: 100, h: 100, size: 500 }),
                tl::enums::PhotoSize::Progressive(tl::types::PhotoSizeProgressive { r#type: "x".into(), w: 800, h: 600, sizes: vec![1000, 9000] }),
            ],
            video_sizes: None,
            dc_id: 4,
        };
        let (loc, dc, sz) = photo_file_location(&photo).unwrap();
        assert_eq!((dc, sz), (4, 9000));
        assert!(matches!(loc, tl::enums::InputFileLocation::InputPhotoFileLocation(l) if l.id == 11 && l.access_hash == 22 && l.thumb_size == "x"));

        let doc = tl::types::Document {
            id: 33,
            access_hash: 44,
            file_reference: vec![9],
            date: 200,
            mime_type: "application/x-tgsticker".into(),
            size: 1234,
            thumbs: None,
            video_thumbs: None,
            dc_id: 2,
            attributes: vec![tl::enums::DocumentAttribute::Sticker(tl::types::DocumentAttributeSticker {
                mask: false,
                alt: "😄".into(),
                stickerset: tl::enums::InputStickerSet::Empty,
                mask_coords: None,
            })],
        };
        let (dloc, ddc, dsz) = doc_file_location(&doc);
        assert_eq!((ddc, dsz), (2, 1234));
        assert!(matches!(dloc, tl::enums::InputFileLocation::InputDocumentFileLocation(l) if l.id == 33 && l.access_hash == 44 && l.thumb_size.is_empty()));
        assert_eq!(doc_filename(&doc, "fallback"), "sticker.tgs");
    }
}
