//! Device identity (self-signed ECDSA P-256 certificate) and the store of paired peers.
use crate::error::{LinkError, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub struct Identity {
    pub cert_der: Vec<u8>,
    pub key_der: Vec<u8>,
    pub fingerprint: String,
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
pub fn random_bytes<const N: usize>() -> [u8; N] {
    use ring::rand::SecureRandom;
    let mut b = [0u8; N];
    ring::rand::SystemRandom::new().fill(&mut b).expect("system RNG");
    b
}
pub fn fingerprint_of(cert_der: &[u8]) -> String {
    hex(&Sha256::digest(cert_der))
}

impl Identity {
    pub fn generate(device_name: &str) -> Result<Identity> {
        let key = rcgen::KeyPair::generate().map_err(|e| LinkError::Tls(e.to_string()))?;
        let mut params = rcgen::CertificateParams::new(vec!["ztorage.link".to_string()]).map_err(|e| LinkError::Tls(e.to_string()))?;
        params.distinguished_name.push(rcgen::DnType::CommonName, device_name);
        let cert = params.self_signed(&key).map_err(|e| LinkError::Tls(e.to_string()))?;
        let cert_der = cert.der().to_vec();
        Ok(Identity { fingerprint: fingerprint_of(&cert_der), cert_der, key_der: key.serialize_der() })
    }

    pub fn load_or_create(dir: &Path, device_name: &str) -> Result<Identity> {
        std::fs::create_dir_all(dir)?;
        let (c, k) = (dir.join("identity.cert"), dir.join("identity.key"));
        if let (Ok(cert_der), Ok(key_der)) = (std::fs::read(&c), std::fs::read(&k)) {
            return Ok(Identity { fingerprint: fingerprint_of(&cert_der), cert_der, key_der });
        }
        let id = Self::generate(device_name)?;
        std::fs::write(&c, &id.cert_der)?;
        std::fs::write(&k, &id.key_der)?;
        Ok(id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Peer {
    pub fingerprint: String,
    pub name: String,
}

pub struct TrustStore {
    path: PathBuf,
    peers: Vec<Peer>,
}

impl TrustStore {
    pub fn open(dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join("peers.json");
        let peers = match std::fs::read(&path) {
            Ok(b) => serde_json::from_slice(&b).map_err(|e| LinkError::Other(format!("peers.json: {e}")))?,
            Err(_) => vec![],
        };
        Ok(Self { path, peers })
    }
    fn save(&self) -> Result<()> {
        let tmp = self.path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(&self.peers).map_err(|e| LinkError::Other(e.to_string()))?)?;
        std::fs::rename(tmp, &self.path)?;
        Ok(())
    }
    pub fn add(&mut self, fp: &str, name: &str) -> Result<()> {
        self.peers.retain(|p| p.fingerprint != fp);
        self.peers.push(Peer { fingerprint: fp.into(), name: name.into() });
        self.save()
    }
    pub fn contains(&self, fp: &str) -> bool {
        self.peers.iter().any(|p| p.fingerprint == fp)
    }
    pub fn remove(&mut self, fp: &str) -> Result<()> {
        self.peers.retain(|p| p.fingerprint != fp);
        self.save()
    }
    pub fn list(&self) -> Vec<Peer> {
        self.peers.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tmp(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("zlink-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }
    #[test]
    fn identity_is_stable_across_reload() {
        let d = tmp("id");
        let a = Identity::load_or_create(&d, "pc").unwrap();
        let b = Identity::load_or_create(&d, "pc").unwrap();
        assert_eq!(a.fingerprint, b.fingerprint);
        assert_eq!(a.fingerprint.len(), 64);
        assert!(a.fingerprint.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')));
    }
    #[test]
    fn trust_store_persists() {
        let d = tmp("trust");
        let mut t = TrustStore::open(&d).unwrap();
        t.add("ab", "phone").unwrap();
        let mut t = TrustStore::open(&d).unwrap();
        assert!(t.contains("ab"));
        assert_eq!(t.list()[0].name, "phone");
        t.remove("ab").unwrap();
        assert!(!TrustStore::open(&d).unwrap().contains("ab"));
    }
}
