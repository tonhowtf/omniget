use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use omniget_core::core::peer::identity::Identity;
use omniget_core::core::peer::tls::{is_private_ip, pin_of_cert};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::{DigitallySignedStruct, DistinguishedName, SignatureScheme};
use serde::de::DeserializeOwned;
use serde::Serialize;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadHalf, WriteHalf};
use tokio::net::TcpStream;

use crate::error::{LinkError, Result};
use crate::lobby::Seat;
use crate::proto::{Card, Hello, ALPN, JSON, MAX_BLOB, MAX_JSON, PROTOCOL};

pub const HANDSHAKE: Duration = Duration::from_secs(10);
const SEND_BUFFER: usize = 512 * 1024;

pub trait Stream: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Stream for T {}

type BoxStream = Box<dyn Stream>;

pub type Allows = Arc<dyn Fn(&str) -> bool + Send + Sync>;

enum Wants {
    Anyone,
    This(String),
    Allowed(Allows),
}

struct Keys {
    wants: Wants,
    provider: Arc<CryptoProvider>,
}

impl std::fmt::Debug for Keys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Keys")
    }
}

impl Keys {
    fn check(&self, cert: &CertificateDer<'_>) -> std::result::Result<(), rustls::Error> {
        let pin = pin_of_cert(cert)
            .ok_or_else(|| rustls::Error::General("the device certificate is invalid".into()))?;
        let welcome = match &self.wants {
            Wants::Anyone => true,
            Wants::This(expected) => *expected == pin,
            Wants::Allowed(allows) => allows(&pin),
        };
        welcome
            .then_some(())
            .ok_or(rustls::Error::InvalidCertificate(
                rustls::CertificateError::ApplicationVerificationFailure,
            ))
    }

    fn signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }
}

fn old_tls() -> rustls::Error {
    rustls::Error::General("only TLS 1.3 is accepted".into())
}

impl ServerCertVerifier for Keys {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        self.check(end_entity)?;
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        Err(old_tls())
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        self.signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ED25519]
    }
}

impl ClientCertVerifier for Keys {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: UnixTime,
    ) -> std::result::Result<ClientCertVerified, rustls::Error> {
        self.check(end_entity)?;
        Ok(ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        Err(old_tls())
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        self.signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ED25519]
    }
}

pub struct Tls {
    pub identity: Identity,
    provider: Arc<CryptoProvider>,
    server: tokio_rustls::TlsAcceptor,
}

impl Tls {
    pub fn new(identity: Identity) -> Result<Self> {
        Self::with(identity, Wants::Anyone)
    }

    pub fn only_for(identity: Identity, allows: Allows) -> Result<Self> {
        Self::with(identity, Wants::Allowed(allows))
    }

    fn with(identity: Identity, wants: Wants) -> Result<Self> {
        let provider = Arc::clone(omniget_core::core::tls_config::client().crypto_provider());
        let mut server = rustls::ServerConfig::builder_with_provider(Arc::clone(&provider))
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(|e| LinkError::Io(e.to_string()))?
            .with_client_cert_verifier(Arc::new(Keys {
                wants,
                provider: Arc::clone(&provider),
            }))
            .with_single_cert(chain(&identity), key(&identity))
            .map_err(|e| LinkError::Io(e.to_string()))?;
        server.alpn_protocols = vec![ALPN.to_vec()];
        server.send_tls13_tickets = 0;
        Ok(Self {
            identity,
            provider,
            server: tokio_rustls::TlsAcceptor::from(Arc::new(server)),
        })
    }

