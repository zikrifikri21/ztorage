//! Plugs the `ztorage-link` engine into the Devices page.
use crate::devices::{Backend, Device, Ev};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Mutex, mpsc::Receiver},
};
use ztorage_link::{Event, LinkNode, TransferHandle};

pub struct LinkBackend {
    node: LinkNode,
    events: Mutex<Receiver<Event>>,
    handles: Mutex<HashMap<u64, TransferHandle>>,
}

impl LinkBackend {
    /// `ZTORAGE_DATA_DIR` lets a second instance run side by side (hand-testing pairing on one PC).
    pub fn start(download_dir: PathBuf) -> Result<Self, String> {
        let base = std::env::var_os("ZTORAGE_DATA_DIR")
            .map(PathBuf::from)
            .or_else(|| dirs::data_dir().map(|d| d.join("ztorage")))
            .ok_or("No data folder")?;
        let name = std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).unwrap_or_else(|_| "Ztorage PC".into());
        let node = LinkNode::start(base.join("link"), name, download_dir).map_err(|e| e.to_string())?;
        let events = Mutex::new(node.subscribe());
        Ok(Self { node, events, handles: Mutex::default() })
    }
}

impl Backend for LinkBackend {
    fn invite(&self, wifi: Option<(String, String)>) -> (String, String) {
        let mut i = self.node.invite();
        i.wifi = wifi;
        (i.to_uri(), i.short_code())
    }
    fn pair(&self, uri: &str) -> Result<String, String> {
        self.node.pair(uri).map(|p| p.name).map_err(|e| e.to_string())
    }
    fn devices(&self) -> Vec<Device> {
        let online: Vec<String> = self.node.online().into_iter().map(|(p, _)| p.fingerprint).collect();
        self.node.peers().into_iter().map(|p| Device { online: online.contains(&p.fingerprint), fp: p.fingerprint, name: p.name }).collect()
    }
    fn send(&self, fp: &str, paths: Vec<PathBuf>) -> u64 {
        let h = self.node.send(fp, paths);
        let id = h.id;
        self.handles.lock().unwrap().insert(id, h);
        id
    }
    fn respond(&self, offer: u64, accept: bool) {
        self.node.respond(offer, accept);
    }
    fn cancel(&self, handle: u64) {
        if let Some(h) = self.handles.lock().unwrap().get(&handle) {
            self.node.cancel(h);
        }
    }
    fn events(&self) -> Vec<Ev> {
        self.events
            .lock()
            .unwrap()
            .try_iter()
            .map(|e| match e {
                Event::Offered { id, from, files, total } => {
                    Ev::Offered { id, from, files: files.into_iter().map(|f| f.rel_path).collect(), total }
                }
                Event::Progress { done, total, file, speed_bps } => Ev::Progress { done, total, file, speed_bps },
                Event::FileFinished { .. } => Ev::FileFinished,
                Event::Finished => Ev::Finished,
                Event::Failed(m) => Ev::Failed(m),
                Event::Cancelled => Ev::Cancelled,
                Event::Reconnecting { attempt } => Ev::Reconnecting(attempt),
            })
            .collect()
    }
    fn set_download_dir(&self, dir: PathBuf) {
        self.node.set_download_dir(dir);
    }
}
