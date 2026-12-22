//! `LinkNode`: the one object apps use. Owns identity, trust store, listener, discovery and a private tokio runtime, so
//! the API is plain blocking/non-blocking calls usable from egui (no runtime) and from Kotlin through UniFFI.
use crate::discovery::Discovery;
use crate::error::Result;
use crate::identity::{Identity, Peer, TrustStore};
use crate::pairing::{PairInvite, pair_peer};
use crate::tls::{client_config, server_config};
use crate::transfer::{Decide, Event, Hooks, PairHandler, Sender, Server, send_with};
use futures::FutureExt;
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

pub const DEFAULT_PORT: u16 = 53420;
const STREAMS: usize = 4;
const INVITE_TTL: Duration = Duration::from_secs(600);
const CONSENT_TTL: Duration = Duration::from_secs(120);

#[derive(Clone)]
pub struct TransferHandle {
    pub id: u64,
    cancel: CancellationToken,
}

struct Inner {
    id: Identity,
    name: String,
    port: u16,
    trust: Mutex<TrustStore>,
    dest: Arc<Mutex<PathBuf>>,
    ev: Sender,
    subs: Mutex<Vec<Sender>>,
    offers: Mutex<HashMap<u64, oneshot::Sender<bool>>>,
    invites: Mutex<Vec<(PairInvite, Instant)>>,
    addrs: Mutex<HashMap<String, Vec<SocketAddr>>>,
    next: AtomicU64,
}

pub struct LinkNode {
    rt: Option<tokio::runtime::Runtime>,
    inner: Arc<Inner>,
    discovery: Option<Discovery>,
}

/// Primary outbound IPv4 (UDP connect sends nothing, it only asks the OS which interface routes out).
// ponytail: one interface only; enumerate all interfaces if multi-homed hosts matter.
fn local_ip() -> Option<IpAddr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_unspecified() && !ip.is_loopback()).then_some(ip)
}

impl LinkNode {
    pub fn start(dir: PathBuf, device_name: String, download_dir: PathBuf) -> Result<LinkNode> {
        std::fs::create_dir_all(&download_dir)?;
        let id = Identity::load_or_create(&dir, &device_name)?;
        let trust = TrustStore::open(&dir)?;
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().thread_name("ztorage-link").build()?;
        let listener = rt.block_on(async {
            match TcpListener::bind(("0.0.0.0", DEFAULT_PORT)).await {
                Ok(l) => Ok(l),
                Err(_) => TcpListener::bind(("0.0.0.0", 0)).await,
            }
        })?;
        let port = listener.local_addr()?.port();
        let (ev, rx) = channel::<Event>();
        let inner = Arc::new(Inner {
            id,
            name: device_name,
            port,
            trust: Mutex::new(trust),
            dest: Arc::new(Mutex::new(download_dir)),
            ev,
            subs: Mutex::new(vec![]),
            offers: Mutex::new(HashMap::new()),
            invites: Mutex::new(vec![]),
            addrs: Mutex::new(HashMap::new()),
            next: AtomicU64::new(1),
        });

        // fan one internal event stream out to every subscriber
        let weak = Arc::downgrade(&inner);
        std::thread::spawn(move || {
            while let Ok(e) = rx.recv() {
                let Some(i) = weak.upgrade() else { break };
                i.subs.lock().unwrap().retain(|s| s.send(e.clone()).is_ok());
            }
        });

        let tls_trust = {
            let i = inner.clone();
            // unknown devices may complete TLS only while a pairing invite is open; transfers still require `trusted`
            Arc::new(move |fp: &str| i.trust.lock().unwrap().contains(fp) || !i.live_invites().is_empty())
        };
        let trusted = {
            let i = inner.clone();
            Arc::new(move |fp: &str| i.trust.lock().unwrap().contains(fp))
        };
        let decide: Decide = {
            let i = inner.clone();
            Arc::new(move |from, files| {
                let id = i.next.fetch_add(1, Relaxed);
                let (tx, rx) = oneshot::channel();
                i.offers.lock().unwrap().insert(id, tx);
                let total = files.iter().map(|f| f.size).sum();
                let _ = i.ev.send(Event::Offered { id, from: from.to_string(), files: files.to_vec(), total });
                let i2 = i.clone();
                async move {
                    let r = tokio::time::timeout(CONSENT_TTL, rx).await;
                    i2.offers.lock().unwrap().remove(&id);
                    matches!(r, Ok(Ok(true)))
                }
                .boxed()
            })
        };
        let pair: PairHandler = {
            let i = inner.clone();
            Arc::new(move |fp, name, port, proof, ip| {
                let ok = i.live_invites().iter().any(|inv| inv.verify(fp, &i.id.fingerprint, proof));
                let mut invs = i.invites.lock().unwrap();
                if !ok {
                    invs.clear(); // a wrong proof burns every open invite (the typed code is only 20 bits)
                    return None;
                }
                let live: Vec<_> = invs.iter().filter(|(inv, _)| !inv.verify(fp, &i.id.fingerprint, proof)).cloned().collect();
                *invs = live;
                drop(invs);
                let name = if name.is_empty() { "Unknown device" } else { name };
                i.trust.lock().unwrap().add(fp, name).ok()?;
                i.addrs.lock().unwrap().insert(fp.to_string(), vec![SocketAddr::new(ip, port)]);
                Some(i.name.clone())
            })
        };
        let server = Server::new(inner.dest.clone(), decide, inner.ev.clone(), trusted, Some(pair));
        let cfg = server_config(&inner.id, tls_trust);
        rt.spawn(async move {
            let _ = server.run(listener, cfg).await;
        });

        // mDNS is best effort: pairing already records an address, discovery keeps it fresh
        let discovery = Discovery::new().ok().and_then(|d| {
            d.announce(&inner.id, &inner.name, port).ok()?;
            let found = d.browse().ok()?;
            let weak = Arc::downgrade(&inner);
            std::thread::spawn(move || {
                while let Ok(f) = found.recv() {
                    let Some(i) = weak.upgrade() else { break };
                    let peers = i.trust.lock().unwrap().list();
                    for p in peers.iter().filter(|p| p.fingerprint.starts_with(&f.fingerprint_prefix) && !f.fingerprint_prefix.is_empty()) {
                        if f.gone {
                            i.addrs.lock().unwrap().remove(&p.fingerprint);
                        } else if !f.addrs.is_empty() {
                            i.addrs
                                .lock()
                                .unwrap()
                                .insert(p.fingerprint.clone(), f.addrs.iter().map(|a| SocketAddr::new(*a, f.port)).collect());
                        }
                    }
                }
            });
            Some(d)
        });
        Ok(LinkNode { rt: Some(rt), inner, discovery })
    }