    fn connector(&self, expected: Option<&str>) -> Result<tokio_rustls::TlsConnector> {
        let mut client = rustls::ClientConfig::builder_with_provider(Arc::clone(&self.provider))
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(|e| LinkError::Io(e.to_string()))?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(Keys {
                wants: expected.map_or(Wants::Anyone, |pin| Wants::This(pin.into())),
                provider: Arc::clone(&self.provider),
            }))
            .with_client_auth_cert(chain(&self.identity), key(&self.identity))
            .map_err(|e| LinkError::Io(e.to_string()))?;
        client.alpn_protocols = vec![ALPN.to_vec()];
        client.resumption = rustls::client::Resumption::disabled();
        Ok(tokio_rustls::TlsConnector::from(Arc::new(client)))
    }

    pub async fn accept(&self, stream: TcpStream) -> Result<(BoxStream, String)> {
        tune(&stream);
        let tls = timed(self.server.accept(stream)).await?;
        let pin = peer_pin(tls.get_ref().1.peer_certificates())?;
        check_alpn(tls.get_ref().1.alpn_protocol())?;
        Ok((Box::new(tls), pin))
    }

    pub async fn connect(
        &self,
        stream: TcpStream,
        expected: Option<&str>,
    ) -> Result<(BoxStream, String)> {
        tune(&stream);
        let name = ServerName::try_from("localhost").map_err(|e| LinkError::Io(e.to_string()))?;
        let tls = timed(self.connector(expected)?.connect(name, stream)).await?;
        let pin = peer_pin(tls.get_ref().1.peer_certificates())?;
        check_alpn(tls.get_ref().1.alpn_protocol())?;
        Ok((Box::new(tls), pin))
    }
}

fn chain(identity: &Identity) -> Vec<CertificateDer<'static>> {
    vec![CertificateDer::from(identity.cert_der.clone())]
}

fn key(identity: &Identity) -> PrivateKeyDer<'static> {
    PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(identity.key_pkcs8.clone()))
}

fn tune(stream: &TcpStream) {
    let _ = stream.set_nodelay(true);
    let socket = socket2::SockRef::from(stream);
    let _ = socket.set_send_buffer_size(SEND_BUFFER);
    let _ = socket.set_tcp_keepalive(
        &socket2::TcpKeepalive::new()
            .with_time(Duration::from_secs(10))
            .with_interval(Duration::from_secs(5)),
    );
}

fn check_alpn(alpn: Option<&[u8]>) -> Result<()> {
    (alpn == Some(ALPN)).then_some(()).ok_or(LinkError::Version)
}

fn peer_pin(certs: Option<&[CertificateDer<'_>]>) -> Result<String> {
    certs
        .and_then(<[_]>::first)
        .and_then(|cert| pin_of_cert(cert))
        .ok_or_else(|| LinkError::Protocol("the other computer sent no identity".into()))
}

async fn timed<T>(handshake: impl std::future::Future<Output = std::io::Result<T>>) -> Result<T> {
    match tokio::time::timeout(HANDSHAKE, handshake).await {
        Err(_) => Err(LinkError::Timeout(
            "the secure connection took too long".into(),
        )),
        Ok(Ok(v)) => Ok(v),
        Ok(Err(e)) => Err(tls_error(&e)),
    }
}

fn tls_error(error: &std::io::Error) -> LinkError {
    use rustls::{AlertDescription, CertificateError, Error};
    match error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<Error>())
    {
        Some(Error::InvalidCertificate(CertificateError::ApplicationVerificationFailure)) => {
            LinkError::WrongDevice
        }
        Some(Error::NoApplicationProtocol)
        | Some(Error::AlertReceived(AlertDescription::NoApplicationProtocol)) => LinkError::Version,
        Some(other) => LinkError::Protocol(other.to_string()),
        None => LinkError::Unreachable(error.to_string()),
    }
}

const HEAD: usize = 5;
const READ_STEP: usize = 64 * 1024;
const BEFORE_TRUST: usize = 64 * 1024;

// WHY: callers wait for a frame together with timers, so a wait that is dropped halfway must keep what already arrived.
pub struct FrameReader {
    inner: ReadHalf<BoxStream>,
    head: [u8; HEAD],
    head_len: usize,
    body: Vec<u8>,
    trusted: bool,
    arrived: u64,
}

pub struct FrameWriter {
    inner: WriteHalf<BoxStream>,
}

impl FrameReader {
    fn new(inner: ReadHalf<BoxStream>) -> Self {
        Self {
            inner,
            head: [0; HEAD],
            head_len: 0,
            body: Vec::new(),
            trusted: false,
            arrived: 0,
        }
    }

    pub fn arrived(&self) -> u64 {
        self.arrived
    }

