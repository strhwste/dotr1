use crate::net::dial::{self, Wire};
use crate::wifi::radio::NetworkDown;
use r1_funcore::net::tls::{Purpose, Roots, Versions, to_text};
use r1_funcore::openai::home::{PIN_BYTES, is_pinned};
use r1_funcore::signal::service;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, WebPkiSupportedAlgorithms, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{
    CertificateError, ClientConfig, ClientConnection, DigitallySignedStruct, HandshakeKind, RootCertStore,
    SignatureScheme, StreamOwned,
};
use std::io::{self, Read, Write};
use std::net::SocketAddr;
use std::os::fd::RawFd;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

fn public_roots() -> RootCertStore {
    let roots = RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
    #[cfg(test)]
    let roots = crate::net::served::add_test_root(roots);
    roots
}

fn signal_roots() -> RootCertStore {
    let mut roots = RootCertStore::empty();
    for der in service::ROOTS {
        roots.add(rustls::pki_types::CertificateDer::from(der)).expect("Signal's roots are certificates");
    }
    roots
}

// Trusts the one certificate whose SHA-256 is pinned, whatever signed it and whatever names it holds; the server still
// proves with its signature that it holds the certificate's key.
#[derive(Debug)]
struct Pinned {
    pin: [u8; PIN_BYTES],
    algorithms: WebPkiSupportedAlgorithms,
}

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if is_pinned(&crate::crypto::sha256(end_entity), &self.pin) {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::InvalidCertificate(CertificateError::ApplicationVerificationFailure))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signed: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(message, certificate, signed, &self.algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signed: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, certificate, signed, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::aws_lc_rs::default_provider())
}

// A configuration of HTTP's terms that trusts the pinned certificate alone; made for each connection, so none resumes.
fn pinned_config(pin: &[u8; PIN_BYTES]) -> Arc<ClientConfig> {
    let provider = provider();
    let verifier = Pinned { pin: *pin, algorithms: provider.signature_verification_algorithms };
    let mut config = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(rustls::DEFAULT_VERSIONS)
        .expect("the library's own versions and suites agree")
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth();
    config.alpn_protocols = Purpose::Http.protocols().iter().map(|protocol| protocol.to_vec()).collect();
    Arc::new(config)
}

fn build_config(purpose: Purpose) -> Arc<ClientConfig> {
    let versions: &[&'static rustls::SupportedProtocolVersion] = match purpose.versions() {
        Versions::Both => rustls::DEFAULT_VERSIONS,
        Versions::Tls13 => &[&rustls::version::TLS13],
    };
    let roots = match purpose.roots() {
        Roots::Public => public_roots(),
        Roots::Signal => signal_roots(),
    };
    let mut config = ClientConfig::builder_with_provider(provider())
        .with_protocol_versions(versions)
        .expect("the library's own versions and suites agree")
        .with_root_certificates(roots)
        .with_no_client_auth();
    config.alpn_protocols = purpose.protocols().iter().map(|protocol| protocol.to_vec()).collect();
    Arc::new(config)
}

// One configuration a purpose for the process, so that a server met again resumes.
fn config(purpose: Purpose) -> Arc<ClientConfig> {
    static CONFIGS: [OnceLock<Arc<ClientConfig>>; Purpose::ALL.len()] = [const { OnceLock::new() }; Purpose::ALL.len()];
    Arc::clone(CONFIGS[purpose as usize].get_or_init(|| build_config(purpose)))
}

/// A client's side of TLS toward the server of `name` for `purpose`, before its first byte: what is no name of a server is refused here.
pub fn session(name: &str, purpose: Purpose) -> io::Result<ClientConnection> {
    let server = ServerName::try_from(name.to_owned()).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    ClientConnection::new(config(service::to_purpose(name, purpose)), server).map_err(io::Error::other)
}

// A client's side of TLS toward a home server, trusted by its pinned certificate alone.
fn pinned_session(name: &str, pin: &[u8; PIN_BYTES]) -> io::Result<ClientConnection> {
    let server = ServerName::try_from(name.to_owned()).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    ClientConnection::new(pinned_config(pin), server).map_err(io::Error::other)
}

