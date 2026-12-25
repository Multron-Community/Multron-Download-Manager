use std::{
    collections::HashMap,
    io::{Error, ErrorKind},
    sync::{
        Arc, LazyLock,
        atomic::{AtomicU16, Ordering},
    },
};

use anyhow::{Context, bail};
use bencode::BencodeValue;
use buffers::ByteBuf;
use parking_lot::RwLock;
use rustls::{
    ClientConfig, DigitallySignedStruct, DistinguishedName, RootCertStore, ServerConfig,
    SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::CryptoProvider,
    pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime, pem::PemObject},
    server::danger::{ClientCertVerified, ClientCertVerifier},
};
use tokio::io::{AsyncRead, AsyncWrite};

use crate::{
    type_aliases::{BoxAsyncReadVectored, BoxAsyncWrite},
    vectored_traits::AsyncReadVectoredIntoCompat,
};

type Configs = (Arc<ClientConfig>, Arc<ServerConfig>);

struct SslTorrent {
    ca: Vec<u8>,
    name: String,
    configs: Option<Configs>,
}

#[derive(Default)]
struct Registry {
    torrents: HashMap<[u8; 20], SslTorrent>,
    credentials: HashMap<[u8; 20], (Vec<u8>, Vec<u8>)>,
}

static REGISTRY: LazyLock<RwLock<Registry>> = LazyLock::new(Default::default);
static PORT: AtomicU16 = AtomicU16::new(0);

fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::aws_lc_rs::default_provider())
}

fn hex(hash: &[u8; 20]) -> String {
    hash.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<[u8; 20]> {
    if text.len() != 40 {
        return None;
    }
    let mut out = [0u8; 20];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = u8::from_str_radix(text.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(out)
}

fn der_next<'a>(data: &mut &'a [u8]) -> Option<(u8, &'a [u8])> {
    let (&tag, rest) = data.split_first()?;
    let (&first, mut rest) = rest.split_first()?;
    let len = if first < 0x80 {
        first as usize
    } else {
        let count = (first & 0x7f) as usize;
        if count == 0 || count > 4 || rest.len() < count {
            return None;
        }
        let len = rest[..count]
            .iter()
            .fold(0usize, |n, b| (n << 8) | *b as usize);
        rest = &rest[count..];
        len
    };
    if rest.len() < len {
        return None;
    }
    let (value, after) = rest.split_at(len);
    *data = after;
    Some((tag, value))
}

fn der_children(mut data: &[u8]) -> Vec<(u8, &[u8])> {
    let mut out = Vec::new();
    while let Some(v) = der_next(&mut data) {
        out.push(v);
    }
    out
}

fn certificate_names(cert: &[u8]) -> Vec<Vec<u8>> {
    const COMMON_NAME: &[u8] = &[0x55, 0x04, 0x03];
    const ALT_NAME: &[u8] = &[0x55, 0x1d, 0x11];
    let mut names = Vec::new();
    let mut data = cert;
    let Some((0x30, outer)) = der_next(&mut data) else {
        return names;
    };
    let mut data = outer;
    let Some((0x30, tbs)) = der_next(&mut data) else {
        return names;
    };
    let fields = der_children(tbs);
    let skip = usize::from(fields.first().is_some_and(|f| f.0 == 0xa0));
    if let Some((0x30, subject)) = fields.get(skip + 4) {
        for (_, set) in der_children(subject) {
            for (_, pair) in der_children(set) {
                if let [(0x06, oid), (_, value)] = der_children(pair)[..]
                    && oid == COMMON_NAME
                {
                    names.push(value.to_vec());
                }
            }
        }
    }
    for (_, wrapped) in fields.iter().filter(|f| f.0 == 0xa3) {
        for (_, list) in der_children(wrapped) {
            for (_, extension) in der_children(list) {
                let parts = der_children(extension);
                let (Some((0x06, oid)), Some((0x04, value))) = (parts.first(), parts.last()) else {
                    continue;
                };
                if *oid != ALT_NAME {
                    continue;
                }
                for (_, all) in der_children(value) {
                    names.extend(
                        der_children(all)
                            .into_iter()
                            .filter(|n| n.0 == 0x82)
                            .map(|n| n.1.to_vec()),
                    );
                }
            }
        }
    }
    names
}

fn is_for_torrent(cert: &[u8], torrent: &str) -> bool {
    certificate_names(cert)
        .iter()
        .any(|n| n == b"*" || n == torrent.as_bytes())
}

fn wrong_torrent() -> rustls::Error {
    rustls::Error::General("the peer's certificate is for another torrent".into())
}

#[derive(Debug)]
struct SwarmMembers {
    inner: Arc<dyn ClientCertVerifier>,
    torrent: String,
}

impl ClientCertVerifier for SwarmMembers {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        self.inner.root_hint_subjects()
    }

    fn verify_client_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        now: UnixTime,
    ) -> Result<ClientCertVerified, rustls::Error> {
        let ok = self
            .inner
            .verify_client_cert(end_entity, intermediates, now)?;
        if !is_for_torrent(end_entity, &self.torrent) {
            return Err(wrong_torrent());
        }
        Ok(ok)
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.inner.supported_verify_schemes()
    }
}

