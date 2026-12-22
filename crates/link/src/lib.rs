//! Ztorage Link: local-only, two-way file transfer between Ztorage devices (no cloud, no relay).
pub mod discovery;
pub mod error;
pub mod identity;
pub mod node;
pub mod pairing;
pub mod paths;
pub mod tls;
pub mod transfer;
pub mod wire;

pub use discovery::{Discovery, Found};
pub use error::{LinkError, Result};
pub use identity::{Identity, Peer, TrustStore};
pub use node::{LinkNode, TransferHandle};
pub use pairing::PairInvite;
pub use transfer::{Event, Hooks, send, send_with, serve};
pub use wire::{FileSpec, Frame, ResumeInfo};
