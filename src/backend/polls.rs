//! Polls: creating polls and quizzes (`messages.sendMedia` with `inputMediaPoll`) as in Telegram
//! Desktop's "New poll" box, who voted for what (`messages.getPollVotes`) and adding answers to
//! polls open for them (`messages.addPollAnswer`).

use std::collections::HashMap;

use grammers_client::session::types::PeerId;
use grammers_client::tl;

use grammers_client::media::Photo;

use super::{Cmd, DocLoc, Ev, ImgKey, Loader, PHOTO_PT, PollPic, ReplyTo, SendOpts, Worker};
use crate::format;
use crate::i18n::{l, lf};

/// Voters fetched per page of "View results".
const VOTES_PAGE: i32 = 50;

/// Media attached to a new poll or to one of its answers.
#[derive(Debug, Clone)]
pub enum PollMedia {
    Photo(std::path::PathBuf),
    Video(std::path::PathBuf),
    Geo { lat: f64, lon: f64 },
}

/// A poll from the "New poll" box.
#[derive(Debug, Clone, Default)]
pub struct NewPoll {
    pub question: String,
    pub options: Vec<String>,
    /// Voters are hidden (always so in channels).
    pub anonymous: bool,
    pub multiple: bool,
    /// Quiz: the correct option and the explanation shown after answering.
    pub quiz: Option<usize>,
    pub solution: String,
    /// Closes by itself after this many seconds.
    pub close_period: Option<i32>,
    /// Voters may add their own answers.
    pub open_answers: bool,
    /// A vote can't be taken back.
    pub final_vote: bool,
    pub shuffle: bool,
    /// Results stay hidden until the poll closes (needs `close_period`).
    pub hide_results: bool,
    /// Only channel subscribers may vote.
    pub subscribers_only: bool,
    /// Limit voting to users from these countries (ISO 3166-1 alpha-2).
    pub countries: Vec<String>,
    /// Media above the question, and one per answer (parallel to `options`).
    pub media: Option<PollMedia>,
    pub option_media: Vec<Option<PollMedia>>,
}

/// One vote in "View results".
#[derive(Debug, Clone, PartialEq)]
pub struct PollVoter {
    pub peer: PeerId,
    pub name: String,
    /// The options picked (several in a multiple-answer poll).
    pub options: Vec<Vec<u8>>,
    /// When the vote was cast (unix time).
    pub ts: i64,
}

fn peer_names(users: &[tl::enums::User], chats: &[tl::enums::Chat]) -> HashMap<PeerId, String> {
    let users = users.iter().filter_map(|u| match u {
        tl::enums::User::User(u) => Some((PeerId::user(u.id)?, [u.first_name.clone(), u.last_name.clone()].into_iter().flatten().collect::<Vec<_>>().join(" "))),
        _ => None,
    });
    let chats = chats.iter().filter_map(|c| match c {
        tl::enums::Chat::Chat(c) => Some((PeerId::chat(c.id)?, c.title.clone())),
        tl::enums::Chat::Channel(c) => Some((PeerId::channel(c.id)?, c.title.clone())),
        _ => None,
    });
    users.chain(chats).collect()
}

fn voters(list: tl::enums::messages::VotesList) -> (Vec<PollVoter>, Option<String>) {
    let tl::enums::messages::VotesList::List(list) = list;
    let names = peer_names(&list.users, &list.chats);
    let votes = list
        .votes
        .iter()
        .map(|v| match v {
            tl::enums::MessagePeerVote::Vote(v) => (&v.peer, vec![v.option.clone()], v.date),
            tl::enums::MessagePeerVote::Multiple(v) => (&v.peer, v.options.clone(), v.date),
            // Voted with an answer they added themselves: the option isn't named.
            tl::enums::MessagePeerVote::InputOption(v) => (&v.peer, Vec::new(), v.date),
        })
        .map(|(p, options, date)| {
            let peer = PeerId::from(p);
            let name = names.get(&peer).cloned().filter(|n| !n.is_empty()).unwrap_or_else(|| l!("Видалений акаунт", "Deleted account").to_owned());
            PollVoter { peer, name, options, ts: date as i64 }
        })
        .collect();
    (votes, list.next_offset)
}

