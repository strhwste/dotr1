//! The owner's agent (Nous Research's Hermes Agent), which the robot's turns go to while its endpoint is kept: a turn's
//! request to its Chat Completions and the answer streamed back.

use super::fault::Fault;
use super::home::Endpoint;
use crate::base::json::{escape, text_at, unescape};
use crate::codec::http::{FORBIDDEN, OK, Target, UNAUTHORIZED, USER_AGENT};
use alloc::format;
use alloc::string::String;

const PATH: &str = "/chat/completions";
const MODEL: &str = "hermes-agent";
// The header Hermes keeps one conversation by, and the device's one conversation.
const SESSION_HEADER: &str = "X-Hermes-Session-Id";
const SESSION: &str = "r1metal";
const DONE: &str = "[DONE]";

/// Where a turn is sent on the agent.
pub fn target(endpoint: &Endpoint) -> Option<Target> {
    endpoint.target(PATH)
}

/// The headers of a turn's request, with `bearer` from `Endpoint::bearer`.
pub fn headers(bearer: &str) -> [(&'static str, &str); 5] {
    [
        ("User-Agent", USER_AGENT),
        ("Authorization", bearer),
        ("Accept", super::request::EVENTS),
        ("Content-Type", super::request::JSON),
        (SESSION_HEADER, SESSION),
    ]
}

/// A turn's body: the message as the one new user message, the answer streamed. The agent keeps the conversation.
pub fn to_body(message: &str) -> String {
    format!(
        "{{\"model\":\"{MODEL}\",\"stream\":true,\"messages\":[{{\"role\":\"user\",\"content\":\"{}\"}}]}}",
        escape(message)
    )
}

/// An event of the streamed answer.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Chunk {
    Text(String),
    Done,
    Other,
}

/// Reads an event's data.
pub fn parse_chunk(data: &str) -> Chunk {
    if data.trim() == DONE {
        return Chunk::Done;
    }
    match text_at(data, &["choices", "delta", "content"]) {
        Some(text) if !text.is_empty() => Chunk::Text(unescape(text)),
        _ => Chunk::Other,
    }
}

/// Whether an answer of that status is the reply; why the turn failed where not: a refused key fails every turn alike.
pub fn check_status(status: u16) -> Result<(), Fault> {
    match status {
        OK => Ok(()),
        UNAUTHORIZED | FORBIDDEN => Err(Fault::Refused(format!("the agent refuses the key, status {status}"))),
        _ => Err(Fault::Temporary(format!("the agent answers status {status}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_asked_and_read() {
        let body = to_body("Hi \"you\"\n");
        assert!(body.contains("\"stream\":true") && body.contains("\"content\":\"Hi \\\"you\\\"\\n\""), "{body}");
        let bearer = String::from("Bearer k");
        assert!(headers(&bearer).contains(&(SESSION_HEADER, SESSION)), "one conversation the agent keeps");
        let chunk = r#"{"id":"c","object":"chat.completion.chunk","choices":[{"index":0,"delta":{"content":"Gr\u00fc\u00dfe \"x\""}}]}"#;
        assert_eq!(parse_chunk(chunk), Chunk::Text(String::from("Grüße \"x\"")));
        let role = r#"{"choices":[{"index":0,"delta":{"role":"assistant"}}]}"#;
        assert_eq!(parse_chunk(role), Chunk::Other);
        assert_eq!(parse_chunk(r#"{"choices":[{"delta":{"content":""},"finish_reason":"stop"}]}"#), Chunk::Other);
        assert_eq!(parse_chunk(" [DONE]"), Chunk::Done);
        assert_eq!(parse_chunk(r#"{"type":"hermes.tool.progress"}"#), Chunk::Other);
        assert_eq!(check_status(200), Ok(()));
        assert!(
            matches!(check_status(401), Err(Fault::Refused(_)))
                && matches!(check_status(502), Err(Fault::Temporary(_)))
        );
    }
}
