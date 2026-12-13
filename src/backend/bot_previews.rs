//! A bot's preview media in its profile (`bots.getPreviewMedias`), as Telegram Desktop 7.4.6 shows
//! them: the screenshots and clips a bot's owner put up to show its mini app.

use grammers_client::media::Photo;
use grammers_client::tl;

use super::{Cmd, DocLoc, Ev, ImgKey, Worker, PHOTO_PT};

/// One preview: its picture arrives as `ImgKey::Page(id)`.
#[derive(Debug, Clone, PartialEq)]
pub struct BotPreview {
    /// Photo or document id.
    pub id: i64,
    pub video: bool,
}

impl Worker {
    pub(super) async fn bot_previews_cmd(&mut self, cmd: Cmd) -> Result<(), String> {
        let Cmd::LoadBotPreviews(peer) = cmd else { return Ok(()) };
        let client = self.client()?;
        let bot: tl::enums::InputUser = self.peer_ref(peer)?.into();
        let out = self.out.clone();
        let Some(loader) = self.loader.clone() else { return Ok(()) };
        tokio::spawn(async move {
            // Most bots have none and some refuse the request: either way there's no tab, no error.
            let list = client.invoke(&tl::functions::bots::GetPreviewMedias { bot }).await.unwrap_or_default();
            let mut previews = Vec::new();
            for tl::enums::BotPreviewMedia::Media(m) in list {
                match m.media {
                    tl::enums::MessageMedia::Photo(tl::types::MessageMediaPhoto { photo: Some(photo @ tl::enums::Photo::Photo(_)), .. }) => {
                        let id = photo_id(&photo);
                        loader.page_photo(ImgKey::Page(id), format!("bp{id}.jpg"), Photo::from_raw(photo));
                        previews.push(BotPreview { id, video: false });
                    }
                    tl::enums::MessageMedia::Document(tl::types::MessageMediaDocument { document: Some(tl::enums::Document::Document(doc)), .. }) => {
                        let Some(thumb) = largest_thumb(&doc) else { continue };
                        let id = doc.id;
                        loader.fetch(ImgKey::Page(id), format!("bp{id}.jpg"), PHOTO_PT, DocLoc { doc, thumb });
                        previews.push(BotPreview { id, video: true });
                    }
                    _ => {}
                }
            }
            out.send(Ev::BotPreviews { peer, previews });
        });
        Ok(())
    }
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