/// The picture or location of a poll's or an answer's media: a photo, a clip's cover, or coordinates.
pub(super) fn picture(m: &tl::enums::MessageMedia) -> Option<PollPic> {
    match m {
        tl::enums::MessageMedia::Photo(p) => match p.photo.as_ref()? {
            tl::enums::Photo::Photo(photo) => Some(PollPic { id: photo.id, video: false, geo: None }),
            _ => None,
        },
        tl::enums::MessageMedia::Document(d) => match d.document.as_ref()? {
            tl::enums::Document::Document(doc) if doc.thumbs.as_ref().is_some_and(|t| !t.is_empty()) => Some(PollPic { id: doc.id, video: true, geo: None }),
            _ => None,
        },
        tl::enums::MessageMedia::Geo(g) => match &g.geo {
            tl::enums::GeoPoint::Point(pt) => Some(PollPic { id: 0, video: false, geo: Some((pt.lat, pt.long)) }),
            _ => None,
        },
        tl::enums::MessageMedia::Venue(v) => match &v.geo {
            tl::enums::GeoPoint::Point(pt) => Some(PollPic { id: 0, video: false, geo: Some((pt.lat, pt.long)) }),
            _ => None,
        },
        _ => None,
    }
}

/// Converts an existing poll's `MessageMedia` back into `InputMedia` so stopping a poll keeps it.
pub(super) fn media_to_input(m: &tl::enums::MessageMedia) -> Option<tl::enums::InputMedia> {
    match m {
        tl::enums::MessageMedia::Photo(p) => match p.photo.as_ref()? {
            tl::enums::Photo::Photo(photo) => Some(
                tl::types::InputMediaPhoto {
                    spoiler: p.spoiler,
                    live_photo: p.live_photo,
                    id: tl::types::InputPhoto { id: photo.id, access_hash: photo.access_hash, file_reference: photo.file_reference.clone() }.into(),
                    ttl_seconds: p.ttl_seconds,
                    video: None,
                }
                .into(),
            ),
            _ => None,
        },
        tl::enums::MessageMedia::Document(d) => match d.document.as_ref()? {
            tl::enums::Document::Document(doc) => Some(
                tl::types::InputMediaDocument {
                    spoiler: d.spoiler,
                    id: tl::types::InputDocument { id: doc.id, access_hash: doc.access_hash, file_reference: doc.file_reference.clone() }.into(),
                    video_cover: None,
                    video_timestamp: d.video_timestamp,
                    ttl_seconds: d.ttl_seconds,
                    query: None,
                }
                .into(),
            ),
            _ => None,
        },
        tl::enums::MessageMedia::Geo(g) => match &g.geo {
            tl::enums::GeoPoint::Point(pt) => Some(
                tl::types::InputMediaGeoPoint {
                    geo_point: tl::types::InputGeoPoint { lat: pt.lat, long: pt.long, accuracy_radius: pt.accuracy_radius }.into(),
                }
                .into(),
            ),
            _ => None,
        },
        tl::enums::MessageMedia::Venue(v) => match &v.geo {
            tl::enums::GeoPoint::Point(pt) => Some(
                tl::types::InputMediaGeoPoint {
                    geo_point: tl::types::InputGeoPoint { lat: pt.lat, long: pt.long, accuracy_radius: pt.accuracy_radius }.into(),
                }
                .into(),
            ),
            _ => None,
        },
        _ => None,
    }
}

/// The picture above a poll's question (`messageMediaPoll.attached_media`).
pub(super) fn attached_media(m: &tl::enums::Message) -> Option<&tl::enums::MessageMedia> {
    match m {
        tl::enums::Message::Message(x) => match x.media.as_ref()? {
            tl::enums::MessageMedia::Poll(p) => p.attached_media.as_ref(),
            _ => None,
        },
        _ => None,
    }
}