/// A connection to a server: in the clear to the device's own recognizer, or under TLS to any service.
pub enum Stream {
    /// A connection in the clear, which only the device's own loopback address takes.
    Plain(Wire),
    /// A client's side of TLS toward a server.
    Secure(Box<StreamOwned<ClientConnection, Wire>>),
}

impl Stream {
    // Connects to the first of `addresses` that answers and greets it as `name` for `purpose`: the stream, the address reached and how long the connection took from `start`.
    pub(super) fn reach(
        addresses: &[SocketAddr],
        name: &str,
        purpose: Purpose,
        start: Instant,
        down: &NetworkDown,
    ) -> io::Result<(Stream, String, Duration)> {
        let wire = dial::connect(addresses, down)?;
        let (peer, connect_time) = (wire.peer(), start.elapsed());
        Ok((Stream::handshake(wire, session(name, purpose)?)?, peer, connect_time))
    }

    // Connects as `reach` does, to a home server trusted by its pinned certificate alone.
    pub(super) fn reach_pinned(
        addresses: &[SocketAddr],
        name: &str,
        pin: &[u8; PIN_BYTES],
        start: Instant,
        down: &NetworkDown,
    ) -> io::Result<(Stream, String, Duration)> {
        let wire = dial::connect(addresses, down)?;
        let (peer, connect_time) = (wire.peer(), start.elapsed());
        Ok((Stream::handshake(wire, pinned_session(name, pin)?)?, peer, connect_time))
    }

    // Connects in the clear to the first of `addresses` that answers, with no TLS and no name: the device's own recognizer on the loopback alone.
    pub(super) fn plain(
        addresses: &[SocketAddr],
        start: Instant,
        down: &NetworkDown,
    ) -> io::Result<(Stream, String, Duration)> {
        let wire = dial::connect(addresses, down)?;
        let (peer, connect_time) = (wire.peer(), start.elapsed());
        Ok((Stream::Plain(wire), peer, connect_time))
    }

    fn handshake(mut wire: Wire, mut session: ClientConnection) -> io::Result<Stream> {
        while session.is_handshaking() {
            session.complete_io(&mut wire)?;
        }
        Ok(Stream::Secure(Box::new(StreamOwned::new(session, wire))))
    }

    /// Sets how long each wait on the peer may take.
    pub fn set_timeout(&mut self, timeout: Duration) {
        match self {
            Stream::Plain(wire) => wire.timeout = timeout,
            Stream::Secure(conn) => conn.sock.timeout = timeout,
        }
    }

    pub(super) fn network_down(&self) -> &NetworkDown {
        match self {
            Stream::Plain(wire) => &wire.down,
            Stream::Secure(conn) => &conn.sock.down,
        }
    }

    /// Readable when the server may have written: `is_ready` then tells whether a read would wait.
    pub fn fd(&self) -> RawFd {
        match self {
            Stream::Plain(wire) => wire.fd(),
            Stream::Secure(conn) => conn.sock.fd(),
        }
    }

    /// True where a read would not wait: what the server wrote, or its close, has come. Records that carry neither, as a TLS 1.3 session ticket a server sends after the greeting, are taken in on the way.
    pub fn is_ready(&mut self) -> io::Result<bool> {
        match self {
            Stream::Plain(wire) => wire.is_readable(),
            Stream::Secure(conn) => {
                let StreamOwned { conn, sock } = conn.as_mut();
                while conn.wants_read() && sock.is_readable()? {
                    if conn.read_tls(sock)? == 0 {
                        return Ok(true);
                    }
                    conn.process_new_packets().map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
                }
                Ok(!conn.wants_read())
            }
        }
    }

    pub(super) fn to_log_text(&self) -> String {
        match self {
            Stream::Plain(_) => String::from("no TLS"),
            Stream::Secure(conn) => {
                let version = conn.conn.protocol_version().map(|version| format!("{version:?}"));
                to_text(version, conn.conn.handshake_kind() == Some(HandshakeKind::Resumed))
            }
        }
    }

    /// Sends close_notify and ends the connection.
    pub fn close(self) {
        match self {
            Stream::Plain(wire) => drop(wire),
            Stream::Secure(conn) => {
                let mut conn = conn;
                conn.conn.send_close_notify();
                let _ = conn.conn.complete_io(&mut conn.sock);
            }
        }
    }
}