#[derive(Debug)]
struct SwarmVerifier {
    torrent: String,
    roots: Arc<RootCertStore>,
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for SwarmVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let cert = webpki::EndEntityCert::try_from(end_entity)
            .map_err(|e| rustls::Error::General(format!("bad peer certificate: {e}")))?;
        cert.verify_for_usage(
            self.provider.signature_verification_algorithms.all,
            &self.roots.roots,
            intermediates,
            now,
            webpki::KeyUsage::server_auth(),
            None,
            None,
        )
        .map_err(|e| rustls::Error::General(format!("the peer is not part of this swarm: {e}")))?;
        if !is_for_torrent(end_entity, &self.torrent) {
            return Err(wrong_torrent());
        }
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

fn build(ca_pem: &[u8], torrent: &str, cert_pem: &[u8], key_pem: &[u8]) -> anyhow::Result<Configs> {
    let provider = provider();
    let ca = CertificateDer::pem_slice_iter(ca_pem)
        .next()
        .context("the torrent has no root certificate")?
        .context("the torrent's root certificate is not valid")?;
    let chain: Vec<CertificateDer<'static>> = CertificateDer::pem_slice_iter(cert_pem)
        .collect::<Result<_, _>>()
        .context("the certificate is not valid PEM")?;
    let Some(own) = chain.first() else {
        bail!("no certificate was given");
    };
    if !is_for_torrent(own, torrent) {
        bail!("this certificate is for another torrent");
    }
    let key = PrivateKeyDer::from_pem_slice(key_pem).context("the private key is not valid PEM")?;
    let mut roots = RootCertStore::empty();
    roots
        .add(ca)
        .context("the torrent's root certificate cannot be used")?;
    let roots = Arc::new(roots);
    let client = ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(SwarmVerifier {
            torrent: torrent.to_string(),
            roots: roots.clone(),
            provider: provider.clone(),
        }))
        .with_client_auth_cert(chain.clone(), key.clone_key())
        .context("the certificate and the private key do not belong together")?;
    let verifier =
        rustls::server::WebPkiClientVerifier::builder_with_provider(roots, provider.clone())
            .build()?;
    let server = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?
        .with_client_cert_verifier(Arc::new(SwarmMembers {
            inner: verifier,
            torrent: torrent.to_string(),
        }))
        .with_single_cert(chain, key)
        .context("the certificate and the private key do not belong together")?;
    Ok((Arc::new(client), Arc::new(server)))
}

pub(crate) fn read_untrusted(data: &[u8]) {
    let _ = certificate_names(data);
    let _ = is_for_torrent(data, "sample");
    let _ = ssl_parts(data);
}

fn ssl_parts(info: &[u8]) -> Option<(Vec<u8>, String)> {
    let BencodeValue::Dict(dict) = bencode::dyn_from_bytes::<ByteBuf>(info).ok()? else {
        return None;
    };
    let text = |key: &[u8]| match dict.get(&ByteBuf(key)) {
        Some(BencodeValue::Bytes(b)) => Some(b.0.to_vec()),
        _ => None,
    };
    let ca = text(b"ssl-cert").filter(|c| !c.is_empty())?;
    let name = String::from_utf8_lossy(&text(b"name").unwrap_or_default()).into_owned();
    Some((ca, name))
}