    pub fn port(&self) -> u16 {
        self.inner.port
    }
    pub fn fingerprint(&self) -> String {
        self.inner.id.fingerprint.clone()
    }
    pub fn device_name(&self) -> String {
        self.inner.name.clone()
    }
    pub fn download_dir(&self) -> PathBuf {
        self.inner.dest.lock().unwrap().clone()
    }

    /// A fresh one-time invite (valid 10 minutes, consumed by the first successful pairing).
    pub fn invite(&self) -> PairInvite {
        let i = &self.inner;
        let mut addrs: Vec<SocketAddr> = local_ip().into_iter().map(|ip| SocketAddr::new(ip, i.port)).collect();
        if addrs.is_empty() {
            addrs.push(SocketAddr::new(Ipv4Addr::LOCALHOST.into(), i.port));
        }
        let inv = PairInvite::new(&i.name, addrs, &i.id.fingerprint);
        i.live_invites();
        i.invites.lock().unwrap().push((inv.clone(), Instant::now()));
        inv
    }

    /// Pair with the device that shows `uri` (blocks until done). Do not call from inside an async runtime.
    pub fn pair(&self, uri: &str) -> Result<Peer> {
        self.pair_invite(&PairInvite::parse(uri)?)
    }

    pub fn pair_invite(&self, inv: &PairInvite) -> Result<Peer> {
        let i = &self.inner;
        let (peer, addr) = self.rt().block_on(pair_peer(inv, &i.id, &i.name, i.port))?;
        i.trust.lock().unwrap().add(&peer.fingerprint, &peer.name)?;
        i.addrs.lock().unwrap().insert(peer.fingerprint.clone(), vec![addr]);
        Ok(peer)
    }

    pub fn peers(&self) -> Vec<Peer> {
        self.inner.trust.lock().unwrap().list()
    }

    pub fn unpair(&self, fp: &str) -> Result<()> {
        self.inner.addrs.lock().unwrap().remove(fp);
        self.inner.trust.lock().unwrap().remove(fp)
    }

    /// Paired devices with a known address (from discovery or pairing). Reachability is confirmed when you send.
    pub fn online(&self) -> Vec<(Peer, SocketAddr)> {
        let addrs = self.inner.addrs.lock().unwrap();
        self.peers().into_iter().filter_map(|p| addrs.get(&p.fingerprint).and_then(|a| a.first().copied()).map(|a| (p, a))).collect()
    }

    /// Start sending; progress and the outcome arrive through `subscribe()`.
    pub fn send(&self, peer_fp: &str, paths: Vec<PathBuf>) -> TransferHandle {
        let h = TransferHandle { id: self.inner.next.fetch_add(1, Relaxed), cancel: CancellationToken::new() };
        let (i, fp, cancel) = (self.inner.clone(), peer_fp.to_string(), h.cancel.clone());
        self.rt().spawn(async move {
            let cands = i.addrs.lock().unwrap().get(&fp).cloned().unwrap_or_default();
            let mut chosen = None;
            for a in cands {
                if let Ok(Ok(_)) = tokio::time::timeout(Duration::from_secs(3), tokio::net::TcpStream::connect(a)).await {
                    chosen = Some(a);
                    break;
                }
            }
            let Some(addr) = chosen else {
                let _ = i.ev.send(Event::Failed("device not reachable on this network".into()));
                return;
            };
            let cfg = client_config(&i.id, Some(fp));
            let _ = send_with(addr, cfg, &i.name, paths, STREAMS, i.ev.clone(), cancel, Arc::new(Hooks::default())).await;
        });
        h
    }