    pub fn trust(&mut self) {
        self.trusted = true;
    }

    pub async fn frame(&mut self) -> Result<(u8, Vec<u8>)> {
        while self.head_len < HEAD {
            match self.inner.read(&mut self.head[self.head_len..]).await? {
                0 => return Err(LinkError::Closed),
                got => {
                    self.head_len += got;
                    self.arrived += got as u64;
                }
            }
        }
        let [a, b, c, d, kind] = self.head;
        let len = u32::from_be_bytes([a, b, c, d]) as usize;
        let limit = match kind {
            _ if !self.trusted => BEFORE_TRUST,
            JSON => MAX_JSON,
            _ => MAX_BLOB,
        };
        if len > limit {
            return Err(LinkError::Protocol(format!("frame of {len} bytes refused")));
        }
        while self.body.len() < len {
            let missing = len - self.body.len();
            self.body.reserve(missing.min(READ_STEP));
            let mut rest = (&mut self.inner).take(missing as u64);
            match rest.read_buf(&mut self.body).await? {
                0 => return Err(LinkError::Closed),
                got => self.arrived += got as u64,
            }
        }
        self.head_len = 0;
        Ok((kind, std::mem::take(&mut self.body)))
    }

    pub async fn json<T: DeserializeOwned>(&mut self) -> Result<T> {
        match self.frame().await? {
            (JSON, payload) => Ok(serde_json::from_slice(&payload)?),
            (kind, _) => Err(LinkError::Protocol(format!("unexpected frame type {kind}"))),
        }
    }

    pub async fn json_within<T: DeserializeOwned>(&mut self, wait: Duration) -> Result<T> {
        tokio::time::timeout(wait, self.json())
            .await
            .map_err(|_| LinkError::Timeout("the other computer did not answer".into()))?
    }
}

impl FrameWriter {
    pub async fn frame(&mut self, kind: u8, parts: &[&[u8]]) -> Result<()> {
        let len: usize = parts.iter().map(|p| p.len()).sum();
        let limit = if kind == JSON { MAX_JSON } else { MAX_BLOB };
        if len > limit {
            return Err(LinkError::Protocol(format!("frame of {len} bytes refused")));
        }
        let mut head = [0u8; HEAD];
        head[..4].copy_from_slice(&(len as u32).to_be_bytes());
        head[4] = kind;
        self.inner.write_all(&head).await?;
        for part in parts {
            self.inner.write_all(part).await?;
        }
        self.inner.flush().await?;
        Ok(())
    }

    pub async fn json<T: Serialize>(&mut self, value: &T) -> Result<()> {
        self.frame(JSON, &[&serde_json::to_vec(value)?]).await
    }

    pub async fn close(&mut self) {
        let _ = tokio::time::timeout(Duration::from_secs(2), self.inner.shutdown()).await;
    }
}

pub type Frames = (FrameReader, FrameWriter);

pub fn trusted(stream: impl Stream + 'static) -> Frames {
    let (r, w) = tokio::io::split(Box::new(stream) as BoxStream);
    let mut reader = FrameReader::new(r);
    reader.trust();
    (reader, FrameWriter { inner: w })
}

pub fn memory_pair() -> (Frames, Frames) {
    let (a, b) = tokio::io::duplex(SEND_BUFFER);
    (trusted(a), trusted(b))
}

pub struct Conn {
    pub pin: String,
    pub card: Card,
    pub addr: SocketAddr,
    pub answer: Option<String>,
    pub seat: Option<Seat>,
    pub reader: FrameReader,
    pub writer: FrameWriter,
}

impl Conn {
    pub fn welcome(&mut self) {
        self.reader.trust();
        self.seat = None;
    }

    pub async fn dial(
        tls: &Tls,
        me: &Card,
        addr: SocketAddr,
        expected: Option<&str>,
        answer: Option<String>,
        wait: Duration,
    ) -> Result<Self> {
        if !is_private_ip(addr.ip()) {
            return Err(LinkError::NotPrivate(addr.ip().to_string()));
        }
        let tcp = tokio::time::timeout(wait, TcpStream::connect(addr))
            .await
            .map_err(|_| LinkError::Unreachable(format!("{addr} did not answer")))?
            .map_err(|e| LinkError::Unreachable(format!("{addr}: {e}")))?;
        let (stream, pin) = tls.connect(tcp, expected).await?;
        Self::greet(stream, pin, me, addr, answer, true).await
    }

