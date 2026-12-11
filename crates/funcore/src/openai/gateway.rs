//! The owner's gateway (LiteLLM, filled by the home server with the home's models): the requests the device asks of it in place of
//! OpenAI's services.

use super::home::Endpoint;
use crate::codec::form::Form;
use crate::codec::http::Target;
use alloc::vec::Vec;

const TRANSCRIPTIONS: &str = "/audio/transcriptions";
// The model that writes speech down where the gateway does: the name the home server gives every Whisper it pools.
const TRANSCRIBER: &str = "whisper-1";
const FILE_NAME: &str = "note.wav";
const FILE_KIND: &str = "audio/wav";
const FORM_SLACK: usize = 256;

/// Where a recording's words are written down on the gateway.
pub fn transcription_target(endpoint: &Endpoint) -> Option<Target> {
    endpoint.target(TRANSCRIPTIONS)
}

/// A transcription request's body: a form with the model and the recording as 16 kHz WAV; the answer is JSON whose
/// `text` holds the words, as OpenAI's is.
pub fn transcription_form(boundary: &str, sound: &[u8]) -> Vec<u8> {
    let form = Form::new(boundary, sound.len() + FORM_SLACK).text("model", TRANSCRIBER).text("response_format", "json");
    form.file("file", FILE_NAME, FILE_KIND, sound).end()
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;

    #[test]
    fn transcription_asked() {
        let code =
            format!("r1metal-endpoint 1\nrole gateway\nurl https://homeserver:8443\nkey k\npin sha256:{}", "ab".repeat(32));
        let endpoint = Endpoint::parse(&code).unwrap();
        assert_eq!(transcription_target(&endpoint).unwrap().path, "/v1/audio/transcriptions");
        let form = transcription_form("XB", b"RIFF");
        let text = core::str::from_utf8(&form).unwrap();
        assert!(
            text.contains("name=\"model\"\r\n\r\nwhisper-1\r\n") && text.contains("filename=\"note.wav\""),
            "{text}"
        );
    }
}
