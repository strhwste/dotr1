//! The owner's gateway asked in place of OpenAI's services, under TLS to its pinned certificate.

use super::boundary;
use crate::log;
use crate::net::web;
use crate::wifi::radio::NetworkDown;
use r1_funcore::asr;
use r1_funcore::codec::form;
use r1_funcore::codec::http::POST;
use r1_funcore::openai::fault::Fault;
use r1_funcore::openai::gateway;
use r1_funcore::openai::home::Endpoint;
use r1_funcore::openai::models::TIMEOUT;
use r1_funcore::openai::request::check_length;
use r1_funcore::openai::transcript::parse_answer;
use std::io;
use std::time::Instant;

/// Has the gateway write a recording's words down; returns them, empty where nothing was said.
pub fn transcribe(endpoint: &Endpoint, down: &NetworkDown, recording: &[u8]) -> Result<String, Fault> {
    let start = Instant::now();
    let sound = asr::to_recognition_wav(recording)
        .map_err(|flaw| Fault::Temporary(format!("the recording is no sound the gateway can be sent: {flaw}")))?;
    let target = gateway::transcription_target(endpoint)
        .ok_or_else(|| Fault::Refused("the gateway's address is no URL".into()))?;
    let boundary = boundary()?;
    let kind = form::content_type(&boundary);
    let body = gateway::transcription_form(&boundary, &sound);
    let bearer = endpoint.bearer();
    let headers = [("Content-Type", kind.as_str()), ("Authorization", bearer.as_str())];
    let mut stream = web::reach_pinned(&target, endpoint.pin(), down)?;
    stream.set_timeout(TIMEOUT);
    let (status, answer) = web::ask_once(stream, (POST, &target), (&headers, &body), |answer| {
        let body = answer.read_checked(|bytes| check_length(bytes).map_err(io::Error::other))?;
        Ok((answer.head.status, body))
    })?;
    let transcript = parse_answer(&answer).map_err(|error| error.to_fault(status))?;
    log!(
        "home: {} bytes of sound written down as {} characters in {} ms, by the gateway",
        sound.len(),
        transcript.words.chars().count(),
        start.elapsed().as_millis()
    );
    Ok(transcript.words)
}
