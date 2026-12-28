//! Music for the player: a chat's audio files for the queue (`messages.search` with the music
//! filter) and the music a user saved to their profile (`users.getSavedMusic`, 2026).

use super::stickers::input_doc;
use super::*;

/// Tracks per request: enough for a playlist, one request for most chats.
const MUSIC_PAGE: usize = 100;
/// The chat search pages by itself, a hundred a request.
const MUSIC_MAX: usize = 500;
/// Cover art is drawn small (the bar, queue rows); no need for a big decode.
const COVER_PT: f32 = 96.0;

impl Worker {
    pub(super) async fn music_cmd(&mut self, cmd: Cmd) -> Result<(), String> {
        let client = self.client()?;
        match cmd {
            Cmd::LoadMusic(peer) => {
                let r = self.peer_ref(peer)?;
                let (names, out, loader) = (self.names.clone(), self.out.clone(), self.loader.clone());
                tokio::spawn(async move {
                    let mut iter = client.search_messages(r).filter(tl::enums::MessagesFilter::InputMessagesFilterMusic).limit(MUSIC_MAX);
                    let mut msgs = Vec::new();
                    loop {
                        match iter.next().await {
                            Ok(Some(m)) => {
                                remember_name(&names, &m);
                                // Cover art for the bar and the queue.
                                if let Some(l) = &loader {
                                    l.message_photo(peer, &m);
                                }
                                let mut msg = convert(&m, &names);
                                msg.peer = peer;
                                msgs.push(msg);
                            }
                            Ok(None) => break,
                            // The queue still has the loaded history; a failed search only shortens it.
                            Err(e) => {
                                log_error(&format!("music search: {e}"));
                                break;
                            }
                        }
                    }
                    msgs.reverse();
                    out.send(Ev::Music { peer, msgs });
                });
            }
            Cmd::LoadSavedMusic(peer) => {
                let id: tl::enums::InputUser = self.peer_ref(peer)?.into();
                let (out, loader) = (self.out.clone(), self.loader.clone());
                tokio::spawn(async move {
                    let req = tl::functions::users::GetSavedMusic { id, offset: 0, limit: MUSIC_PAGE as i32, hash: 0 };
                    match client.invoke(&req).await {
                        Ok(tl::enums::users::SavedMusic::Music(m)) => {
                            if let Some(l) = &loader {
                                for (k, d) in m.documents.iter().enumerate() {
                                    if let tl::enums::Document::Document(d) = d
                                        && let Some(thumb) = cover_thumb(d)
                                    {
                                        l.fetch(ImgKey::Photo(peer, -1 - k as i32), format!("mc{}.jpg", d.id), COVER_PT, DocLoc { doc: d.clone(), thumb });
                                    }
                                }
                            }
                            let tracks: Vec<MediaInfo> = m.documents.iter().filter_map(track_info).collect();
                            out.send(Ev::SavedMusic { peer, total: m.count.max(tracks.len() as i32), tracks });
                        }
                        Ok(tl::enums::users::SavedMusic::NotModified(_)) => {}
                        // Most profiles have no music: not worth a toast.
                        Err(e) => log_error(&format!("saved music: {e}")),
                    }
                });
            }
            Cmd::LoadSavedTrack { peer, index } => {
                let id: tl::enums::InputUser = self.peer_ref(peer)?.into();
                let out = self.out.clone();
                tokio::spawn(async move {
                    match saved_track(&client, peer, id, index).await {
                        Ok(path) => out.send(Ev::MediaReady { peer, id: -1 - index, path }),
                        Err(e) => out.send(Ev::Error(e)),
                    }
                });
            }
            Cmd::LoadSavedMusicIds => {
                let out = self.out.clone();
                tokio::spawn(async move {
                    match saved_ids(&client).await {
                        Ok(ids) => out.send(Ev::SavedMusicIds(ids)),
                        Err(e) => log_error(&format!("saved music ids: {e}")),
                    }
                });
            }
            Cmd::SaveMusic { peer, id, unsave, rich } => {
                let doc = self.track_doc(&client, peer, id, rich).await?;
                let err = |e: grammers_client::InvocationError| lf!("Музика профілю: {e}", "Profile music: {e}");
                client.invoke(&tl::functions::account::SaveMusic { unsave, id: input_doc(&doc), after_id: None }).await.map_err(err)?;
                self.out.send(Ev::Notice(if unsave { l!("Прибрано з профілю", "Removed from your profile") } else { l!("Додано до профілю", "Added to your profile") }.into()));
                let ids = saved_ids(&client).await.map_err(err)?;
                self.out.send(Ev::SavedMusicIds(ids));
            }
            Cmd::ReportMusicListen { peer, id, secs, rich } => {
                // A statistic only: a failure is not worth a toast.
                match self.track_doc(&client, peer, id, rich).await {
                    Ok(doc) => {
                        let req = tl::functions::messages::ReportMusicListen { id: input_doc(&doc), listened_duration: secs };
                        if let Err(e) = client.invoke(&req).await {
                            log_error(&format!("report music listen: {e}"));
                        }
                    }
                    Err(e) => log_error(&format!("report music listen: {e}")),
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// The document of a track: a rich message track, a chat's message, or entry `-1 - id` of profile music.
    async fn track_doc(&mut self, client: &Client, peer: PeerId, id: i32, rich: Option<(i32, i64)>) -> Result<tl::types::Document, String> {
        if let Some((msg_id, doc_id)) = rich {
            let r = self.peer_ref(peer)?;
            return match rich_message::fetch_doc(client, r, msg_id, doc_id).await? {
                tl::enums::Document::Document(d) => Ok(d),
                _ => Err(l!("Трек не знайдено", "Track not found").to_owned()),
            };
        }
        if id > 0 {
            return self.doc_of(client, DocRef::Msg(peer, id)).await;
        }
        let user: tl::enums::InputUser = self.peer_ref(peer)?.into();
        let req = tl::functions::users::GetSavedMusic { id: user, offset: -1 - id, limit: 1, hash: 0 };
        match client.invoke(&req).await.map_err(|e| e.to_string())? {
            tl::enums::users::SavedMusic::Music(m) => m.documents.into_iter().find_map(|d| match d {
                tl::enums::Document::Document(d) => Some(d),
                _ => None,
            }),
            tl::enums::users::SavedMusic::NotModified(_) => None,
        }
        .ok_or_else(|| l!("Трек не знайдено", "Track not found").to_owned())
    }
}

async fn saved_ids(client: &Client) -> Result<Vec<i64>, grammers_client::InvocationError> {
    Ok(match client.invoke(&tl::functions::account::GetSavedMusicIds { hash: 0 }).await? {
        tl::enums::account::SavedMusicIds::Ids(i) => i.ids,
        tl::enums::account::SavedMusicIds::NotModified => Vec::new(),
    })
}

/// The largest picture size of an audio file's cover, if it has one.
fn cover_thumb(d: &tl::types::Document) -> Option<String> {
    d.thumbs
        .iter()
        .flatten()
        .filter_map(|t| match t {
            tl::enums::PhotoSize::Size(s) => Some((s.w, s.r#type.clone())),
            tl::enums::PhotoSize::Progressive(s) => Some((s.w, s.r#type.clone())),
            _ => None,
        })
        .max_by_key(|t| t.0)
        .map(|t| t.1)
}

/// Fetches the track again rather than keeping documents: file references expire anyway.
async fn saved_track(client: &Client, peer: PeerId, user: tl::enums::InputUser, index: i32) -> Result<PathBuf, String> {
    let err = |e: &dyn std::fmt::Display| lf!("Музика: {e}", "Music: {e}");
    let req = tl::functions::users::GetSavedMusic { id: user, offset: index, limit: 1, hash: 0 };
    let doc = match client.invoke(&req).await.map_err(|e| err(&e))? {
        tl::enums::users::SavedMusic::Music(m) => m.documents.into_iter().next(),
        tl::enums::users::SavedMusic::NotModified(_) => None,
    };
    let Some(doc @ tl::enums::Document::Document(_)) = doc else { return Err(err(&l!("трек не знайдено", "track not found"))) };
    let raw = tl::types::MessageMediaDocument {
        nopremium: false,
        spoiler: false,
        video: false,
        round: false,
        voice: false,
        document: Some(doc),
        alt_documents: None,
        video_cover: None,
        video_timestamp: None,
        ttl_seconds: None,
    };
    let media = Media::Document(grammers_client::media::Document::from_raw_media(raw));
    let path = upload::media_path(peer, -1 - index, &media);
    if tokio::fs::metadata(&path).await.is_err() {
        let _ = tokio::fs::create_dir_all(data_dir().join("media")).await;
        let part = path.with_extension("part");
        client.download_media(&media, &part).await.map_err(|e| err(&e))?;
        tokio::fs::rename(&part, &path).await.map_err(|e| e.to_string())?;
    }
    Ok(path)
}

/// Title, performer and duration of a profile track.
fn track_info(doc: &tl::enums::Document) -> Option<MediaInfo> {
    let tl::enums::Document::Document(d) = doc else { return None };
    let mut info = MediaInfo { kind: MediaKind::Audio, duration: 0.0, size: (0, 0), title: String::new(), performer: String::new(), waveform: Vec::new(), bytes: d.size.max(0) as u64, doc: d.id };
    for a in &d.attributes {
        match a {
            tl::enums::DocumentAttribute::Audio(a) => {
                info.duration = a.duration as f64;
                info.title = a.title.clone().filter(|t| !t.is_empty()).unwrap_or(info.title);
                info.performer = a.performer.clone().unwrap_or_default();
            }
            tl::enums::DocumentAttribute::Filename(f) if info.title.is_empty() => info.title = f.file_name.clone(),
            _ => {}
        }
    }
    Some(info)
}