impl Loader {
    /// Starts downloading the pictures of a poll and of its answers, under `ImgKey::Page(id)`.
    pub(super) fn poll_pictures(&self, m: &grammers_client::message::Message) {
        let Some(grammers_client::media::Media::Poll(p)) = m.media() else { return };
        let answers = p.raw.answers.iter().filter_map(|a| match a {
            tl::enums::PollAnswer::Answer(a) => a.media.as_ref(),
            _ => None,
        });
        for media in attached_media(&m.raw).into_iter().chain(answers) {
            let Some(pic) = picture(media) else { continue };
            let file = format!("pp{}.jpg", pic.id);
            match media {
                tl::enums::MessageMedia::Photo(x) => {
                    if let Some(photo) = &x.photo {
                        self.page_photo(ImgKey::Page(pic.id), file, Photo::from_raw(photo.clone()));
                    }
                }
                tl::enums::MessageMedia::Document(x) => {
                    if let Some(tl::enums::Document::Document(doc)) = &x.document
                        && let Some(thumb) = doc
                            .thumbs
                            .iter()
                            .flatten()
                            .filter_map(|t| match t {
                                tl::enums::PhotoSize::Size(s) => Some((s.w, s.r#type.clone())),
                                tl::enums::PhotoSize::Progressive(s) => Some((s.w, s.r#type.clone())),
                                _ => None,
                            })
                            .max_by_key(|t| t.0)
                    {
                        self.fetch(ImgKey::Page(pic.id), file, PHOTO_PT, DocLoc { doc: doc.clone(), thumb: thumb.1 });
                    }
                }
                _ => {}
            }
        }
    }
}

/// Uploads a photo or video, or wraps coordinates as `InputMedia`, for a poll or an answer.
async fn upload_media(client: &grammers_client::Client, media: &PollMedia) -> Result<tl::enums::InputMedia, String> {
    match media {
        PollMedia::Photo(path) => {
            let up = client.upload_file(path).await.map_err(|e| lf!("Не вдалося надіслати зображення: {e}", "Could not upload the picture: {e}"))?;
            Ok(super::reply::photo(up, false))
        }
        PollMedia::Video(path) => {
            let up = client.upload_file(path).await.map_err(|e| lf!("Не вдалося надіслати відео: {e}", "Could not upload the video: {e}"))?;
            let (duration, w, h) = super::story_post::probe_video(path).unwrap_or((0.0, 0, 0));
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "video.mp4".to_owned());
            let mime = mime_guess::from_path(path).first().map(|m| m.to_string()).filter(|m| m.starts_with("video/"));
            let attr = tl::types::DocumentAttributeVideo {
                round_message: false,
                supports_streaming: true,
                nosound: false,
                duration,
                w,
                h,
                preload_prefix_size: None,
                video_start_ts: None,
                video_codec: None,
            };
            Ok(super::reply::document(up, &name, mime.as_deref().or(Some("video/mp4")), vec![attr.into()]))
        }
        PollMedia::Geo { lat, lon } => Ok(tl::types::InputMediaGeoPoint {
            geo_point: tl::types::InputGeoPoint { lat: *lat, long: *lon, accuracy_radius: None }.into(),
        }
        .into()),
    }
}

fn text(s: &str) -> tl::enums::TextWithEntities {
    tl::types::TextWithEntities { text: s.to_owned(), entities: Vec::new() }.into()
}

/// The id of the message the server created, from the reply to `sendMedia`.
pub(super) fn new_message_id(u: &tl::enums::Updates) -> Option<i32> {
    let list = match u {
        tl::enums::Updates::Updates(u) => &u.updates,
        tl::enums::Updates::Combined(u) => &u.updates,
        _ => return None,
    };
    list.iter().find_map(|u| match u {
        tl::enums::Update::NewMessage(m) => Some(m.message.id()),
        tl::enums::Update::NewChannelMessage(m) => Some(m.message.id()),
        tl::enums::Update::MessageId(m) => Some(m.id),
        _ => None,
    })
}

impl Worker {
    pub(super) async fn polls_cmd(&mut self, cmd: Cmd) -> Result<(), String> {
        match cmd {
            Cmd::SendPoll { peer, poll, reply_to, send_as } => self.send_poll(peer, poll, reply_to, send_as).await,
            Cmd::PollVotes { peer, id, offset } => {
                let client = self.client()?;
                let r = self.peer_ref(peer)?;
                let out = self.out.clone();
                // Big polls page slowly: keep other commands moving.
                tokio::spawn(async move {
                    let req = tl::functions::messages::GetPollVotes { peer: r.into(), id, option: None, offset: offset.clone(), limit: VOTES_PAGE };
                    match client.invoke(&req).await {
                        Ok(list) => {
                            let (voters, next) = voters(list);
                            out.send(Ev::PollVotes { peer, id, more: offset.is_some(), voters, next });
                        }
                        Err(e) => out.send(Ev::Error(lf!("Результати опитування: {e}", "Poll results: {e}"))),
                    }
                });
                Ok(())
            }
            Cmd::AddPollAnswer { peer, id, text: answer } => {
                let client = self.client()?;
                let r = self.peer_ref(peer)?;
                let answer = tl::types::InputPollAnswer { text: text(answer.trim()), media: None }.into();
                let res = client.invoke(&tl::functions::messages::AddPollAnswer { peer: r.into(), msg_id: id, answer }).await;
                self.refresh_message(&client, peer, r, id).await;
                res.map(|_| ()).map_err(|e| lf!("Варіант не додано: {e}", "Answer not added: {e}"))
            }
            Cmd::StopPoll { peer, id } => {
                let client = self.client()?;
                let r = self.peer_ref(peer)?;
                let res = stop_poll(&client, r, id).await;
                self.refresh_message(&client, peer, r, id).await;
                res.map_err(|e| lf!("Опитування не зупинено: {e}", "Poll not stopped: {e}"))
            }
            _ => Ok(()),
        }
    }

    pub(super) async fn send_poll(&self, peer: PeerId, poll: NewPoll, reply_to: Option<ReplyTo>, send_as: Option<PeerId>) -> Result<(), String> {
        let client = self.client()?;
        let r = self.peer_ref(peer)?;
        let send_as = self.send_as_ref(send_as)?;
        let quiz = poll.quiz.is_some();
        let (solution, solution_entities) = if quiz && !poll.solution.trim().is_empty() {
            let (t, e) = format::parse(poll.solution.trim());
            (Some(t), Some(e))
        } else {
            (None, None)
        };
        // Media goes up first, so a failure sends nothing.
        let attached_media = match &poll.media {
            Some(m) => Some(upload_media(&client, m).await?),
            None => None,
        };
        let mut answers = Vec::new();
        for (i, o) in poll.options.iter().enumerate() {
            let media = match poll.option_media.get(i).and_then(Option::as_ref) {
                Some(m) => Some(upload_media(&client, m).await?),
                None => None,
            };
            answers.push(tl::types::InputPollAnswer { text: text(o.trim()), media }.into());
        }
        let media = tl::types::InputMediaPoll {
            poll: tl::types::Poll {
                id: 0,
                closed: false,
                public_voters: !poll.anonymous,
                multiple_choice: poll.multiple && !quiz,
                quiz,
                open_answers: poll.open_answers && !quiz,
                revoting_disabled: poll.final_vote,
                shuffle_answers: poll.shuffle,
                hide_results_until_close: poll.hide_results && poll.close_period.is_some(),
                creator: false,
                subscribers_only: poll.subscribers_only,
                question: text(poll.question.trim()),
                answers,
                close_period: poll.close_period,
                close_date: None,
                countries_iso2: (!poll.countries.is_empty()).then_some(poll.countries),
                hash: 0,
            }
            .into(),
            correct_answers: poll.quiz.map(|i| vec![i as i32]),
            attached_media,
            solution,
            solution_entities,
            solution_media: None,
        };
        let local = ReplyTo::local(&reply_to);
        let reply_to = reply_to.as_ref().map(|x| self.input_reply(x)).transpose()?;
        let req = tl::functions::messages::SendMedia {
            silent: false,
            background: false,
            clear_draft: false,
            noforwards: false,
            update_stickersets_order: false,
            invert_media: false,
            allow_paid_floodskip: false,
            peer: r.into(),
            reply_to,
            media: media.into(),
            message: String::new(),
            random_id: jiff::Timestamp::now().as_nanosecond() as i64,
            reply_markup: None,
            entities: None,
            schedule_date: None,
            schedule_repeat_period: None,
            send_as,
            quick_reply_shortcut: None,
            effect: None,
            allow_paid_stars: None,
            suggested_post: None,
        };
        let updates = client.invoke(&req).await.map_err(|e| lf!("Опитування не надіслано: {e}", "Poll not sent: {e}"))?;
        // The reply carries only the new id: fetch the message to show it like any sent one.
        if let Some(id) = new_message_id(&updates)
            && let Ok(msgs) = client.get_messages_by_id(r, &[id]).await
            && let Some(Some(m)) = msgs.into_iter().next()
        {
            self.sent().emit(peer, &m, local, SendOpts::default());
        } else {
            self.out.send(Ev::Notice(lf!("Опитування надіслано", "Poll sent")));
        }
        Ok(())
    }
}

/// The poll is sent back as it is with `closed` set, as Telegram Desktop does. A quiz must name its
/// correct answer again: its index among the answers, taken from the results we see as its author.
async fn stop_poll(client: &grammers_client::Client, r: grammers_client::session::types::PeerRef, id: i32) -> Result<(), String> {
    let msg = client.get_messages_by_id(r, &[id]).await.map_err(|e| e.to_string())?.into_iter().flatten().next();
    let Some(grammers_client::media::Media::Poll(p)) = msg.as_ref().and_then(|m| m.media()) else {
        return Err(l!("Опитування не знайдено", "Poll not found").to_owned());
    };
    let mut poll = p.raw.clone();
    poll.closed = true;
    let correct: Vec<i32> = p
        .iter_voters_summary()
        .map(|v| v.filter(|v| v.correct).filter_map(|v| poll.answers.iter().position(|a| matches!(a, tl::enums::PollAnswer::Answer(a) if a.option == v.option))).map(|i| i as i32).collect())
        .unwrap_or_default();
    let media = tl::types::InputMediaPoll {
        correct_answers: (poll.quiz && !correct.is_empty()).then_some(correct),
        poll: poll.into(),
        attached_media: msg.as_ref().and_then(|m| attached_media(&m.raw)).and_then(media_to_input),
        solution: p.raw_results.solution.clone(),
        solution_entities: p.raw_results.solution_entities.clone(),
        solution_media: p.raw_results.solution_media.as_ref().and_then(media_to_input),
    };
    client
        .invoke(&tl::functions::messages::EditMessage {
            no_webpage: false,
            invert_media: false,
            peer: r.into(),
            id,
            message: None,
            media: Some(media.into()),
            reply_markup: None,
            entities: None,
            schedule_date: None,
            schedule_repeat_period: None,
            quick_reply_shortcut_id: None,
            rich_message: None,
        })
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_to_input_keeps_photo_doc_and_geo() {
        let photo = tl::enums::MessageMedia::Photo(tl::types::MessageMediaPhoto {
            spoiler: true,
            live_photo: false,
            photo: Some(tl::types::Photo {
                has_stickers: false,
                id: 42,
                access_hash: 7,
                file_reference: vec![1, 2],
                date: 0,
                sizes: Vec::new(),
                video_sizes: None,
                dc_id: 2,
            }
            .into()),
            ttl_seconds: Some(10),
            video: None,
        });
        assert!(matches!(
            media_to_input(&photo),
            Some(tl::enums::InputMedia::Photo(p)) if p.spoiler && p.ttl_seconds == Some(10) && matches!(p.id, tl::enums::InputPhoto::Photo(ref id) if id.id == 42 && id.access_hash == 7 && id.file_reference == [1, 2])
        ));

        let doc = tl::enums::MessageMedia::Document(tl::types::MessageMediaDocument {
            nopremium: false,
            spoiler: false,
            video: true,
            round: false,
            voice: false,
            document: Some(tl::types::Document {
                id: 99,
                access_hash: 5,
                file_reference: vec![3],
                date: 0,
                mime_type: "video/mp4".into(),
                size: 123,
                thumbs: None,
                video_thumbs: None,
                dc_id: 2,
                attributes: Vec::new(),
            }
            .into()),
            alt_documents: None,
            video_cover: None,
            video_timestamp: Some(4),
            ttl_seconds: None,
        });
        assert!(matches!(
            media_to_input(&doc),
            Some(tl::enums::InputMedia::Document(d)) if d.video_timestamp == Some(4) && matches!(d.id, tl::enums::InputDocument::Document(ref id) if id.id == 99 && id.access_hash == 5 && id.file_reference == [3])
        ));

        let geo = tl::enums::MessageMedia::Geo(tl::types::MessageMediaGeo {
            geo: tl::types::GeoPoint { long: 30.52, lat: 50.45, access_hash: 0, accuracy_radius: Some(50) }.into(),
        });
        assert!(matches!(
            media_to_input(&geo),
            Some(tl::enums::InputMedia::GeoPoint(g)) if matches!(g.geo_point, tl::enums::InputGeoPoint::Point(ref pt) if (pt.lat - 50.45).abs() < 1e-9 && (pt.long - 30.52).abs() < 1e-9 && pt.accuracy_radius == Some(50))
        ));
    }
}