pub(crate) fn register(info_hash: [u8; 20], info: &[u8]) {
    let Some((ca, name)) = ssl_parts(info) else {
        return;
    };
    let mut registry = REGISTRY.write();
    let configs = registry
        .credentials
        .get(&info_hash)
        .and_then(|(cert, key)| {
            build(&ca, &name, cert, key)
                .inspect_err(|e| tracing::warn!("the saved certificate cannot be used: {e:#}"))
                .ok()
        });
    registry
        .torrents
        .insert(info_hash, SslTorrent { ca, name, configs });
}

pub(crate) fn unregister(info_hash: &[u8; 20]) {
    let mut registry = REGISTRY.write();
    registry.torrents.remove(info_hash);
    registry.credentials.remove(info_hash);
}

pub fn set_ssl_credentials(
    info_hash: [u8; 20],
    credentials: Option<(Vec<u8>, Vec<u8>)>,
) -> anyhow::Result<()> {
    let mut registry = REGISTRY.write();
    let Some((cert, key)) = credentials else {
        registry.credentials.remove(&info_hash);
        if let Some(t) = registry.torrents.get_mut(&info_hash) {
            t.configs = None;
        }
        return Ok(());
    };
    if let Some(t) = registry.torrents.get_mut(&info_hash) {
        t.configs = Some(build(&t.ca, &t.name, &cert, &key)?);
    }
    registry.credentials.insert(info_hash, (cert, key));
    Ok(())
}

pub fn is_ssl_torrent(info_hash: &[u8; 20]) -> bool {
    REGISTRY.read().torrents.contains_key(info_hash)
}

pub fn ssl_ready(info_hash: &[u8; 20]) -> Option<bool> {
    REGISTRY
        .read()
        .torrents
        .get(info_hash)
        .map(|t| t.configs.is_some())
}

pub(crate) fn set_port(port: u16) {
    PORT.store(port, Ordering::Relaxed);
}

pub fn expect_ssl_port(port: Option<u16>) {
    set_port(port.unwrap_or(0));
}

pub fn ssl_port() -> Option<u16> {
    Some(PORT.load(Ordering::Relaxed)).filter(|p| *p != 0)
}

pub(crate) fn announce_port(info_hash: &[u8; 20]) -> Option<u16> {
    if is_ssl_torrent(info_hash) {
        ssl_port()
    } else {
        None
    }
}

pub(crate) async fn connect(
    read: BoxAsyncReadVectored,
    write: BoxAsyncWrite,
    info_hash: &[u8; 20],
) -> std::io::Result<(BoxAsyncReadVectored, BoxAsyncWrite)> {
    let client = REGISTRY
        .read()
        .torrents
        .get(info_hash)
        .and_then(|t| t.configs.as_ref().map(|c| c.0.clone()))
        .ok_or_else(|| {
            Error::new(
                ErrorKind::PermissionDenied,
                "this SSL torrent needs a certificate before it can connect",
            )
        })?;
    let name =
        ServerName::try_from(hex(info_hash)).map_err(|e| Error::new(ErrorKind::InvalidInput, e))?;
    let tls = tokio_rustls::TlsConnector::from(client)
        .connect(name, tokio::io::join(read, write))
        .await?;
    let (r, w) = tokio::io::split(tls);
    Ok((Box::new(r.into_vectored_compat()), Box::new(w)))
}