    pub fn subscribe(&self) -> Receiver<Event> {
        let (tx, rx) = channel();
        self.inner.subs.lock().unwrap().push(tx);
        rx
    }

    /// Answer an `Event::Offered`. Unanswered offers are declined after two minutes.
    pub fn respond(&self, offer_id: u64, accept: bool) {
        if let Some(tx) = self.inner.offers.lock().unwrap().remove(&offer_id) {
            let _ = tx.send(accept);
        }
    }

    pub fn cancel(&self, h: &TransferHandle) {
        h.cancel.cancel();
    }

    pub fn set_download_dir(&self, dir: PathBuf) {
        *self.inner.dest.lock().unwrap() = dir;
    }

    fn rt(&self) -> &tokio::runtime::Runtime {
        self.rt.as_ref().expect("runtime alive")
    }
}

impl Drop for LinkNode {
    fn drop(&mut self) {
        if let Some(d) = &self.discovery {
            d.stop();
        }
        if let Some(rt) = self.rt.take() {
            rt.shutdown_background();
        }
    }
}

impl Inner {
    fn live_invites(&self) -> Vec<PairInvite> {
        let mut v = self.invites.lock().unwrap();
        v.retain(|(_, t)| t.elapsed() < INVITE_TTL);
        v.iter().map(|(i, _)| i.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transfer::Event;

    fn tmp(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("zlink-n-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Auto-accept offers; returns once every node saw Finished/Failed/Cancelled (their terminal events).
    fn wait_all(nodes: &[(&LinkNode, &Receiver<Event>)]) -> Vec<Event> {
        let end = Instant::now() + Duration::from_secs(20);
        let mut out: Vec<Option<Event>> = vec![None; nodes.len()];
        while out.iter().any(Option::is_none) {
            assert!(Instant::now() < end, "timeout");
            for (k, (n, rx)) in nodes.iter().enumerate() {
                while let Ok(e) = rx.try_recv() {
                    match e {
                        Event::Offered { id, .. } => n.respond(id, true),
                        e @ (Event::Finished | Event::Failed(_) | Event::Cancelled) => out[k] = Some(e),
                        _ => {}
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        out.into_iter().flatten().collect()
    }

    #[test]
    fn pair_then_send_file_both_directions() {
        let (ba, bb) = (tmp("a"), tmp("b"));
        let a = LinkNode::start(ba.join("state"), "Alpha".into(), ba.join("dl")).unwrap();
        let b = LinkNode::start(bb.join("state"), "Beta".into(), bb.join("dl")).unwrap();
        let (ra, rb) = (a.subscribe(), b.subscribe());

        let peer_a = b.pair(&a.invite().to_uri()).unwrap();
        assert_eq!(peer_a.name, "Alpha");
        assert_eq!(a.peers().len(), 1);
        assert_eq!(a.peers()[0].name, "Beta");
        assert_eq!(b.online().len(), 1);
        assert_eq!(a.online().len(), 1);

        // B -> A
        std::fs::write(bb.join("hello.txt"), b"from beta").unwrap();
        b.send(&a.fingerprint(), vec![bb.join("hello.txt")]);
        assert!(wait_all(&[(&a, &ra), (&b, &rb)]).iter().all(|e| matches!(e, Event::Finished)));
        assert_eq!(std::fs::read(ba.join("dl/hello.txt")).unwrap(), b"from beta");

        // A -> B
        std::fs::write(ba.join("back.txt"), b"from alpha").unwrap();
        a.send(&b.fingerprint(), vec![ba.join("back.txt")]);
        assert!(wait_all(&[(&a, &ra), (&b, &rb)]).iter().all(|e| matches!(e, Event::Finished)));
        assert_eq!(std::fs::read(bb.join("dl/back.txt")).unwrap(), b"from alpha");

        // an unpaired third device is refused
        let cdir = tmp("c");
        let c = LinkNode::start(cdir.join("state"), "Gamma".into(), cdir.join("dl")).unwrap();
        let rc = c.subscribe();
        c.inner.addrs.lock().unwrap().insert(a.fingerprint(), vec![SocketAddr::new(Ipv4Addr::LOCALHOST.into(), a.port())]);
        std::fs::write(cdir.join("x.txt"), b"x").unwrap();
        c.send(&a.fingerprint(), vec![cdir.join("x.txt")]);
        assert!(matches!(wait_all(&[(&c, &rc)])[0], Event::Failed(_)));
        assert!(!ba.join("dl/x.txt").exists());
    }
}
