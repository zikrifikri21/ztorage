//! One-time pairing. The inviter shows a QR (or a 6-digit code); the scanner connects, pins the fingerprint from the QR and
//! proves it knows the secret with HMAC(secret, client_fp || server_fp). Binding both fingerprints defeats a relaying MITM.
//! Afterwards each side stores the other's fingerprint and every later connection is plain pinned mutual TLS.
use crate::error::{LinkError, Result};
use crate::identity::{Identity, Peer, TrustStore, hex, random_bytes};
use crate::tls::{client_config, peer_fingerprint, server_config};
use crate::transfer::connect;
use crate::wire::Frame;
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio::time::timeout;
use tokio_rustls::TlsAcceptor;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairInvite {
    pub name: String,
    pub addrs: Vec<SocketAddr>,
    pub fingerprint: String,
    pub secret: [u8; 16],
    /// (ssid, password) of a hotspot the scanner should join first. Only ever shown inside the QR.
    pub wifi: Option<(String, String)>,
}

fn code_secret(code: &str) -> [u8; 16] {
    Sha256::digest([b"ztorage-pair-code:", code.as_bytes()].concat())[..16].try_into().unwrap()
}
fn pct(s: &str) -> String {
    s.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}
fn unpct(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        if b[i] == b'%' {
            out.push(u8::from_str_radix(s.get(i + 1..i + 3)?, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}
fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len() / 2).map(|i| u8::from_str_radix(s.get(2 * i..2 * i + 2)?, 16).ok()).collect()
}

impl PairInvite {
    pub fn new(name: &str, addrs: Vec<SocketAddr>, fingerprint: &str) -> Self {
        Self { name: name.into(), addrs, fingerprint: fingerprint.into(), secret: random_bytes(), wifi: None }
    }

    pub fn to_uri(&self) -> String {
        let mut u = format!("ztorage://pair?v=1&name={}&fp={}&s={}", pct(&self.name), self.fingerprint, hex(&self.secret));
        for a in &self.addrs {
            u.push_str(&format!("&a={a}"));
        }
        if let Some((ssid, pass)) = &self.wifi {
            u.push_str(&format!("&w={}&k={}", pct(ssid), pct(pass)));
        }
        u
    }

    pub fn parse(uri: &str) -> Result<Self> {
        let bad = || LinkError::Other("not a Ztorage pairing code".into());
        let q = uri.trim().strip_prefix("ztorage://pair?").ok_or_else(bad)?;
        let (mut name, mut fp, mut secret, mut addrs, mut ssid, mut pass) = (None, None, None, vec![], None, None);
        for kv in q.split('&') {
            let (k, v) = kv.split_once('=').ok_or_else(bad)?;
            match k {
                "name" => name = unpct(v),
                "fp" => fp = (v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit())).then(|| v.to_ascii_lowercase()),
                "s" => secret = unhex(v).and_then(|b| <[u8; 16]>::try_from(b).ok()),
                "a" => addrs.push(v.parse().map_err(|_| bad())?),
                "w" => ssid = unpct(v),
                "k" => pass = unpct(v),
                _ => {}
            }
        }
        match (name, fp, secret) {
            (Some(name), Some(fingerprint), Some(secret)) if !addrs.is_empty() && addrs.len() <= 16 => {
                Ok(Self { name, addrs, fingerprint, secret, wifi: ssid.zip(pass) })
            }
            _ => Err(bad()),
        }
    }

    /// Six digits derived from the secret, shown beside the QR for devices that cannot scan.
    pub fn short_code(&self) -> String {
        let d = Sha256::digest([b"ztorage-pair-show:".as_slice(), &self.secret].concat());
        format!("{:06}", u32::from_le_bytes(d[..4].try_into().unwrap()) % 1_000_000)
    }

    /// Typed-code route: the secret is derived from the code (only 20 bits, so the inviter burns the invite on the first wrong
    /// attempt). Without a fingerprint hint the server cannot be pinned up front; the HMAC still binds both fingerprints.
    pub fn from_code(addr: SocketAddr, fingerprint_hint: Option<String>, code: &str) -> Result<Self> {
        if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
            return Err(LinkError::Other("the code is 6 digits".into()));
        }
        Ok(Self {
            name: String::new(),
            addrs: vec![addr],
            fingerprint: fingerprint_hint.unwrap_or_default(),
            secret: code_secret(code),
            wifi: None,
        })
    }

    /// True when `proof` was made with this invite's secret (QR route) or its short code (typed route).
    pub fn verify(&self, client_fp: &str, server_fp: &str, proof: &[u8; 32]) -> bool {
        [self.secret, code_secret(&self.short_code())].iter().any(|s| {
            let mut m = Hmac::<Sha256>::new_from_slice(s).unwrap();
            m.update(client_fp.as_bytes());
            m.update(server_fp.as_bytes());
            m.verify_slice(proof).is_ok()
        })
    }
}

