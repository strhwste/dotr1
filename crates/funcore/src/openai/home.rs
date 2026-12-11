//! The owner's home servers, which stand in for OpenAI's: the agent (Nous Research's Hermes Agent), which the robot's
//! turns go to, and the gateway (LiteLLM, which the home server fills with the home's models), which writes speech down, reads
//! text aloud and serves every other model. Each is reached under TLS whose certificate the device trusts by its
//! pinned SHA-256 alone, and brought over by a scanned code that carries its address, key and pin.

use crate::base::code::{hex, unhex};
use crate::codec::http::Target;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// The directory of the kept endpoints, one file each, under the data partition's private directory.
pub const DIRECTORY: &str = ".r1metal/home";
// The first line of every code and file, and the version of what follows.
const HEADER: &str = "r1metal-endpoint 1";
const VERSION_PATH: &str = "/v1";
const PIN_PREFIX: &str = "sha256:";
const HTTPS_PORT: u16 = 443;
// The longest key taken: the servers' keys are tokens of a few dozen characters.
const MAX_KEY: usize = 512;
/// The bytes of a pin: a SHA-256.
pub const PIN_BYTES: usize = 32;

/// What a home server stands in for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    /// The agent the robot's turns go to.
    Agent,
    /// The gateway to every other model: speech both ways and the language models.
    Gateway,
}

impl Role {
    pub const ALL: [Role; 2] = [Role::Agent, Role::Gateway];

    /// The word in a code, which also names the role's file.
    pub const fn to_word(self) -> &'static str {
        match self {
            Role::Agent => "agent",
            Role::Gateway => "gateway",
        }
    }

    fn parse(word: &str) -> Option<Role> {
        Role::ALL.into_iter().find(|role| role.to_word() == word)
    }
}

/// Why a scanned code is no endpoint.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Flaw {
    /// Not a code of an endpoint: its first line is not the header.
    NotACode,
    NoRole,
    /// No `https` address.
    NoAddress,
    /// No key, or one with blanks or controls.
    NoKey,
    /// No SHA-256 of the server's certificate.
    NoPin,
}

/// A home server: its role, base address, key and the SHA-256 of its certificate.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Endpoint {
    role: Role,
    address: String,
    key: String,
    pin: [u8; PIN_BYTES],
}

fn is_key(key: &str) -> bool {
    !key.is_empty() && key.len() <= MAX_KEY && key.bytes().all(|byte| byte.is_ascii_graphic())
}

// The base address without the slash or `/v1` it may end in; none for what is no `https` URL without a query.
fn base(address: &str) -> Option<String> {
    let target = Target::parse(address).filter(|target| !target.plain && !target.path.contains(['?', '#']))?;
    let trimmed = address.trim_end_matches('/');
    let trimmed = trimmed.strip_suffix(VERSION_PATH).unwrap_or(trimmed);
    (!target.host.is_empty()).then(|| trimmed.into())
}

// A pin written `sha256:` and 64 hex digits, colons between pairs allowed, as `openssl x509 -fingerprint` prints it.
fn parse_pin(text: &str) -> Option<[u8; PIN_BYTES]> {
    let digits: String = text.strip_prefix(PIN_PREFIX)?.chars().filter(|character| *character != ':').collect();
    unhex(&digits)?.try_into().ok()
}

impl Endpoint {
    /// Reads an endpoint off a scanned code or a kept file: the header, then `role`, `url`, `key` and `pin` lines.
    pub fn parse(text: &str) -> Result<Endpoint, Flaw> {
        let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
        if lines.next() != Some(HEADER) {
            return Err(Flaw::NotACode);
        }
        let fields: Vec<(&str, &str)> =
            lines.filter_map(|line| line.split_once(' ')).map(|(name, value)| (name, value.trim())).collect();
        let field = |name: &str| fields.iter().find(|(field, _)| *field == name).map(|(_, value)| *value);
        let role = field("role").and_then(Role::parse).ok_or(Flaw::NoRole)?;
        let address = field("url").and_then(base).ok_or(Flaw::NoAddress)?;
        let key = field("key").filter(|key| is_key(key)).ok_or(Flaw::NoKey)?;
        let pin = field("pin").and_then(parse_pin).ok_or(Flaw::NoPin)?;
        Ok(Endpoint { role, address, key: key.into(), pin })
    }

    /// The text of its file, which reads back as the code did.
    pub fn to_file_text(&self) -> String {
        format!(
            "{HEADER}\nrole {}\nurl {}\nkey {}\npin {PIN_PREFIX}{}\n",
            self.role.to_word(),
            self.address,
            self.key,
            hex(&self.pin)
        )
    }

