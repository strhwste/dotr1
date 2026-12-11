//! The owner's agent: a server that speaks OpenAI's Chat Completions under TLS (Nous Research's Hermes Agent), which the
//! robot's turns go to while its endpoint is kept. Its scanned code, its file, its request and its streamed answer.

use super::fault::Fault;
use crate::base::json::{escape, text_at, unescape};
use crate::codec::http::{FORBIDDEN, OK, Target, UNAUTHORIZED, USER_AGENT};
use alloc::format;
use alloc::string::String;

/// The endpoint's directory under the data partition's private directory.
pub const DIRECTORY: &str = ".r1metal/agent";
pub const FILE: &str = "endpoint";
const PATH: &str = "/v1/chat/completions";
const VERSION_PATH: &str = "/v1";
const MODEL: &str = "hermes-agent";
// The header Hermes keeps one conversation by, and the device's one conversation.
const SESSION_HEADER: &str = "X-Hermes-Session-Id";
const SESSION: &str = "r1metal";
const HTTPS_PORT: u16 = 443;
const DONE: &str = "[DONE]";
// The longest key taken: Hermes' keys are tokens of a few dozen characters.
const MAX_KEY: usize = 512;

/// Why a scanned code is no endpoint.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Flaw {
    /// Not an `https` address on its first line.
    NoAddress,
    /// No key on its second line, or one with blanks or controls.
    NoKey,
}

/// The agent's base address and its key.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Endpoint {
    address: String,
    key: String,
}

fn is_key(key: &str) -> bool {
    !key.is_empty() && key.len() <= MAX_KEY && key.bytes().all(|byte| byte.is_ascii_graphic())
}

// The base address without the slash or `/v1` it may end in; none for what is no `https` URL.
fn base(address: &str) -> Option<String> {
    let target = Target::parse(address).filter(|target| !target.plain)?;
    let trimmed = address.trim_end_matches('/');
    let trimmed = trimmed.strip_suffix(VERSION_PATH).unwrap_or(trimmed);
    (!target.path.contains(['?', '#'])).then(|| trimmed.into())
}

impl Endpoint {
    /// Reads an endpoint off a scanned code or a kept file: the `https` address on the first line, the key on the
    /// second.
    pub fn parse(text: &str) -> Result<Endpoint, Flaw> {
        let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
        let address = lines.next().and_then(base).ok_or(Flaw::NoAddress)?;
        let key = lines.next().filter(|key| is_key(key)).ok_or(Flaw::NoKey)?;
        Ok(Endpoint { address, key: key.into() })
    }

    /// The file's text: the address and the key, a line each.
    pub fn to_file_text(&self) -> String {
        format!("{}\n{}\n", self.address, self.key)
    }

    /// Where a turn is sent.
    pub fn target(&self) -> Option<Target> {
        Target::parse(&format!("{}{VERSION_PATH}{}", self.address, &PATH[VERSION_PATH.len()..]))
    }

    /// The `Authorization` value of the key.
    pub fn bearer(&self) -> String {
        format!("Bearer {}", self.key)
    }

    // The server's name and port, for the log; never the key.
    fn to_host_text(&self) -> String {
        match self.target() {
            Some(target) if target.port == HTTPS_PORT => target.host,
            Some(target) => format!("{}:{}", target.host, target.port),
            None => String::new(),
        }
    }
}

/// The headers of a turn's request, with `bearer` from [`Endpoint::bearer`].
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

/// What the main loop asks of the endpoint's keeper.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Order {
    Keep(Endpoint),
    Forget,
}

/// The log line of an endpoint kept or forgotten; it names the server, never the key.
pub fn to_kept_line(endpoint: Option<&Endpoint>) -> String {
    match endpoint {
        Some(endpoint) => format!("agent: the robot's turns go to {}", endpoint.to_host_text()),
        None => String::from("agent: the robot's turns go to OpenAI"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "hk_Fake-Key.0";

    #[test]
    fn codes_read() {
        let endpoint = Endpoint::parse(&format!("https://box.tail1.ts.net/v1/\n{KEY}\n")).unwrap();
        assert_eq!(endpoint.to_file_text(), format!("https://box.tail1.ts.net\n{KEY}\n"), "the /v1 is the device's");
        assert_eq!(Endpoint::parse(&endpoint.to_file_text()), Ok(endpoint.clone()), "the file reads back");
        let target = endpoint.target().unwrap();
        assert_eq!((target.host.as_str(), target.port, target.path.as_str()), ("box.tail1.ts.net", 443, PATH));
        assert_eq!(endpoint.bearer(), format!("Bearer {KEY}"));
        let ported = Endpoint::parse(&format!("  https://10.0.0.2:8443/hermes \r\n {KEY} ")).unwrap();
        assert_eq!(ported.target().unwrap().path, "/hermes/v1/chat/completions", "a path stays before /v1");
        assert_eq!(ported.to_host_text(), "10.0.0.2:8443");
        assert!(!to_kept_line(Some(&ported)).contains(KEY), "the log never names the key");
        for (code, flaw) in [
            (format!("http://100.64.0.10:8642\n{KEY}"), Flaw::NoAddress),
            (format!("http://localhost:8642\n{KEY}"), Flaw::NoAddress),
            (format!("{KEY}\nhttps://box.ts.net"), Flaw::NoAddress),
            (format!("https://box.ts.net/?a=1\n{KEY}"), Flaw::NoAddress),
            (String::from("https://box.ts.net"), Flaw::NoKey),
            (String::from("https://box.ts.net\nan key"), Flaw::NoKey),
            (String::new(), Flaw::NoAddress),
        ] {
            assert_eq!(Endpoint::parse(&code), Err(flaw), "{code:?}");
        }
    }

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
