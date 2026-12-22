#![allow(deprecated)] // rustls marks the ring provider as lacking post-quantum kex; we only need classical TLS 1.3
//! TLS 1.3 mutual authentication where trust = pinned SHA-256 certificate fingerprint (no CA).
use crate::identity::{Identity, fingerprint_of};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, WebPkiSupportedAlgorithms, ring as ring_provider, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::{ClientConfig, DigitallySignedStruct, DistinguishedName, Error, ServerConfig, SignatureScheme};
use std::sync::Arc;

fn provider() -> Arc<CryptoProvider> {
    Arc::new(ring_provider::default_provider())
}

fn algs() -> WebPkiSupportedAlgorithms {
    ring_provider::default_provider().signature_verification_algorithms
}

fn key(id: &Identity) -> PrivateKeyDer<'static> {
    PrivateKeyDer::try_from(id.key_der.clone()).expect("identity key is valid PKCS#8")
}

pub fn peer_fingerprint(certs: &[CertificateDer]) -> Option<String> {
    certs.first().map(|c| fingerprint_of(c))
}

type Trust = Arc<dyn Fn(&str) -> bool + Send + Sync>;

#[derive(Debug)]
struct PinClient {
    expect: Option<String>,
}
impl ServerCertVerifier for PinClient {
    fn verify_server_cert(
        &self,
        end: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        match &self.expect {
            Some(fp) if *fp != fingerprint_of(end) => Err(Error::General("device identity changed".into())),
            _ => Ok(ServerCertVerified::assertion()),
        }
    }
    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Err(Error::General("TLS 1.2 is not allowed".into()))
    }
    fn verify_tls13_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        d: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(m, c, d, &algs())
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        algs().supported_schemes()
    }
}

struct TrustServer {
    trust: Trust,
}
impl std::fmt::Debug for TrustServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TrustServer")
    }
}
impl ClientCertVerifier for TrustServer {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }
    fn verify_client_cert(&self, end: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: UnixTime) -> Result<ClientCertVerified, Error> {
        if (self.trust)(&fingerprint_of(end)) { Ok(ClientCertVerified::assertion()) } else { Err(Error::General("unknown device".into())) }
    }
    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Err(Error::General("TLS 1.2 is not allowed".into()))
    }
    fn verify_tls13_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        d: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(m, c, d, &algs())
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        algs().supported_schemes()
    }
}

pub fn server_config(id: &Identity, trust: Trust) -> Arc<ServerConfig> {
    let cfg = ServerConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .expect("tls13")
        .with_client_cert_verifier(Arc::new(TrustServer { trust }))
        .with_single_cert(vec![CertificateDer::from(id.cert_der.clone())], key(id))
        .expect("identity cert");
    Arc::new(cfg)
}

/// `expect = None` accepts any server: only for the pairing handshake, where the secret proves identity afterwards.
pub fn client_config(id: &Identity, expect: Option<String>) -> Arc<ClientConfig> {
    let cfg = ClientConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .expect("tls13")
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(PinClient { expect }))
        .with_client_auth_cert(vec![CertificateDer::from(id.cert_der.clone())], key(id))
        .expect("identity cert");
    Arc::new(cfg)
}

pub fn server_name() -> ServerName<'static> {
    ServerName::try_from("ztorage.link").unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio_rustls::{TlsAcceptor, TlsConnector};

    async fn run(server_trust: Trust, expect: Option<String>, server: &Identity, client: &Identity) -> Result<Vec<u8>, String> {
        let (a, b) = tokio::io::duplex(64 * 1024);
        let acc = TlsAcceptor::from(server_config(server, server_trust));
        let con = TlsConnector::from(client_config(client, expect));
        let s = tokio::spawn(async move {
            let mut t = acc.accept(a).await.map_err(|e| e.to_string())?;
            let mut buf = [0u8; 5];
            t.read_exact(&mut buf).await.map_err(|e| e.to_string())?;
            t.write_all(&buf).await.map_err(|e| e.to_string())?;
            t.flush().await.map_err(|e| e.to_string())?;
            Ok::<_, String>(())
        });
        let c = async {
            let mut t = con.connect(server_name(), b).await.map_err(|e| e.to_string())?;
            t.write_all(b"hello").await.map_err(|e| e.to_string())?;
            let mut buf = vec![0u8; 5];
            t.read_exact(&mut buf).await.map_err(|e| e.to_string())?;
            Ok::<_, String>(buf)
        }
        .await;
        let s = s.await.unwrap();
        match (c, s) {
            (Ok(b), Ok(())) => Ok(b),
            (Err(e), _) | (_, Err(e)) => Err(e),
        }
    }

    #[tokio::test]
    async fn paired_peers_connect() {
        let (s, c) = (Identity::generate("s").unwrap(), Identity::generate("c").unwrap());
        let cfp = c.fingerprint.clone();
        let out = run(Arc::new(move |fp| fp == cfp), Some(s.fingerprint.clone()), &s, &c).await.unwrap();
        assert_eq!(out, b"hello");
    }

    #[tokio::test]
    async fn unknown_client_is_refused() {
        let (s, c) = (Identity::generate("s").unwrap(), Identity::generate("c").unwrap());
        assert!(run(Arc::new(|_| false), Some(s.fingerprint.clone()), &s, &c).await.is_err());
    }

    #[tokio::test]
    async fn wrong_pinned_server_is_refused() {
        let (s, c, other) = (Identity::generate("s").unwrap(), Identity::generate("c").unwrap(), Identity::generate("o").unwrap());
        let e = run(Arc::new(|_| true), Some(other.fingerprint), &s, &c).await.unwrap_err();
        assert!(e.contains("device identity changed"), "{e}");
    }
}