pub(crate) async fn accept(
    stream: impl AsyncRead + AsyncWrite + Unpin + Send + 'static,
) -> anyhow::Result<([u8; 20], BoxAsyncReadVectored, BoxAsyncWrite)> {
    let start =
        tokio_rustls::LazyConfigAcceptor::new(rustls::server::Acceptor::default(), stream).await?;
    let sni = start
        .client_hello()
        .server_name()
        .context("the peer did not say which torrent it wants")?
        .to_ascii_lowercase();
    let hash = unhex(&sni).context("the peer asked for a name that is not an info hash")?;
    let server = REGISTRY
        .read()
        .torrents
        .get(&hash)
        .and_then(|t| t.configs.as_ref().map(|c| c.1.clone()))
        .context("the peer wants an SSL torrent this computer has no certificate for")?;
    let tls = start.into_stream(server).await?;
    let (r, w) = tokio::io::split(tls);
    Ok((hash, Box::new(r.into_vectored_compat()), Box::new(w)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn info_hashes_round_trip_through_the_server_name() {
        let h = [0xab; 20];
        assert_eq!(unhex(&hex(&h)), Some(h));
        assert_eq!(unhex("abc"), None);
        assert_eq!(unhex(&"zz".repeat(20)), None);
    }

    type Pair = (Vec<u8>, Vec<u8>);

    struct Certs {
        ca: Vec<u8>,
        a: Pair,
        b: Pair,
        c: Pair,
        x: Pair,
    }

    fn pem(kind: &str, der: &[u8]) -> String {
        use base64::Engine;
        let text = base64::engine::general_purpose::STANDARD.encode(der);
        let lines: Vec<&str> = text
            .as_bytes()
            .chunks(64)
            .map(|l| std::str::from_utf8(l).unwrap())
            .collect();
        format!(
            "-----BEGIN {kind}-----\n{}\n-----END {kind}-----\n",
            lines.join("\n")
        )
    }

    fn root(name: &str) -> (Vec<u8>, rcgen::Issuer<'static, rcgen::KeyPair>) {
        let mut params = rcgen::CertificateParams::default();
        params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
        params
            .distinguished_name
            .push(rcgen::DnType::CommonName, name);
        let key = rcgen::KeyPair::generate().unwrap();
        let pem = pem("CERTIFICATE", params.self_signed(&key).unwrap().der()).into_bytes();
        (pem, rcgen::Issuer::new(params, key))
    }

    fn signed(root: &rcgen::Issuer<'static, rcgen::KeyPair>, torrent: &str) -> Pair {
        let key = rcgen::KeyPair::generate().unwrap();
        let cert = rcgen::CertificateParams::new(vec![torrent.to_string()])
            .unwrap()
            .signed_by(&key, root)
            .unwrap();
        (
            pem("CERTIFICATE", cert.der()).into_bytes(),
            pem("PRIVATE KEY", &key.serialize_der()).into_bytes(),
        )
    }

    static CERTS: std::sync::LazyLock<Certs> = std::sync::LazyLock::new(|| {
        let (ca, issuer) = root("Multron test ca");
        let (_, rogue) = root("Multron test rogue");
        Certs {
            ca,
            a: signed(&issuer, "*"),
            b: signed(&issuer, "*"),
            c: signed(&issuer, "file"),
            x: signed(&rogue, "*"),
        }
    });

    fn pipe() -> (
        (BoxAsyncReadVectored, BoxAsyncWrite),
        tokio::io::DuplexStream,
    ) {
        let (a, b) = tokio::io::duplex(64 * 1024);
        let (r, w) = tokio::io::split(a);
        (
            (
                Box::new(r.into_vectored_compat()) as BoxAsyncReadVectored,
                Box::new(w) as BoxAsyncWrite,
            ),
            b,
        )
    }

    async fn talk(
        client: Arc<ClientConfig>,
        hash: [u8; 20],
    ) -> (std::io::Result<()>, anyhow::Result<()>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let ((r, w), server_side) = pipe();
        let client_side = async move {
            let tls = tokio_rustls::TlsConnector::from(client)
                .connect(
                    ServerName::try_from(hex(&hash)).unwrap(),
                    tokio::io::join(r, w),
                )
                .await?;
            let (mut r, mut w) = tokio::io::split(tls);
            w.write_all(b"ping").await?;
            w.flush().await?;
            let mut back = [0u8; 4];
            r.read_exact(&mut back).await?;
            assert_eq!(&back, b"pong");
            Ok(())
        };
        let server = async move {
            let (got, mut r, mut w) = accept(server_side).await?;
            assert_eq!(got, hash);
            let mut ping = [0u8; 4];
            r.read_exact(&mut ping).await?;
            assert_eq!(&ping, b"ping");
            w.write_all(b"pong").await?;
            w.flush().await?;
            Ok(())
        };
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            tokio::join!(client_side, server)
        })
        .await
        .expect("the TLS talk finished")
    }

    fn info(name: &str) -> Vec<u8> {
        let ca = String::from_utf8(CERTS.ca.clone()).unwrap();
        format!(
            "d6:lengthi1e4:name{}:{name}8:ssl-cert{}:{ca}e",
            name.len(),
            ca.len()
        )
        .into_bytes()
    }

    fn pair(p: &Pair) -> Option<Pair> {
        Some(p.clone())
    }

    fn client(p: &Pair) -> Arc<ClientConfig> {
        build(&CERTS.ca, "file", &p.0, &p.1).unwrap().0
    }

    #[tokio::test]
    async fn only_peers_signed_by_the_torrent_can_talk() {
        let hash = [0x5a; 20];
        register(hash, &info("file"));
        assert_eq!(ssl_ready(&hash), Some(false));
        let (_, s) = talk(client(&CERTS.b), hash).await;
        assert!(s.is_err(), "a torrent without a certificate answered");
        set_ssl_credentials(hash, pair(&CERTS.a)).unwrap();
        assert_eq!(ssl_ready(&hash), Some(true));
        let (c, s) = talk(client(&CERTS.b), hash).await;
        assert!(c.is_ok() && s.is_ok(), "{c:?} {s:?}");
        let (_, s) = talk(client(&CERTS.x), hash).await;
        assert!(s.is_err(), "a certificate from another root was accepted");
        let (_, s) = talk(client(&CERTS.b), [0x1b; 20]).await;
        assert!(s.is_err(), "an unknown torrent was accepted");
        unregister(&hash);
        assert_eq!(ssl_ready(&hash), None);
    }

    #[tokio::test]
    async fn a_certificate_only_opens_the_torrent_it_names() {
        let hash = [0x6b; 20];
        register(hash, &info("other"));
        assert!(set_ssl_credentials(hash, pair(&CERTS.c)).is_err());
        assert_eq!(ssl_ready(&hash), Some(false));
        set_ssl_credentials(hash, pair(&CERTS.a)).unwrap();
        let (_, s) = talk(client(&CERTS.c), hash).await;
        assert!(s.is_err(), "a certificate for another torrent was accepted");
        unregister(&hash);

        let hash = [0x7c; 20];
        register(hash, &info("file"));
        set_ssl_credentials(hash, pair(&CERTS.c)).unwrap();
        let (c, s) = talk(client(&CERTS.b), hash).await;
        assert!(c.is_ok() && s.is_ok(), "{c:?} {s:?}");
        let other = build(&CERTS.ca, "other", &CERTS.b.0, &CERTS.b.1).unwrap().0;
        let (c, _) = talk(other, hash).await;
        assert!(
            c.is_err(),
            "a seeder with the wrong certificate was trusted"
        );
        unregister(&hash);
    }

    #[test]
    fn credentials_saved_before_the_torrent_loads_are_used() {
        let hash = [0x3e; 20];
        set_ssl_credentials(hash, pair(&CERTS.a)).unwrap();
        assert!(!is_ssl_torrent(&hash));
        register(hash, &info("file"));
        assert_eq!(ssl_ready(&hash), Some(true));
        set_ssl_credentials(hash, None).unwrap();
        assert_eq!(ssl_ready(&hash), Some(false));
        unregister(&hash);
    }

    #[test]
    fn a_key_from_another_certificate_is_refused() {
        assert!(build(&CERTS.ca, "file", &CERTS.a.0, &CERTS.b.1).is_err());
        assert!(build(&CERTS.ca, "file", &CERTS.a.0, &CERTS.a.1).is_ok());
    }

    #[test]
    fn broken_input_is_refused_without_a_panic() {
        assert!(build(b"", "file", b"", b"").is_err());
        assert!(build(b"junk", "file", b"junk", b"junk").is_err());
        assert!(ssl_parts(b"junk").is_none());
        assert!(ssl_parts(b"d6:lengthi1e4:name4:filee").is_none());
        let der = CertificateDer::pem_slice_iter(&CERTS.c.0)
            .next()
            .unwrap()
            .unwrap();
        assert!(certificate_names(&der).contains(&b"file".to_vec()));
        for cut in 0..der.len() {
            certificate_names(&der[..cut]);
            let mut bent = der.to_vec();
            bent[cut] ^= 0xff;
            certificate_names(&bent);
        }
    }
}
