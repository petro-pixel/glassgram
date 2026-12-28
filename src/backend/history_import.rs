//! Importing chat history from other messengers (WhatsApp, etc.): read the first 16 KB of a
//! `.txt` export for `messages.checkHistoryImport`, confirm the target chat via
//! `messages.checkHistoryImportPeer`, then upload and run `initHistoryImport` + `startHistoryImport`.

use std::io::Read;
use std::path::{Path, PathBuf};

use grammers_client::tl;

use super::{Cmd, Ev, Worker, upload};
use crate::i18n::{l, lf};

/// Telegram inspects up to 16 KB from the start of the export file to detect messenger format.
const HEAD_BYTES: usize = 16 * 1024;
/// Distinct upload progress id so history imports never clash with active composer uploads.
const IMPORT_UPLOAD_ID: u64 = u64::MAX;

/// What `messages.checkHistoryImport` recognized from the file header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportParsed {
    pub pm: bool,
    pub group: bool,
    pub title: Option<String>,
    pub file: PathBuf,
}

/// Reads up to 16 KB of UTF-8 text from the start of `path`, backing up if the cap cuts a
/// multi-byte character and stripping an optional UTF-8 BOM.
pub fn read_import_head(path: &Path) -> Result<String, String> {
    let file = std::fs::File::open(path).map_err(|e| lf!("Не вдалося відкрити файл: {e}", "Could not open file: {e}"))?;
    let mut buf = Vec::with_capacity(HEAD_BYTES.min(4096));
    file.take(HEAD_BYTES as u64).read_to_end(&mut buf).map_err(|e| lf!("Не вдалося прочитати файл: {e}", "Could not read file: {e}"))?;
    let text = match std::str::from_utf8(&buf) {
        Ok(s) => s,
        Err(e) if e.error_len().is_none() && e.valid_up_to() > 0 => {
            std::str::from_utf8(&buf[..e.valid_up_to()]).map_err(|_| l!("Файл має бути у форматі UTF-8", "File must be UTF-8 text").to_owned())?
        }
        Err(_) => return Err(l!("Файл має бути у форматі UTF-8", "File must be UTF-8 text").to_owned()),
    };
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if text.trim().is_empty() {
        return Err(l!("Файл порожній", "File is empty").to_owned());
    }
    Ok(text.to_owned())
}

pub(super) fn parse_import_result(res: tl::enums::messages::HistoryImportParsed, file: PathBuf) -> ImportParsed {
    let tl::enums::messages::HistoryImportParsed::Parsed(p) = res;
    ImportParsed { pm: p.pm, group: p.group, title: p.title, file }
}

impl Worker {
    /// Checking an export header, checking a target peer, and uploading/starting history import.
    pub(super) async fn history_import_cmd(&mut self, cmd: Cmd) -> Result<(), String> {
        match cmd {
            Cmd::CheckHistoryImport(file) => {
                let client = self.client()?;
                let out = self.out.clone();
                tokio::spawn(async move {
                    let result = async {
                        let import_head = read_import_head(&file)?;
                        let res = client
                            .invoke(&tl::functions::messages::CheckHistoryImport { import_head })
                            .await
                            .map_err(|e| lf!("Не вдалося розпізнати файл: {e}", "Could not parse import file: {e}"))?;
                        Ok(parse_import_result(res, file))
                    }
                    .await;
                    out.send(Ev::HistoryImportChecked(result));
                });
                Ok(())
            }
            Cmd::CheckHistoryImportPeer(peer) => {
                let client = self.client()?;
                let r = self.peer_ref(peer)?;
                let out = self.out.clone();
                tokio::spawn(async move {
                    let result = client
                        .invoke(&tl::functions::messages::CheckHistoryImportPeer { peer: r.into() })
                        .await
                        .map(|tl::enums::messages::CheckedHistoryImportPeer::Peer(p)| p.confirm_text)
                        .map_err(|e| lf!("Не вдалося перевірити чат: {e}", "Could not check chat: {e}"));
                    out.send(Ev::HistoryImportPeerChecked { peer, result });
                });
                Ok(())
            }
            Cmd::StartHistoryImport { peer, file } => {
                let client = self.client()?;
                let r = self.peer_ref(peer)?;
                let out = self.out.clone();
                tokio::spawn(async move {
                    let result = async {
                        let (uploaded, _) = upload::upload(&client, &file, IMPORT_UPLOAD_ID, 0, 0, &out).await?;
                        let tl::enums::messages::HistoryImport::Import(h) = client
                            .invoke(&tl::functions::messages::InitHistoryImport { peer: r.into(), file: uploaded.raw, media_count: 0 })
                            .await
                            .map_err(|e| lf!("Не вдалося почати імпорт: {e}", "Could not initialize import: {e}"))?;
                        client
                            .invoke(&tl::functions::messages::StartHistoryImport { peer: r.into(), import_id: h.id })
                            .await
                            .map_err(|e| lf!("Не вдалося запустити імпорт: {e}", "Could not start import: {e}"))?;
                        Ok(())
                    }
                    .await;
                    out.send(Ev::HistoryImportDone(result));
                });
                Ok(())
            }
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(name: &str) -> PathBuf {
        let dir = crate::platform::temp_file("history-import-test");
        let _ = std::fs::create_dir_all(&dir);
        dir.join(name)
    }

    #[test]
    fn import_head_reads_utf8_and_handles_boundary() {
        let path = temp_path("cyrillic.txt");
        // 2-byte UTF-8 chars ensure byte 16384 falls inside a code point when preceded by 1 ASCII byte.
        let mut data = String::from("\u{feff}A");
        data.push_str(&"Я".repeat(9000));
        std::fs::write(&path, &data).unwrap();
        let head = read_import_head(&path).unwrap();
        assert!(head.starts_with('A'));
        assert!(!head.starts_with('\u{feff}'));
        assert!(head.len() <= HEAD_BYTES);
        assert!(head.len() > HEAD_BYTES - 4);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn import_head_rejects_empty_and_invalid_utf8() {
        let empty = temp_path("empty.txt");
        std::fs::write(&empty, "   \n").unwrap();
        assert!(read_import_head(&empty).is_err());

        let bad = temp_path("bad.txt");
        std::fs::write(&bad, [0xff, 0xfe, 0x80]).unwrap();
        assert!(read_import_head(&bad).is_err());
        let _ = std::fs::remove_dir_all(empty.parent().unwrap());
    }

    #[test]
    fn import_parsed_converts_tl() {
        let tl_val = tl::enums::messages::HistoryImportParsed::Parsed(tl::types::messages::HistoryImportParsed {
            pm: false,
            group: true,
            title: Some("Team chat".into()),
        });
        let p = parse_import_result(tl_val, PathBuf::from("chat.txt"));
        assert!(!p.pm && p.group);
        assert_eq!(p.title.as_deref(), Some("Team chat"));
        assert_eq!(p.file, PathBuf::from("chat.txt"));
    }
}