fn make_proof(secret: &[u8; 16], client_fp: &str, server_fp: &str) -> [u8; 32] {
    let mut m = Hmac::<Sha256>::new_from_slice(secret).unwrap();
    m.update(client_fp.as_bytes());
    m.update(server_fp.as_bytes());
    m.finalize().into_bytes().into()
}

/// Scanner side without touching a trust store; returns the inviter as a `Peer` (name as announced by the inviter).
pub async fn pair_peer(invite: &PairInvite, id: &Identity, my_name: &str, my_port: u16) -> Result<(Peer, SocketAddr)> {
    let pin = (!invite.fingerprint.is_empty()).then(|| invite.fingerprint.clone());
    let cfg = client_config(id, pin);
    let mut tried: Vec<String> = Vec::new();
    for &addr in &invite.addrs {
        // an invite lists every address of the inviter; those on another network never answer, so don't wait the full 15 s
        let mut tls = match timeout(Duration::from_secs(4), connect(addr, &cfg))
            .await
            .map_err(|_| LinkError::Lost(format!("cannot reach {addr}")))
            .and_then(|r| r)
        {
            Ok(t) => t,
            Err(e) => {
                tried.push(format!("{addr}: {e}"));
                continue;
            }
        };
        let server_fp =
            tls.get_ref().1.peer_certificates().and_then(peer_fingerprint).ok_or_else(|| LinkError::Tls("no server certificate".into()))?;
        Frame::Pair { name: my_name.into(), port: my_port, proof: make_proof(&invite.secret, &id.fingerprint, &server_fp) }
            .write(&mut tls)
            .await?;
        return match timeout(Duration::from_secs(15), Frame::read(&mut tls))
            .await
            .map_err(|_| LinkError::Other("pairing timed out".into()))??
        {
            Frame::PairOk { name } => {
                Ok((Peer { fingerprint: server_fp, name: if name.is_empty() { invite.name.clone() } else { name } }, addr))
            }
            Frame::Deny { reason } => Err(LinkError::Denied(reason)),
            f => Err(LinkError::Protocol(format!("unexpected {f:?}"))),
        };
    }
    // an expired invite is refused during the TLS handshake, which reads as a cryptic alert
    if tried.iter().any(|t| t.contains("HandshakeFailure")) {
        return Err(LinkError::Other("This pairing code has expired. Open Pair a device again on the other device.".into()));
    }
    // name every address and why it failed, not just the last one
    Err(LinkError::Other(if tried.is_empty() {
        "no address to connect to".into()
    } else {
        format!("Couldn't reach the device. Tried {}", tried.join("; "))
    }))
}

pub async fn pair_with(invite: &PairInvite, id: &Identity, my_name: &str, my_port: u16, trust: &mut TrustStore) -> Result<Peer> {
    let (peer, _) = pair_peer(invite, id, my_name, my_port).await?;
    trust.add(&peer.fingerprint, &peer.name)?;
    Ok(peer)
}