impl Read for Stream {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        match self {
            Stream::Plain(wire) => wire.read(buffer),
            Stream::Secure(conn) => conn.read(buffer),
        }
    }
}

impl Write for Stream {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        match self {
            Stream::Plain(wire) => wire.write(buffer),
            Stream::Secure(conn) => conn.write(buffer),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Stream::Plain(wire) => wire.flush(),
            Stream::Secure(conn) => conn.flush(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::dial::wait;
    use crate::net::served::{CERTIFICATE, serve};
    use crate::wifi::radio::tests::up;
    use r1_funcore::codec::http;
    use r1_funcore::net::race::TIMEOUT;
    use std::net::Ipv4Addr;

    // Waits as a loop that waits on more than the stream would: until its socket is readable.
    fn await_readable(stream: &Stream) {
        let mut socket = vec![libc::pollfd { fd: stream.fd(), events: libc::POLLIN, revents: 0 }];
        assert!(
            wait(&mut socket, &up(), Some(Instant::now() + TIMEOUT)).unwrap(),
            "whoever waits on its socket is woken"
        );
    }

    #[test]
    fn pending_read_ready() {
        let (sender, receiver) = std::sync::mpsc::channel::<()>();
        let (target, server) = serve("/", move |mut connection| {
            receiver.recv().unwrap();
            connection.write_all(b"more").unwrap();
            receiver.recv().unwrap();
        });
        let down = up();
        let wire = dial::connect(&[SocketAddr::from((Ipv4Addr::LOCALHOST, target.port))], &down).unwrap();
        let mut stream = Stream::handshake(wire, session(&target.host, Purpose::Http).unwrap()).unwrap();
        await_readable(&stream);
        assert!(
            !stream.is_ready().unwrap(),
            "the server's session tickets came after the greeting, and nothing more: a read would wait"
        );
        sender.send(()).unwrap();
        await_readable(&stream);
        let mut buffer = [0u8; 8];
        assert!(stream.is_ready().unwrap() && stream.read(&mut buffer).unwrap() == 4 && !stream.is_ready().unwrap());
        assert!(stream.to_log_text().starts_with("TLSv1_3, "), "{}", stream.to_log_text());
        down.raise();
        assert_eq!(
            stream.read(&mut buffer).map_err(|e| e.kind()),
            Err(io::ErrorKind::NetworkDown),
            "without the network no wait is begun"
        );
        sender.send(()).unwrap();
        server.join().unwrap();
    }

    #[test]
    fn pinned_certificate_alone() {
        let pin = crate::crypto::sha256(CERTIFICATE);
        let (target, server) = serve("/", |mut connection| connection.write_all(b"home").unwrap());
        let (down, addresses) = (up(), [SocketAddr::from((Ipv4Addr::LOCALHOST, target.port))]);
        let (mut stream, ..) = Stream::reach_pinned(&addresses, "192.0.2.1", &pin, Instant::now(), &down).unwrap();
        let mut buffer = [0u8; 4];
        stream.read_exact(&mut buffer).unwrap();
        assert_eq!(&buffer, b"home", "the pinned certificate is trusted whatever name it holds");
        server.join().unwrap();
        let (target, _server) = serve("/", |_| {});
        let addresses = [SocketAddr::from((Ipv4Addr::LOCALHOST, target.port))];
        let mut other = pin;
        other[0] ^= 1;
        let refused = Stream::reach_pinned(&addresses, &target.host, &other, Instant::now(), &down);
        assert!(refused.is_err(), "another certificate is not, though a public root signed it");
    }

    #[test]
    fn one_config_per_purpose() {
        for purpose in Purpose::ALL {
            assert!(Arc::ptr_eq(&config(purpose), &config(purpose)), "{purpose:?}");
        }
        assert_eq!(
            (
                config(Purpose::Names).alpn_protocols.len(),
                config(Purpose::Http).alpn_protocols.clone(),
                config(Purpose::Signal).alpn_protocols.clone()
            ),
            (0, vec![http::ALPN.to_vec()], vec![http::ALPN.to_vec()])
        );
        assert!(
            session("not a name!", Purpose::Http).is_err() && pinned_session("not a name!", &[0; PIN_BYTES]).is_err(),
            "what is no name of a server is refused before a byte is sent"
        );
    }
}
