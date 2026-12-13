//! Fact checks under messages (`factCheck`, `messages.getFactCheck`), writing them for checkers
//! (`messages.editFactCheck` / `deleteFactCheck`) and member tags (`message.from_rank`), as in
//! Telegram Desktop.

use grammers_client::tl;
use serde::{Deserialize, Serialize};

use super::{Cmd, Ev, Worker};
use crate::format::{self, Span};
use crate::i18n::{l, lf};

/// The most ids one `messages.getFactCheck` takes, as Telegram Desktop sends them.
pub const FACT_CHECK_BATCH: usize = 100;
/// The text limit when the app config doesn't name one (`factcheck_length_limit`).
const LENGTH_LIMIT: usize = 1024;

/// A clarification independent checkers added to a message.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FactCheck {
    /// The text is missing or stale: `messages.getFactCheck` brings it when the message is shown.
    pub need_check: bool,
    /// ISO code of the checkers' country.
    pub country: String,
    pub text: String,
    pub spans: Vec<Span>,
}

impl FactCheck {
    fn from_tl(f: tl::enums::FactCheck) -> Self {
        let tl::enums::FactCheck::Check(f) = f;
        let (text, spans) = match f.text {
            Some(tl::enums::TextWithEntities::Entities(t)) => {
                let spans = format::from_entities(&t.text, &t.entities, 0);
                (t.text, spans)
            }
            None => (String::new(), Vec::new()),
        };
        Self { need_check: f.need_check, country: f.country.unwrap_or_default(), text, spans }
    }
}

impl Worker {
    pub(super) async fn factcheck_cmd(&mut self, cmd: Cmd) -> Result<(), String> {
        let client = self.client()?;
        let out = self.out.clone();
        match cmd {
            Cmd::LoadFactChecks { peer, mut ids } => {
                ids.truncate(FACT_CHECK_BATCH);
                let req = tl::functions::messages::GetFactCheck { peer: self.peer_ref(peer)?.into(), msg_id: ids.clone() };
                tokio::spawn(async move {
                    match client.invoke(&req).await {
                        // The answer goes in the order of the ids asked.
                        Ok(list) => out.send(Ev::FactChecks { peer, checks: ids.into_iter().zip(list.into_iter().map(FactCheck::from_tl)).collect() }),
                        Err(e) => out.send(Ev::Error(lf!("Не вдалося завантажити перевірку фактів: {e}", "Could not load the fact check: {e}"))),
                    }
                });
            }
            Cmd::LoadFactCheckRights => {
                tokio::spawn(async move {
                    // Not a checker unless the server says so: a failure only hides the menu item.
                    if let Ok(tl::enums::help::AppConfig::Config(c)) = client.invoke(&tl::functions::help::GetAppConfig { hash: 0 }).await {
                        out.send(rights(&c.config));
                    }
                });
            }
            Cmd::EditFactCheck { peer, id, text } => {
                let r = self.peer_ref(peer)?;
                let text = text.trim();
                let res = if text.is_empty() {
                    client.invoke(&tl::functions::messages::DeleteFactCheck { peer: r.into(), msg_id: id }).await.map(drop)
                } else {
                    let (text, entities) = format::parse(text);
                    let text = tl::types::TextWithEntities { text, entities }.into();
                    client.invoke(&tl::functions::messages::EditFactCheck { peer: r.into(), msg_id: id, text }).await.map(drop)
                };
                res.map_err(|e| lf!("Перевірку фактів не збережено: {e}", "Fact check not saved: {e}"))?;
                out.send(Ev::Notice(if text.is_empty() { l!("Перевірку фактів видалено.", "Fact check removed.") } else { l!("Перевірку фактів збережено.", "Fact check saved.") }.into()));
                // The server's copy, with the checkers' country, replaces what was shown.
                let req = tl::functions::messages::GetFactCheck { peer: r.into(), msg_id: vec![id] };
                let check = match client.invoke(&req).await {
                    Ok(list) => list.into_iter().next().map(FactCheck::from_tl).unwrap_or_default(),
                    Err(_) => FactCheck::default(),
                };
                out.send(Ev::FactChecks { peer, checks: vec![(id, check)] });
            }
            _ => {}
        }
        Ok(())
    }
}

/// `can_edit_factcheck` and `factcheck_length_limit` from the app config.
fn rights(config: &tl::enums::Jsonvalue) -> Ev {
    let tl::enums::Jsonvalue::JsonObject(obj) = config else { return Ev::FactCheckRights { can_edit: false, limit: LENGTH_LIMIT } };
    let get = |key: &str| obj.value.iter().find_map(|tl::enums::JsonobjectValue::JsonObjectValue(kv)| (kv.key == key).then_some(&kv.value));
    let can_edit = matches!(get("can_edit_factcheck"), Some(tl::enums::Jsonvalue::JsonBool(b)) if b.value);
    let limit = match get("factcheck_length_limit") {
        Some(tl::enums::Jsonvalue::JsonNumber(n)) if n.value >= 1.0 => n.value as usize,
        _ => LENGTH_LIMIT,
    };
    Ev::FactCheckRights { can_edit, limit }
}

/// The fact check a message arrived with.
pub(super) fn of_message(m: &tl::enums::Message) -> Option<FactCheck> {
    match m {
        tl::enums::Message::Message(x) => x.factcheck.clone().map(FactCheck::from_tl),
        _ => None,
    }
}

/// The member tag shown by the author's name (`from_rank`).
pub(super) fn rank(m: &tl::enums::Message) -> Option<String> {
    match m {
        tl::enums::Message::Message(x) => x.from_rank.clone().filter(|r| !r.trim().is_empty()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fact_check_keeps_text_country_and_staleness() {
        let text = tl::types::TextWithEntities { text: "No such study".into(), entities: vec![tl::types::MessageEntityBold { offset: 0, length: 2 }.into()] };
        let raw = tl::types::FactCheck { need_check: true, country: Some("UA".into()), text: Some(text.into()), hash: 7 };
        let f = FactCheck::from_tl(raw.into());
        assert!(f.need_check);
        assert_eq!((f.country.as_str(), f.text.as_str()), ("UA", "No such study"));
        assert_eq!(f.spans.len(), 1);
        // A stale check may come without a text: nothing to show until it is fetched.
        let bare = FactCheck::from_tl(tl::types::FactCheck { need_check: true, country: None, text: None, hash: 0 }.into());
        assert!(bare.text.is_empty() && bare.country.is_empty());
    }

    #[test]
    fn checkers_are_named_by_the_app_config() {
        let kv = |key: &str, value: tl::enums::Jsonvalue| tl::enums::JsonobjectValue::JsonObjectValue(tl::types::JsonObjectValue { key: key.into(), value });
        let config: tl::enums::Jsonvalue = tl::types::JsonObject {
            value: vec![kv("can_edit_factcheck", tl::types::JsonBool { value: true }.into()), kv("factcheck_length_limit", tl::types::JsonNumber { value: 512.0 }.into())],
        }
        .into();
        assert!(matches!(rights(&config), Ev::FactCheckRights { can_edit: true, limit: 512 }));
        // Nothing said: not a checker, and the usual limit.
        let empty: tl::enums::Jsonvalue = tl::types::JsonObject { value: Vec::new() }.into();
        assert!(matches!(rights(&empty), Ev::FactCheckRights { can_edit: false, limit: LENGTH_LIMIT }));
    }
}
