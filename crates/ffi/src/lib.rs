//! Kotlin-facing wrapper around `ztorage-core` (UniFFI proc-macros, async via tokio). Credentials arrive in `options`:
//! Android has no keyring here, the app keeps them itself.
use std::{path::PathBuf, sync::Arc};
use ztorage_core as core;

mod link;
pub use link::*;

uniffi::setup_scaffolding!();

#[derive(Debug, uniffi::Error)]
#[uniffi(flat_error)]
pub enum ZError {
    Msg(String),
}
impl std::fmt::Display for ZError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let ZError::Msg(m) = self;
        f.write_str(m)
    }
}
impl From<String> for ZError {
    fn from(m: String) -> Self {
        ZError::Msg(m)
    }
}
type Res<T> = Result<T, ZError>;

/// HTTP transport that trusts the bundled Mozilla roots. reqwest's default verifier (rustls-platform-verifier) must be
/// initialised through JNI on Android and fails with "Expect rustls-platform-verifier to be initialized" otherwise.
fn tls_context() -> opendal::OperationContext {
    use std::sync::OnceLock;
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    let client = CLIENT.get_or_init(|| {
        let roots = webpki_root_certs::TLS_SERVER_ROOT_CERTS.iter().filter_map(|c| reqwest::Certificate::from_der(c.as_ref()).ok());
        reqwest::Client::builder().tls_certs_only(roots).build().expect("TLS client")
    });
    let transport = opendal_http_transport_reqwest::ReqwestTransport::from(client.clone());
    opendal::OperationContext::new().with_http_transport(opendal::HttpTransporter::new(transport))
}

#[derive(uniffi::Record)]
pub struct FfiEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub modified: Option<i64>,
}
impl From<core::Entry> for FfiEntry {
    fn from(e: core::Entry) -> Self {
        Self { name: e.name, path: e.path, is_dir: e.is_dir, size: e.size, modified: e.modified }
    }
}

#[derive(uniffi::Record)]
pub struct FfiItem {
    pub path: String,
    pub is_dir: bool,
}
fn items(v: Vec<FfiItem>) -> Vec<core::Item> {
    v.into_iter().map(|i| core::Item { path: i.path, is_dir: i.is_dir }).collect()
}

#[derive(uniffi::Record)]
pub struct FfiSummary {
    pub done: u64,
    pub skipped: u64,
    pub failed: Vec<String>,
}
impl From<core::Summary> for FfiSummary {
    fn from(s: core::Summary) -> Self {
        Self { done: s.done, skipped: s.skipped, failed: s.failed }
    }
}

const SEARCH_CAP: usize = 500;

#[derive(uniffi::Object)]
pub struct Storage {
    op: opendal::Operator,
    scheme: String,
}

#[uniffi::export(async_runtime = "tokio")]
impl Storage {
    #[uniffi::constructor]
    pub fn new(scheme: String, options: std::collections::HashMap<String, String>) -> Res<Arc<Self>> {
        Ok(Arc::new(Self { op: core::operator(&scheme, options)?.with_context(tls_context()), scheme }))
    }

    pub async fn list(&self, path: String) -> Res<Vec<FfiEntry>> {
        let mut out = vec![];
        core::stream(&self.op, &path, |b| {
            out.extend(b.into_iter().map(FfiEntry::from));
            true
        })
        .await?;
        Ok(out)
    }

    /// Entries inside a folder, capped at 3.
    pub async fn peek(&self, path: String) -> u32 {
        core::peek(&self.op, &path).await as u32
    }

    pub async fn make_dir(&self, path: String) -> Res<()> {
        Ok(core::make_dir(&self.op, &path).await?)
    }

    pub async fn delete(&self, items_: Vec<FfiItem>) -> Res<()> {
        Ok(core::delete_items(&self.op, &items(items_)).await?)
    }

    #[uniffi::method(name = "move")]
    pub async fn move_to(&self, from: String, to: String, is_dir: bool) -> Res<()> {
        Ok(core::move_core(&self.op, &self.scheme, &from, &to, is_dir).await?)
    }

    pub async fn read_file(&self, path: String, limit: u64) -> Res<Vec<u8>> {
        Ok(core::read_file(&self.op, &path, limit).await?)
    }