/// Inviter side on its own listener: serves exactly one attempt. A wrong proof burns the invite.
pub async fn accept_pairing(
    listener: &TcpListener,
    id: &Identity,
    invite: &PairInvite,
    my_name: &str,
    trust: &mut TrustStore,
) -> Result<Peer> {
    let acceptor = TlsAcceptor::from(server_config(id, Arc::new(|_| true)));
    loop {
        let (tcp, _) = listener.accept().await?;
        let Ok(Ok(mut tls)) = timeout(Duration::from_secs(10), acceptor.accept(tcp)).await else { continue };
        let Some(client_fp) = tls.get_ref().1.peer_certificates().and_then(peer_fingerprint) else { continue };
        let Ok(Ok(Frame::Pair { name, proof, .. })) = timeout(Duration::from_secs(10), Frame::read(&mut tls)).await else { continue };
        if invite.verify(&client_fp, &id.fingerprint, &proof) {
            Frame::PairOk { name: my_name.into() }.write(&mut tls).await?;
            let _ = tls.shutdown().await;
            trust.add(&client_fp, &name)?;
            return Ok(Peer { fingerprint: client_fp, name });
        }
        let _ = Frame::Deny { reason: "pairing refused".into() }.write(&mut tls).await;
        return Err(LinkError::Denied("wrong pairing secret".into()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn invite() -> PairInvite {
        PairInvite::new("My PC", vec!["192.168.1.5:53420".parse().unwrap(), "127.0.0.1:1".parse().unwrap()], &"ab".repeat(32))
    }
    fn tmp(n: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("zlink-p-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn short_code_is_six_digits() {
        let c = invite().short_code();
        assert_eq!(c.len(), 6);
        assert!(c.bytes().all(|b| b.is_ascii_digit()));
    }
    #[test]
    fn uri_roundtrip() {
        let i = PairInvite::new("Café & PC=1", vec!["10.0.0.2:53420".parse().unwrap()], &"0f".repeat(32));
        assert_eq!(PairInvite::parse(&i.to_uri()).unwrap(), i);
        let j = PairInvite { wifi: Some(("DIRECT-x & y".into(), "p@ss=w&rd".into())), ..i };
        assert_eq!(PairInvite::parse(&j.to_uri()).unwrap(), j); // hotspot credentials survive the QR text
    }
    #[test]
    fn parse_rejects_garbage() {
        for g in [
            "",
            "hello",
            "http://pair",
            "ztorage://pair?",
            "ztorage://pair?name=x&fp=zz&s=00&a=1.2.3.4:5",
            "ztorage://pair?name=x&fp=ab&s=00",
        ] {
            assert!(PairInvite::parse(g).is_err(), "{g}");
        }
    }

    async fn setup(n: &str) -> (Identity, Identity, TcpListener, PairInvite) {
        let (a, b) = (Identity::generate("a").unwrap(), Identity::generate("b").unwrap());
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let _ = n;
        let inv = PairInvite::new("A", vec![l.local_addr().unwrap()], &a.fingerprint);
        (a, b, l, inv)
    }

    #[tokio::test]
    async fn pairing_stores_both_sides() {
        let (a, b, l, inv) = setup("ok").await;
        let (mut ta, mut tb) = (TrustStore::open(&tmp("a1")).unwrap(), TrustStore::open(&tmp("b1")).unwrap());
        let inv2 = inv.clone();
        let srv = tokio::spawn(async move {
            let p = accept_pairing(&l, &a, &inv2, "A", &mut ta).await.unwrap();
            (p, ta)
        });
        let p = pair_with(&inv, &b, "B", 1, &mut tb).await.unwrap();
        let (q, ta) = srv.await.unwrap();
        assert_eq!(p.name, "A");
        assert!(tb.contains(&p.fingerprint));
        assert_eq!(q.name, "B");
        assert!(ta.contains(&q.fingerprint));
    }

    #[tokio::test]
    async fn typed_code_pairs_without_fingerprint() {
        let (a, b, l, inv) = setup("code").await;
        let mut ta = TrustStore::open(&tmp("a3")).unwrap();
        let mut tb = TrustStore::open(&tmp("b3")).unwrap();
        let from_code = PairInvite::from_code(l.local_addr().unwrap(), None, &inv.short_code()).unwrap();
        let srv = tokio::spawn(async move { accept_pairing(&l, &a, &inv, "A", &mut ta).await.is_ok() });
        pair_with(&from_code, &b, "B", 1, &mut tb).await.unwrap();
        assert!(srv.await.unwrap());
    }

    #[tokio::test]
    async fn wrong_secret_is_rejected_and_not_trusted() {
        let (a, b, l, inv) = setup("bad").await;
        let (mut ta, mut tb) = (TrustStore::open(&tmp("a2")).unwrap(), TrustStore::open(&tmp("b2")).unwrap());
        let mut forged = inv.clone();
        forged.secret = [7; 16];
        let srv = tokio::spawn(async move {
            let r = accept_pairing(&l, &a, &inv, "A", &mut ta).await;
            (r.is_err(), ta.list().len())
        });
        assert!(pair_with(&forged, &b, "B", 1, &mut tb).await.is_err());
        assert_eq!(srv.await.unwrap(), (true, 0));
        assert!(tb.list().is_empty());
    }

    #[tokio::test]
    async fn reused_secret_is_rejected() {
        let (a, b, l, inv) = setup("reuse").await;
        let (mut ta, mut tb) = (TrustStore::open(&tmp("a4")).unwrap(), TrustStore::open(&tmp("b4")).unwrap());
        let inv2 = inv.clone();
        let addr = l.local_addr().unwrap();
        let srv = tokio::spawn(async move {
            accept_pairing(&l, &a, &inv2, "A", &mut ta).await.unwrap();
        });
        pair_with(&inv, &b, "B", 1, &mut tb).await.unwrap();
        srv.await.unwrap();
        // the listener is gone and the invite was single-use: a second device cannot reuse it
        let c = Identity::generate("c").unwrap();
        let mut tc = TrustStore::open(&tmp("c4")).unwrap();
        assert!(pair_with(&PairInvite { addrs: vec![addr], ..inv }, &c, "C", 1, &mut tc).await.is_err());
        assert!(tc.list().is_empty());
    }
}