    pub async fn accept(tls: &Tls, me: &Card, tcp: TcpStream, addr: SocketAddr) -> Result<Self> {
        let (stream, pin) = tls.accept(tcp).await?;
        Self::greet(stream, pin, me, addr, None, false).await
    }

    async fn greet(
        stream: BoxStream,
        pin: String,
        me: &Card,
        addr: SocketAddr,
        answer: Option<String>,
        first: bool,
    ) -> Result<Self> {
        let (r, w) = tokio::io::split(stream);
        let mut reader = FrameReader::new(r);
        let mut writer = FrameWriter { inner: w };
        let mine = Hello {
            protocol: PROTOCOL,
            card: me.clone(),
            answer,
        };
        let theirs: Hello = if first {
            writer.json(&mine).await?;
            reader.json_within(HANDSHAKE).await?
        } else {
            let hello = reader.json_within(HANDSHAKE).await?;
            writer.json(&mine).await?;
            hello
        };
        if theirs.protocol != PROTOCOL {
            return Err(LinkError::Version);
        }
        let mut card = theirs.card.tidy();
        card.pin.clone_from(&pin);
        Ok(Self {
            pin,
            card,
            addr,
            answer: theirs.answer,
            seat: None,
            reader,
            writer,
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use tokio::net::TcpListener;

    pub(crate) fn card(identity: &Identity, name: &str) -> Card {
        Card {
            pin: identity.pin.clone(),
            name: name.into(),
            os: std::env::consts::OS.into(),
            arch: std::env::consts::ARCH.into(),
            version: "1.0.5".into(),
            port: 0,
        }
    }

    pub(crate) fn device(name: &str) -> (Arc<Tls>, Card) {
        let identity = Identity::generate().unwrap().1;
        let card = card(&identity, name);
        (Arc::new(Tls::new(identity).unwrap()), card)
    }

    async fn pair(expected: Option<String>) -> (Result<Conn>, Result<Conn>, String, String) {
        let (a, card_a) = device("a");
        let (b, card_b) = device("b");
        let (pin_a, pin_b) = (card_a.pin.clone(), card_b.pin.clone());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (tcp, from) = listener.accept().await.unwrap();
            Conn::accept(&b, &card_b, tcp, from).await
        });
        let expected = expected.map(|e| if e == "right" { pin_b.clone() } else { e });
        let client = Conn::dial(
            &a,
            &card_a,
            addr,
            expected.as_deref(),
            Some("n1".into()),
            Duration::from_secs(3),
        )
        .await;
        (client, server.await.unwrap(), pin_a, pin_b)
    }

    pub(crate) async fn linked() -> (Conn, Conn) {
        let (client, server, ..) = pair(None).await;
        let (mut client, mut server) = (client.unwrap(), server.unwrap());
        client.welcome();
        server.welcome();
        (client, server)
    }

    #[tokio::test]
    async fn a_stranger_cannot_send_large_frames() {
        let (client, server, ..) = pair(None).await;
        let (mut client, mut server) = (client.unwrap(), server.unwrap());
        let large = vec![7u8; BEFORE_TRUST + 1];
        let sending = tokio::spawn(async move {
            let _ = client.writer.frame(3, &[&large]).await;
            client
        });
        let refused = server.reader.frame().await;
        assert!(matches!(refused, Err(LinkError::Protocol(_))));
        drop(server);
        let _ = sending.await;

        let (client, server, ..) = pair(None).await;
        let (mut client, mut server) = (client.unwrap(), server.unwrap());
        server.welcome();
        let large = vec![7u8; BEFORE_TRUST + 1];
        let sending = tokio::spawn(async move { client.writer.frame(3, &[&large]).await });
        assert_eq!(server.reader.frame().await.unwrap().1.len(), 65_537);
        sending.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn both_sides_learn_the_real_key_of_the_other() {
        let (client, server, pin_a, pin_b) = pair(Some("right".into())).await;
        let (mut client, mut server) = (client.unwrap(), server.unwrap());
        assert_eq!(client.pin, pin_b);
        assert_eq!(server.pin, pin_a);
        assert_eq!(server.answer.as_deref(), Some("n1"));
        client.writer.frame(1, &[b"ab", b"cd"]).await.unwrap();
        assert_eq!(server.reader.frame().await.unwrap(), (1, b"abcd".to_vec()));
    }

    #[tokio::test]
    async fn another_computer_at_a_known_address_is_refused() {
        let (other, _) = device("other");
        let (client, server, ..) = pair(Some(other.identity.pin.clone())).await;
        assert!(matches!(client, Err(LinkError::WrongDevice)));
        assert!(server.is_err());
    }

    #[tokio::test]
    async fn a_peer_cannot_claim_the_pin_of_someone_else() {
        let (a, mut card_a) = device("a");
        let (b, card_b) = device("b");
        let real = card_a.pin.clone();
        card_a.pin = "somebody-else".into();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (tcp, from) = listener.accept().await.unwrap();
            Conn::accept(&b, &card_b, tcp, from).await.unwrap()
        });
        let _client = Conn::dial(&a, &card_a, addr, None, None, Duration::from_secs(3))
            .await
            .unwrap();
        let server = server.await.unwrap();
        assert_eq!(server.pin, real);
        assert_eq!(server.card.pin, real);
    }

