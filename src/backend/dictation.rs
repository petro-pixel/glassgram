//! Dictation (Telegram Desktop 7.5): a recording is uploaded and turned into text for the message
//! field instead of being sent (`messages.transcribeAudioFile`, layer 233).

use grammers_client::session::types::PeerId;
use grammers_client::tl;

use super::account::rpc_name;
use super::{Cmd, Ev, Transcript, Worker};
use crate::i18n::{l, lf};

/// The server's refusals in words; the rest as they come.
fn dictation_error(e: &grammers_client::InvocationError) -> String {
    match rpc_name(e) {
        Some("PREMIUM_ACCOUNT_REQUIRED") => l!("Диктування доступне з Telegram Premium", "Dictation needs Telegram Premium").to_owned(),
        Some("TRANSCRIPTION_FAILED") => l!("Не вдалося розпізнати мовлення", "Could not recognise the speech").to_owned(),
        Some("MSG_VOICE_TOO_LONG" | "VOICE_TOO_LONG") => l!("Запис задовгий для диктування", "The recording is too long to dictate").to_owned(),
        _ => lf!("Не вдалося розпізнати: {e}", "Could not recognise: {e}"),
    }
}

impl Worker {
    pub(super) async fn dictation_cmd(&mut self, cmd: Cmd) -> Result<(), String> {
        let path = match cmd {
            Cmd::Dictate(path) => path,
            Cmd::LoadDictationLangs(peer) => return self.dictation_langs(peer).await,
            _ => return Ok(()),
        };
        let client = self.client()?;
        let out = self.out.clone();
        // Uploading and recognising take seconds: other commands go on meanwhile.
        tokio::spawn(async move {
            let up = client.upload_file(&path).await;
            // The recording is ours and only needed for the upload.
            let _ = std::fs::remove_file(&path);
            let result = match up {
                Err(e) => Err(lf!("Не вдалося надіслати запис: {e}", "Could not upload the recording: {e}")),
                Ok(f) => match client.invoke(&tl::functions::messages::TranscribeAudioFile { file: f.raw }).await {
                    Ok(tl::enums::messages::TranscribedAudio::Audio(t)) => {
                        let trial = t.trial_remains_num.map(|n| (n, t.trial_remains_until_date.unwrap_or(0) as i64));
                        Ok((t.transcription_id, Transcript { pending: t.pending, text: t.text, id: t.transcription_id, trial }))
                    }
                    Err(e) => Err(dictation_error(&e)),
                },
            };
            out.send(Ev::Dictated(result));
        });
        Ok(())
    }

    async fn dictation_langs(&mut self, peer: Option<PeerId>) -> Result<(), String> {
        let input = match peer {
            Some(p) => Some(self.peer_ref(p)?.into()),
            None => None,
        };
        let langs = self.client()?.invoke(&tl::functions::messages::GetTranscriptionLangs { peer: input }).await.map_err(|e| lf!("Не вдалося завантажити мови: {e}", "Could not load the languages: {e}"));
        self.out.send(Ev::DictationLangs { peer, langs });
        Ok(())
    }
}

/// `updateTranscribedAudioFile`: more of a pending dictation, or all of it.
pub(super) fn update_event(u: &tl::types::UpdateTranscribedAudioFile) -> Ev {
    Ev::Dictated(Ok((u.transcription_id, Transcript { pending: u.pending, text: u.text.clone(), id: u.transcription_id, trial: None })))
}