    pub const fn role(&self) -> Role {
        self.role
    }

    /// The SHA-256 of the one certificate the server is trusted by.
    pub const fn pin(&self) -> &[u8; PIN_BYTES] {
        &self.pin
    }

    /// The address of a service of the server, by its path under `/v1`.
    pub fn target(&self, path: &str) -> Option<Target> {
        Target::parse(&format!("{}{VERSION_PATH}{path}", self.address))
    }

    /// The `Authorization` value of the key.
    pub fn bearer(&self) -> String {
        format!("Bearer {}", self.key)
    }

    // The server's name and port, for the log; never the key.
    fn to_host_text(&self) -> String {
        match Target::parse(&self.address) {
            Some(target) if target.port == HTTPS_PORT => target.host,
            Some(target) => format!("{}:{}", target.host, target.port),
            None => String::new(),
        }
    }
}

/// Whether a certificate of that SHA-256 is the one an endpoint is pinned to.
pub fn is_pinned(sum: &[u8; PIN_BYTES], pin: &[u8; PIN_BYTES]) -> bool {
    sum == pin
}

/// What the main loop asks of the endpoints' keeper.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Order {
    Keep(Endpoint),
    Forget(Role),
}

/// The log line of an endpoint kept, or of a role's forgotten; it names the server, never the key.
pub fn to_kept_line(role: Role, endpoint: Option<&Endpoint>) -> String {
    match endpoint {
        Some(endpoint) => format!("home: the {} is {}", role.to_word(), endpoint.to_host_text()),
        None => format!("home: no {} is kept", role.to_word()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "sk-Fake-Key.0";
    const PIN: &str = "sha256:00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";

    fn code(role: &str, url: &str, key: &str, pin: &str) -> String {
        format!("{HEADER}\nrole {role}\nurl {url}\nkey {key}\npin {pin}\n")
    }

    #[test]
    fn codes_read() {
        let endpoint = Endpoint::parse(&code("gateway", "https://192.168.1.10:8443/v1/", KEY, PIN)).unwrap();
        assert_eq!(endpoint.role(), Role::Gateway);
        assert_eq!(endpoint.to_file_text(), code("gateway", "https://192.168.1.10:8443", KEY, PIN));
        assert_eq!(Endpoint::parse(&endpoint.to_file_text()), Ok(endpoint.clone()), "the file reads back");
        let target = endpoint.target("/audio/speech").unwrap();
        assert_eq!(
            (target.host.as_str(), target.port, target.path.as_str()),
            ("192.168.1.10", 8443, "/v1/audio/speech")
        );
        assert_eq!(endpoint.bearer(), format!("Bearer {KEY}"));
        assert_eq!(endpoint.pin()[..2], [0x00, 0x11]);
        assert!(is_pinned(&endpoint.pin, endpoint.pin()) && !is_pinned(&[0; PIN_BYTES], endpoint.pin()));
        let line = to_kept_line(Role::Gateway, Some(&endpoint));
        assert_eq!(line, "home: the gateway is 192.168.1.10:8443", "the log never names the key");
        assert_eq!(to_kept_line(Role::Agent, None), "home: no agent is kept");
        let colons =
            "sha256:00:11:22:33:44:55:66:77:88:99:AA:BB:CC:DD:EE:FF:00:11:22:33:44:55:66:77:88:99:AA:BB:CC:DD:EE:FF";
        let agent =
            Endpoint::parse(&format!("\n {HEADER}\r\nrole agent\nurl https://homeserver/hermes\nkey {KEY}\npin {colons}"));
        assert_eq!(
            agent.map(|agent| (agent.role(), agent.pin)),
            Ok((Role::Agent, endpoint.pin)),
            "as openssl prints it"
        );
        for (text, flaw) in [
            (format!("https://homeserver\n{KEY}"), Flaw::NotACode),
            (code("robot", "https://homeserver", KEY, PIN), Flaw::NoRole),
            (code("agent", "http://192.168.1.10:8642", KEY, PIN), Flaw::NoAddress),
            (code("agent", "https://homeserver/?a=1", KEY, PIN), Flaw::NoAddress),
            (code("agent", "https://homeserver", "a key", PIN), Flaw::NoKey),
            (code("agent", "https://homeserver", KEY, "sha256:0011"), Flaw::NoPin),
            (code("agent", "https://homeserver", KEY, &PIN[7..]), Flaw::NoPin),
        ] {
            assert_eq!(Endpoint::parse(&text), Err(flaw), "{text:?}");
        }
    }
}
