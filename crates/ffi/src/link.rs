//! UniFFI surface of `ztorage-link` (local device-to-device transfer). Events are pushed to a Kotlin `LinkListener`.
use crate::{Res, ZError};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
};
use ztorage_link as link;

impl From<link::LinkError> for ZError {
    fn from(e: link::LinkError) -> Self {
        ZError::Msg(e.to_string())
    }
}

#[derive(uniffi::Record)]
pub struct FfiPeer {
    pub fingerprint: String,
    pub name: String,
}
impl From<link::Peer> for FfiPeer {
    fn from(p: link::Peer) -> Self {
        Self { fingerprint: p.fingerprint, name: p.name }
    }
}

#[derive(uniffi::Record)]
pub struct FfiOnlinePeer {
    pub peer: FfiPeer,
    pub addr: String,
}

#[derive(uniffi::Record)]
pub struct FfiFileSpec {
    pub rel_path: String,
    pub size: u64,
}

/// Mirrors `ztorage_link::Event`.
#[derive(uniffi::Enum)]
pub enum FfiLinkEvent {
    Offered { id: u64, from: String, files: Vec<FfiFileSpec>, total: u64 },
    Progress { done: u64, total: u64, file: String, speed_bps: u64 },
    FileFinished { file: String },
    Finished,
    Failed { message: String },
    Cancelled,
    Reconnecting { attempt: u32 },
}
impl From<link::Event> for FfiLinkEvent {
    fn from(e: link::Event) -> Self {
        match e {
            link::Event::Offered { id, from, files, total } => Self::Offered {
                id,
                from,
                files: files.into_iter().map(|f| FfiFileSpec { rel_path: f.rel_path, size: f.size }).collect(),
                total,
            },
            link::Event::Progress { done, total, file, speed_bps } => Self::Progress { done, total, file, speed_bps },
            link::Event::FileFinished { file } => Self::FileFinished { file },
            link::Event::Finished => Self::Finished,
            link::Event::Failed(message) => Self::Failed { message },
            link::Event::Cancelled => Self::Cancelled,
            link::Event::Reconnecting { attempt } => Self::Reconnecting { attempt },
        }
    }
}

/// Implemented in Kotlin; called from a background thread.
#[uniffi::export(with_foreign)]
pub trait LinkListener: Send + Sync {
    fn on_event(&self, e: FfiLinkEvent);
}

#[derive(uniffi::Object)]
pub struct FfiLinkNode {
    node: link::LinkNode,
    handles: Mutex<HashMap<u64, link::TransferHandle>>,
}

#[uniffi::export]
impl FfiLinkNode {
    /// `dir` keeps identity and paired devices; `download_dir` receives files. Blocking, call off the main thread.
    #[uniffi::constructor]
    pub fn start(dir: String, device_name: String, download_dir: String, listener: Arc<dyn LinkListener>) -> Res<Arc<Self>> {
        let node = link::LinkNode::start(PathBuf::from(dir), device_name, PathBuf::from(download_dir))?;
        let rx = node.subscribe();
        std::thread::spawn(move || {
            while let Ok(e) = rx.recv() {
                listener.on_event(e.into());
            }
        });
        Ok(Arc::new(Self { node, handles: Mutex::new(HashMap::new()) }))
    }

    pub fn fingerprint(&self) -> String {
        self.node.fingerprint()
    }

    /// New one-time pairing invite as a `ztorage://pair?...` URI (render it as a QR).
    pub fn invite_uri(&self) -> String {
        self.node.invite().to_uri()
    }

    /// Six digits to show beside the QR for the most recent invite.
    pub fn invite_code(&self) -> String {
        self.node.invite().short_code()
    }

    /// Pair from a scanned URI. Blocks until finished.
    pub fn pair(&self, uri: String) -> Res<FfiPeer> {
        Ok(self.node.pair(&uri)?.into())
    }

    pub fn peers(&self) -> Vec<FfiPeer> {
        self.node.peers().into_iter().map(Into::into).collect()
    }

    pub fn online(&self) -> Vec<FfiOnlinePeer> {
        self.node.online().into_iter().map(|(p, a)| FfiOnlinePeer { peer: p.into(), addr: a.to_string() }).collect()
    }

    pub fn unpair(&self, fingerprint: String) -> Res<()> {
        Ok(self.node.unpair(&fingerprint)?)
    }

    /// Returns a handle id for `cancel`; progress and the outcome arrive through the listener.
    pub fn send(&self, peer_fingerprint: String, paths: Vec<String>) -> u64 {
        let h = self.node.send(&peer_fingerprint, paths.into_iter().map(PathBuf::from).collect());
        let id = h.id;
        self.handles.lock().unwrap().insert(id, h);
        id
    }

    pub fn respond(&self, offer_id: u64, accept: bool) {
        self.node.respond(offer_id, accept);
    }

    pub fn cancel(&self, handle: u64) {
        if let Some(h) = self.handles.lock().unwrap().remove(&handle) {
            self.node.cancel(&h);
        }
    }

    pub fn set_download_dir(&self, dir: String) {
        self.node.set_download_dir(PathBuf::from(dir));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    struct Collect(Mutex<mpsc::Sender<FfiLinkEvent>>);
    impl LinkListener for Collect {
        fn on_event(&self, e: FfiLinkEvent) {
            let _ = self.0.lock().unwrap().send(e);
        }
    }

    fn node(name: &str) -> (Arc<FfiLinkNode>, mpsc::Receiver<FfiLinkEvent>, PathBuf) {
        let base = std::env::temp_dir().join(format!("zffi-link-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let (tx, rx) = mpsc::channel();
        let n = FfiLinkNode::start(
            base.join("state").to_string_lossy().into(),
            name.into(),
            base.join("dl").to_string_lossy().into(),
            Arc::new(Collect(Mutex::new(tx))),
        )
        .unwrap();
        (n, rx, base)
    }

    #[test]
    fn ffi_link_pairs_and_sends() {
        let (a, ra, da) = node("alpha");
        let (b, rb, db) = node("beta");
        let peer = b.pair(a.invite_uri()).unwrap();
        assert_eq!(peer.name, "alpha");
        assert_eq!(a.peers().len(), 1);
        std::fs::write(db.join("note.txt"), b"hi from beta").unwrap();
        b.send(a.fingerprint(), vec![db.join("note.txt").to_string_lossy().into()]);
        let mut sender_done = false;
        let mut receiver_done = false;
        let end = std::time::Instant::now() + Duration::from_secs(20);
        while !(sender_done && receiver_done) {
            assert!(std::time::Instant::now() < end, "timeout");
            while let Ok(e) = ra.try_recv() {
                match e {
                    FfiLinkEvent::Offered { id, from, total, .. } => {
                        assert_eq!((from.as_str(), total), ("beta", 12));
                        a.respond(id, true);
                    }
                    FfiLinkEvent::Finished => receiver_done = true,
                    FfiLinkEvent::Failed { message } => panic!("{message}"),
                    _ => {}
                }
            }
            while let Ok(e) = rb.try_recv() {
                match e {
                    FfiLinkEvent::Finished => sender_done = true,
                    FfiLinkEvent::Failed { message } => panic!("{message}"),
                    _ => {}
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(std::fs::read(da.join("dl/note.txt")).unwrap(), b"hi from beta");
    }
}