    #[tokio::test]
    async fn a_reader_interrupted_halfway_loses_nothing() {
        let (mut near, mut far) = memory_pair();
        let body: Vec<u8> = (0..200u8).collect();
        let mut bytes = (body.len() as u32).to_be_bytes().to_vec();
        bytes.push(7);
        bytes.extend_from_slice(&body);
        for byte in bytes {
            let early = tokio::time::timeout(Duration::from_millis(1), far.0.frame()).await;
            assert!(early.is_err(), "the frame is not whole yet");
            near.1.inner.write_all(&[byte]).await.unwrap();
        }
        near.1.frame(8, &[b"next"]).await.unwrap();
        assert_eq!(far.0.frame().await.unwrap(), (7, body));
        assert_eq!(far.0.frame().await.unwrap(), (8, b"next".to_vec()));
    }

    #[tokio::test]
    async fn huge_frames_are_refused_before_memory_is_reserved() {
        let (client, server, ..) = pair(None).await;
        let (mut client, mut server) = (client.unwrap(), server.unwrap());
        let mut head = vec![0xFF, 0xFF, 0xFF, 0xFF, 1];
        head.extend_from_slice(b"x");
        client.writer.inner.write_all(&head).await.unwrap();
        client.writer.inner.flush().await.unwrap();
        assert!(matches!(
            server.reader.frame().await,
            Err(LinkError::Protocol(_))
        ));
    }

    #[tokio::test]
    async fn public_addresses_are_never_dialed() {
        let (a, card_a) = device("a");
        let out = Conn::dial(
            &a,
            &card_a,
            "8.8.8.8:47742".parse().unwrap(),
            None,
            None,
            Duration::from_millis(50),
        )
        .await;
        assert!(matches!(out, Err(LinkError::NotPrivate(_))));
    }

    #[tokio::test]
    async fn a_client_without_a_device_key_is_refused() {
        let (b, card_b) = device("b");
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (tcp, from) = listener.accept().await.unwrap();
            Conn::accept(&b, &card_b, tcp, from).await.is_err()
        });
        let config = omniget_core::core::tls_config::client()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(Keys {
                wants: Wants::Anyone,
                provider: Arc::clone(omniget_core::core::tls_config::client().crypto_provider()),
            }))
            .with_no_client_auth();
        let tcp = TcpStream::connect(addr).await.unwrap();
        let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
        if let Ok(mut tls) = connector
            .connect(ServerName::try_from("localhost").unwrap(), tcp)
            .await
        {
            let _ = tls.write_all(b"hello").await;
        }
        assert!(server.await.unwrap());
    }
}
