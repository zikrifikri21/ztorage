//! mDNS announce/browse on the local network. TXT carries only the first 16 hex chars of the fingerprint: callers match it
//! against the trust store, and the TLS pin does the real verification when connecting.
use crate::error::{LinkError, Result};
use crate::identity::Identity;
use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use std::net::IpAddr;
use std::sync::mpsc::{Receiver, channel};

const TYPE: &str = "_ztorage-link._tcp.local.";

pub struct Discovery {
    daemon: ServiceDaemon,
}

#[derive(Clone, Debug)]
pub struct Found {
    pub fingerprint_prefix: String,
    pub name: String,
    pub addrs: Vec<IpAddr>,
    pub port: u16,
    /// The device left the network (extra over the plan: lets `online()` forget it).
    pub gone: bool,
}

fn err(e: mdns_sd::Error) -> LinkError {
    LinkError::Other(format!("mDNS: {e}"))
}

impl Discovery {
    pub fn new() -> Result<Self> {
        Ok(Self { daemon: ServiceDaemon::new().map_err(err)? })
    }

    pub fn announce(&self, id: &Identity, name: &str, port: u16) -> Result<()> {
        let prefix = &id.fingerprint[..16];
        let info = ServiceInfo::new(TYPE, prefix, &format!("zl-{prefix}.local."), "", port, &[("fp", prefix), ("name", name)][..])
            .map_err(err)?
            .enable_addr_auto();
        self.daemon.register(info).map_err(err)
    }

    pub fn browse(&self) -> Result<Receiver<Found>> {
        let rx = self.daemon.browse(TYPE).map_err(err)?;
        let (tx, out) = channel();
        std::thread::spawn(move || {
            while let Ok(ev) = rx.recv() {
                let found = match ev {
                    ServiceEvent::ServiceResolved(r) => {
                        let p = r.get_properties();
                        Found {
                            fingerprint_prefix: p.get_property_val_str("fp").unwrap_or_default().to_string(),
                            name: p.get_property_val_str("name").unwrap_or_default().to_string(),
                            addrs: r.get_addresses_v4().into_iter().map(IpAddr::V4).collect(),
                            port: r.get_port(),
                            gone: false,
                        }
                    }
                    ServiceEvent::ServiceRemoved(_, full) => Found {
                        fingerprint_prefix: full.split('.').next().unwrap_or_default().to_string(),
                        name: String::new(),
                        addrs: vec![],
                        port: 0,
                        gone: true,
                    },
                    _ => continue,
                };
                if tx.send(found).is_err() {
                    break;
                }
            }
        });
        Ok(out)
    }

    pub fn stop(&self) {
        let _ = self.daemon.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn announce_is_seen_on_loopback() {
        let id = Identity::generate("pc").unwrap();
        let (a, b) = (Discovery::new().unwrap(), Discovery::new().unwrap());
        a.announce(&id, "My PC", 4242).unwrap();
        let rx = b.browse().unwrap();
        let end = Instant::now() + Duration::from_secs(3);
        let mut seen = None;
        while let Some(left) = end.checked_duration_since(Instant::now()) {
            match rx.recv_timeout(left) {
                Ok(f) if !f.gone && f.fingerprint_prefix == id.fingerprint[..16] => {
                    seen = Some(f);
                    break;
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
        a.stop();
        b.stop();
        let f = seen.expect("announcement not seen within 3 s (multicast blocked?)");
        assert_eq!((f.name.as_str(), f.port), ("My PC", 4242));
    }
}