    /// Recursive search under `path`; stops after 500 hits.
    pub async fn search(&self, path: String, name: String, exts: Vec<String>) -> Res<Vec<FfiEntry>> {
        let (name, exts): (_, Vec<String>) = (name.to_lowercase(), exts.iter().map(|e| e.trim_start_matches('.').to_lowercase()).collect());
        let mut out = vec![];
        core::scan(&self.op, &path, &name, &exts, |h| {
            out.extend(h.entries.into_iter().map(FfiEntry::from));
            out.len() < SEARCH_CAP
        })
        .await?;
        out.truncate(SEARCH_CAP);
        Ok(out)
    }

    pub async fn upload(&self, local_paths: Vec<String>, dest_dir: String) -> Res<FfiSummary> {
        let (me, locals) = (core::begin_transfer(), local_paths.into_iter().map(PathBuf::from).collect::<Vec<_>>());
        Ok(core::upload_core(&self.op, &dest_dir, &locals, || core::transfer_live(me), |_| {}).await?.into())
    }

    pub async fn download(&self, items_: Vec<FfiItem>, dest_dir: String) -> Res<FfiSummary> {
        let me = core::begin_transfer();
        Ok(core::download_core(&self.op, &items(items_), &PathBuf::from(dest_dir), || core::transfer_live(me), |_| {}).await?.into())
    }
}

/// Stops the running upload/download.
#[uniffi::export]
pub fn cancel_transfers() {
    core::cancel_transfer()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("ztorage-ffi-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }
    fn store(root: &std::path::Path) -> Arc<Storage> {
        Storage::new("fs".into(), [("root".to_string(), root.to_string_lossy().to_string())].into()).unwrap()
    }
    fn names(v: &[FfiEntry]) -> Vec<String> {
        let mut n: Vec<_> = v.iter().map(|e| e.name.clone()).collect();
        n.sort();
        n
    }

    #[tokio::test]
    async fn dir_list_peek_move_search_delete() {
        let root = tmp("ops");
        let s = store(&root);
        s.make_dir("docs".into()).await.unwrap();
        assert!(s.make_dir("docs".into()).await.is_err());
        assert_eq!(s.peek("docs".into()).await, 0);
        std::fs::write(root.join("docs/Note.TXT"), b"hello").unwrap();
        assert_eq!(s.peek("docs".into()).await, 1);
        assert_eq!(names(&s.list("".into()).await.unwrap()), ["docs"]);
        assert_eq!(s.read_file("docs/Note.TXT".into(), 3).await.unwrap(), b"hel");

        s.move_to("docs/Note.TXT".into(), "docs/b.txt".into(), false).await.unwrap();
        assert_eq!(names(&s.list("docs".into()).await.unwrap()), ["b.txt"]);
        s.move_to("docs".into(), "papers".into(), true).await.unwrap();
        let hits = s.search("".into(), "B".into(), vec![".TXT".into()]).await.unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].path, "papers/b.txt");

        s.delete(vec![FfiItem { path: "papers".into(), is_dir: true }]).await.unwrap();
        assert!(s.list("".into()).await.unwrap().is_empty());
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn upload_download_roundtrip() {
        let (remote, local, out) = (tmp("remote"), tmp("local"), tmp("out"));
        std::fs::create_dir_all(local.join("pics")).unwrap();
        std::fs::write(local.join("pics/a.bin"), vec![7u8; 5000]).unwrap();
        std::fs::write(local.join("top.txt"), b"top").unwrap();
        let s = store(&remote);
        s.make_dir("in".into()).await.unwrap();

        let up = s
            .upload(vec![local.join("pics").to_string_lossy().into(), local.join("top.txt").to_string_lossy().into()], "in".into())
            .await
            .unwrap();
        assert_eq!((up.done, up.skipped, up.failed.len()), (2, 0, 0));
        assert_eq!(std::fs::read(remote.join("in/pics/a.bin")).unwrap().len(), 5000);
        let again = s.upload(vec![local.join("top.txt").to_string_lossy().into()], "in".into()).await.unwrap();
        assert_eq!((again.done, again.skipped), (0, 1));

        let down = s.download(vec![FfiItem { path: "in/pics".into(), is_dir: true }], out.to_string_lossy().into()).await.unwrap();
        assert_eq!((down.done, down.failed.len()), (1, 0));
        assert_eq!(std::fs::read(out.join("pics/a.bin")).unwrap(), vec![7u8; 5000]);
        for d in [remote, local, out] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[test]
    fn bad_scheme_is_an_error() {
        assert!(Storage::new("nope".into(), Default::default()).is_err());
    }
}
