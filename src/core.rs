//! Storage backend: connections, listing, search, transfers and file operations on top of Apache OpenDAL.
//! No UI code lives here, so it is testable against a local folder.
use futures::TryStreamExt;
use opendal::Operator;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

type Opts = HashMap<String, String>;

#[derive(Serialize, Deserialize, Clone)]
pub struct Conn {
    pub id: String,
    pub name: String,
    pub kind: String,   // UI preset: aws, do, s3, gdrive, dropbox, fs
    pub scheme: String, // opendal service: s3, gdrive, dropbox, fs
}

#[derive(Serialize, Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub path: String, // full path from the storage root, no leading slash
    pub is_dir: bool,
    pub size: u64,
    pub modified: Option<i64>,
}

// Connection list lives in a JSON file; the opts (keys, tokens) live only in the OS keyring.
fn db() -> Result<PathBuf, String> {
    let base = dirs::data_dir().ok_or("No data folder")?;
    let dir = base.join("ztorage");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join("connections.json");
    // ponytail: one-time import from the pre-release webview build, which used this folder; drop after a few releases
    let old = base.join("dev.ztorage.app").join("connections.json");
    if !file.exists() && old.exists() {
        let _ = fs::copy(old, &file);
    }
    Ok(file)
}

pub fn load() -> Result<Vec<Conn>, String> {
    match fs::read_to_string(db()?) {
        Ok(s) => serde_json::from_str(&s).map_err(|e| e.to_string()),
        Err(_) => Ok(vec![]),
    }
}

fn settings_file() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("ztorage").join("settings.json"))
}
pub fn load_settings<T: serde::de::DeserializeOwned + Default>() -> T {
    // ponytail: generic only to keep core free of UI types
    settings_file().and_then(|f| fs::read_to_string(f).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}
pub fn save_settings<T: Serialize>(s: &T) {
    if let Some(f) = settings_file() {
        let _ = fs::write(f, serde_json::to_string_pretty(s).unwrap());
    }
}

pub fn save(c: &[Conn]) -> Result<(), String> {
    fs::write(db()?, serde_json::to_string_pretty(c).unwrap()).map_err(|e| e.to_string())
}

fn secret(id: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new("ztorage", id).map_err(|e| e.to_string())
}

pub fn conn_op(id: &str) -> Result<(Operator, String), String> {
    let c = load()?.into_iter().find(|c| c.id == id).ok_or("Unknown connection")?;
    let opts: Opts = serde_json::from_str(&secret(id)?.get_password().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    Ok((operator(&c.scheme, opts)?, c.scheme))
}

pub fn operator(scheme: &str, opts: Opts) -> Result<Operator, String> {
    Operator::via_iter(scheme, opts).map_err(|e| e.to_string())
}

pub fn dir_of(path: &str) -> String {
    let t = path.trim_matches('/');
    if t.is_empty() { "/".into() } else { format!("{t}/") }
}

pub fn entry(e: &opendal::Entry) -> Entry {
    let m = e.metadata();
    Entry {
        name: e.name().trim_end_matches('/').to_string(),
        path: e.path().trim_matches('/').to_string(),
        is_dir: m.is_dir(),
        size: m.content_length(),
        modified: m.last_modified().and_then(|t| chrono::DateTime::parse_from_rfc3339(&t.to_string()).ok()).map(|d| d.timestamp()),
    }
}

// Streams entries in batches (first one small, so rows show up fast) and stops when `on` returns false.
pub async fn stream(op: &Operator, path: &str, mut on: impl FnMut(Vec<Entry>) -> bool) -> Result<(), String> {
    let dir = dir_of(path);
    let mut l = op.lister(&dir).await.map_err(|e| e.to_string())?;
    let (mut batch, mut size) = (vec![], 200);
    while let Some(e) = l.try_next().await.map_err(|e| e.to_string())? {
        if e.path() == dir || e.path() == "/" {
            continue;
        }
        batch.push(entry(&e));
        if batch.len() >= size {
            if !on(std::mem::take(&mut batch)) {
                return Ok(());
            }
            size = 1000;
        }
    }
    if !batch.is_empty() {
        on(batch);
    }
    Ok(())
}

pub struct Hits {
    pub scanned: u64,
    pub entries: Vec<Entry>,
}

// Walks everything under `path`. Files match when the name contains `name` and the extension is in `exts`
// (either may be empty); folders match only on a name search. Only matches are sent, so a huge bucket stays cheap on the UI side.
pub async fn scan(op: &Operator, path: &str, name: &str, exts: &[String], mut on: impl FnMut(Hits) -> bool) -> Result<(), String> {
    let dir = dir_of(path);
    let mut l = op.lister_with(&dir).recursive(true).await.map_err(|e| e.to_string())?;
    let (mut scanned, mut hits, mut last) = (0u64, vec![], std::time::Instant::now());
    while let Some(e) = l.try_next().await.map_err(|e| e.to_string())? {
        if e.path() == dir || e.path() == "/" {
            continue;
        }
        scanned += 1;
        let en = entry(&e);
        let ext = en.name.rsplit_once('.').filter(|(a, _)| !a.is_empty()).map(|(_, x)| x.to_lowercase()).unwrap_or_default();
        let ok = (name.is_empty() || en.name.to_lowercase().contains(name))
            && if en.is_dir { exts.is_empty() } else { exts.is_empty() || exts.contains(&ext) };
        if ok {
            hits.push(en);
        }
        if hits.len() >= 50 || last.elapsed().as_millis() >= 250 {
            if !on(Hits { scanned, entries: std::mem::take(&mut hits) }) {
                return Ok(());
            }
            last = std::time::Instant::now();
        }
    }
    on(Hits { scanned, entries: hits });
    Ok(())
}

#[derive(Clone)]
pub struct Item {
    pub path: String,
    pub is_dir: bool,
}

#[derive(Clone, Default)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
    pub files_done: u64,
    pub files_total: u64,
    pub current: String,
}

#[derive(Default)]
pub struct Summary {
    pub done: u64,
    pub skipped: u64, // target already existed; transfers never overwrite
    pub failed: Vec<String>,
}

pub static XFER_GEN: AtomicU64 = AtomicU64::new(0);
const SEND_EVERY: std::time::Duration = std::time::Duration::from_millis(250);
const E: fn(std::io::Error) -> String = |e| e.to_string();

pub fn join(dir: &str, rel: &str) -> String {
    let d = dir.trim_matches('/');
    if d.is_empty() { rel.to_string() } else { format!("{d}/{rel}") }
}

pub fn base_name(p: &str) -> &str {
    p.trim_matches('/').rsplit('/').next().unwrap_or("")
}

fn walk_local(p: &Path, rel: String, files: &mut Vec<(PathBuf, String, u64)>, dirs: &mut Vec<String>) -> std::io::Result<()> {
    let md = fs::metadata(p)?;
    if md.is_dir() {
        dirs.push(rel.clone());
        for e in fs::read_dir(p)? {
            let e = e?;
            walk_local(&e.path(), format!("{rel}/{}", e.file_name().to_string_lossy()), files, dirs)?;
        }
    } else {
        files.push((p.to_path_buf(), rel, md.len()));
    }
    Ok(())
}

// Uploads local files/folders into `dest`. Existing remote files are skipped, never overwritten.
pub async fn upload_core(
    op: &Operator,
    dest: &str,
    locals: &[PathBuf],
    live: impl Fn() -> bool,
    mut on: impl FnMut(&Progress),
) -> Result<Summary, String> {
    let (mut files, mut dirs, mut sum) = (vec![], vec![], Summary::default());
    for p in locals {
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).ok_or("Bad path")?;
        if let Err(e) = walk_local(p, name.clone(), &mut files, &mut dirs) {
            sum.failed.push(format!("{name}: {e}"));
        }
    }
    let mut pr = Progress { total: files.iter().map(|f| f.2).sum(), files_total: files.len() as u64, ..Default::default() };
    for d in &dirs {
        op.create_dir(&format!("{}/", join(dest, d))).await.map_err(|e| e.to_string())?;
    }
    let mut last = std::time::Instant::now();
    for (local, rel, size) in files {
        if !live() {
            break;
        }
        let remote = join(dest, &rel);
        pr.current = rel.clone();
        match op.exists(&remote).await {
            Ok(true) => {
                sum.skipped += 1;
                pr.done += size;
                pr.files_done += 1;
                on(&pr);
                continue;
            }
            Ok(false) => {}
            Err(e) => {
                sum.failed.push(format!("{rel}: {e}"));
                continue;
            }
        }
        let r: Result<(), String> = async {
            let mut f = tokio::fs::File::open(&local).await.map_err(E)?;
            let mut w = op.writer_with(&remote).chunk(8 << 20).await.map_err(|e| e.to_string())?;
            let mut buf = vec![0u8; 1 << 20];
            loop {
                let n = f.read(&mut buf).await.map_err(E)?;
                if n == 0 {
                    break;
                }
                if !live() {
                    let _ = w.abort().await;
                    return Err("Cancelled".into());
                }
                w.write(buf[..n].to_vec()).await.map_err(|e| e.to_string())?;
                pr.done += n as u64;
                if last.elapsed() >= SEND_EVERY {
                    on(&pr);
                    last = std::time::Instant::now();
                }
            }
            w.close().await.map(|_| ()).map_err(|e| e.to_string())
        }
        .await;
        match r {
            Ok(()) => {
                sum.done += 1;
                pr.files_done += 1;
                on(&pr);
            }
            Err(e) => sum.failed.push(format!("{rel}: {e}")),
        }
    }
    Ok(sum)
}

// Downloads files/folders into the local directory `dest`. Existing local files are skipped.
pub async fn download_core(
    op: &Operator,
    items: &[Item],
    dest: &Path,
    live: impl Fn() -> bool,
    mut on: impl FnMut(&Progress),
) -> Result<Summary, String> {
    let (mut files, mut dirs, mut sum) = (vec![], vec![], Summary::default()); // files: (remote, local, size)
    for it in items {
        let name = base_name(&it.path).to_string();
        if it.is_dir {
            let src = format!("{}/", it.path.trim_matches('/'));
            dirs.push(dest.join(&name));
            let mut l = op.lister_with(&src).recursive(true).await.map_err(|e| e.to_string())?;
            while let Some(e) = l.try_next().await.map_err(|e| e.to_string())? {
                let rel = e.path().strip_prefix(&src).unwrap_or("").trim_matches('/').to_string();
                if rel.is_empty() {
                    continue;
                }
                let local = rel.split('/').fold(dest.join(&name), |p, seg| p.join(seg));
                if e.metadata().is_dir() {
                    dirs.push(local);
                } else {
                    files.push((e.path().to_string(), local, e.metadata().content_length()));
                }
            }
        } else {
            let size = op.stat(it.path.trim_matches('/')).await.map_err(|e| e.to_string())?.content_length();
            files.push((it.path.trim_matches('/').to_string(), dest.join(&name), size));
        }
    }
    for d in dirs {
        tokio::fs::create_dir_all(d).await.map_err(E)?;
    }
    let mut pr = Progress { total: files.iter().map(|f| f.2).sum(), files_total: files.len() as u64, ..Default::default() };
    let mut last = std::time::Instant::now();
    for (remote, local, size) in files {
        if !live() {
            break;
        }
        pr.current = base_name(&remote).to_string();
        if local.exists() {
            sum.skipped += 1;
            pr.done += size;
            pr.files_done += 1;
            on(&pr);
            continue;
        }
        let r: Result<(), String> = async {
            if let Some(p) = local.parent() {
                tokio::fs::create_dir_all(p).await.map_err(E)?;
            }
            let mut f = tokio::fs::File::create(&local).await.map_err(E)?;
            let mut off = 0u64;
            while off < size {
                if !live() {
                    return Err("Cancelled".into());
                }
                let n = (4u64 << 20).min(size - off);
                let b = op.read_with(&remote).range(off..off + n).await.map_err(|e| e.to_string())?;
                f.write_all(&b.to_vec()).await.map_err(E)?;
                off += n;
                pr.done += n;
                if last.elapsed() >= SEND_EVERY {
                    on(&pr);
                    last = std::time::Instant::now();
                }
            }
            // tokio::fs::File buffers writes in the background; without this a quick close can leave the file short or empty
            f.flush().await.map_err(E)?;
            Ok(())
        }
        .await;
        match r {
            Ok(()) => {
                sum.done += 1;
                pr.files_done += 1;
                on(&pr);
            }
            Err(e) => {
                let _ = tokio::fs::remove_file(&local).await;
                sum.failed.push(format!("{}: {e}", base_name(&remote)));
            }
        }
    }
    Ok(sum)
}

// Rename and move are the same thing: copy to the new path, then delete the old one. Nothing is deleted if a copy fails,
// and an existing target is never overwritten. ponytail: copy+delete is not atomic and re-copies data on S3; fine for now.
pub async fn move_core(op: &Operator, scheme: &str, from: &str, to: &str, is_dir: bool) -> Result<(), String> {
    let (f, t) = (from.trim_matches('/'), to.trim_matches('/'));
    if f == t {
        return Ok(());
    }
    if is_dir && t.starts_with(&format!("{f}/")) {
        return Err("A folder can't be moved into itself".into());
    }
    let tgt = if is_dir { format!("{t}/") } else { t.to_string() };
    if op.exists(&tgt).await.map_err(|e| e.to_string())? {
        return Err(format!("\"{}\" already exists there", base_name(t)));
    }
    if !is_dir {
        op.copy(f, t).await.map_err(|e| e.to_string())?;
        return op.delete(f).await.map_err(|e| e.to_string());
    }
    let src = format!("{f}/");
    op.create_dir(&tgt).await.map_err(|e| e.to_string())?;
    let mut l = op.lister_with(&src).recursive(true).await.map_err(|e| e.to_string())?;
    while let Some(e) = l.try_next().await.map_err(|e| e.to_string())? {
        let rel = e.path().strip_prefix(&src).unwrap_or("").trim_matches('/').to_string();
        if rel.is_empty() {
            continue;
        }
        let dst = format!("{t}/{rel}");
        if e.metadata().is_dir() {
            op.create_dir(&format!("{dst}/")).await.map_err(|e| e.to_string())?;
        } else {
            if scheme != "s3" {
                // S3 has no real folders; everything else may need the parent to exist first
                if let Some((par, _)) = dst.rsplit_once('/') {
                    let _ = op.create_dir(&format!("{par}/")).await;
                }
            }
            op.copy(e.path(), &dst).await.map_err(|e| e.to_string())?;
        }
    }
    op.delete_with(&src).recursive(true).await.map_err(|e| e.to_string())
}

// ---- operations the UI calls --------------------------------------------------------------------------------------

/// A list/search run is live while its panel's counter still equals the id it started with.
pub fn list_live(g: &AtomicU64, me: u64) -> bool {
    g.load(Ordering::SeqCst) == me
}
pub fn begin_transfer() -> u64 {
    XFER_GEN.fetch_add(1, Ordering::SeqCst) + 1
}
pub fn transfer_live(me: u64) -> bool {
    XFER_GEN.load(Ordering::SeqCst) == me
}
pub fn cancel_transfer() {
    XFER_GEN.fetch_add(1, Ordering::SeqCst);
}

/// Verifies the credentials by listing the root before anything is saved.
pub async fn add_connection(name: String, kind: String, scheme: String, opts: Opts) -> Result<(Conn, Operator), String> {
    let op = operator(&scheme, opts.clone())?;
    // probe: stop after the first batch so a huge bucket does not delay connecting
    stream(&op, "/", |_| false).await.map_err(|e| format!("Could not connect: {e}"))?;
    let id = format!("{:x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos());
    secret(&id)?.set_password(&serde_json::to_string(&opts).unwrap()).map_err(|e| e.to_string())?;
    let conn = Conn { id, name, kind, scheme };
    let mut all = load()?;
    all.push(conn.clone());
    save(&all)?;
    Ok((conn, op))
}

pub fn remove_connection(id: &str) -> Result<(), String> {
    let mut all = load()?;
    all.retain(|c| c.id != id);
    save(&all)?;
    let _ = secret(id)?.delete_credential();
    Ok(())
}

/// Reads at most `limit` bytes of one file (for the preview).
pub async fn read_file(op: &Operator, path: &str, limit: u64) -> Result<Vec<u8>, String> {
    let buf = op.read_with(path.trim_start_matches('/')).range(0..limit).await.map_err(|e| e.to_string())?;
    Ok(buf.to_vec())
}

/// How many entries (up to 3) a folder holds; unknown counts as 3 so a failed look never shows an empty folder.
pub async fn peek(op: &Operator, path: &str) -> usize {
    let dir = format!("{}/", path.trim_matches('/'));
    let Ok(mut l) = op.lister(&dir).await else { return 3 };
    let mut n = 0;
    while n < 3 {
        match l.try_next().await {
            Ok(Some(e)) if e.path() != dir => n += 1,
            Ok(Some(_)) => {}
            Ok(None) => break,
            Err(_) => return 3,
        }
    }
    n
}

pub async fn make_dir(op: &Operator, path: &str) -> Result<(), String> {
    let d = format!("{}/", path.trim_matches('/'));
    if op.exists(&d).await.map_err(|e| e.to_string())? {
        return Err("A folder with that name already exists".into());
    }
    op.create_dir(&d).await.map_err(|e| e.to_string())
}

pub async fn delete_items(op: &Operator, items: &[Item]) -> Result<(), String> {
    for it in items {
        let p = it.path.trim_matches('/');
        if it.is_dir { op.delete_with(&format!("{p}/")).recursive(true).await } else { op.delete(p).await }
            .map_err(|e| format!("{}: {e}", base_name(p)))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    async fn all(op: &opendal::Operator, p: &str) -> Vec<super::Entry> {
        let mut v = vec![];
        super::stream(op, p, |b| {
            v.extend(b);
            true
        })
        .await
        .unwrap();
        v
    }

    #[tokio::test]
    async fn lists_local_fs() {
        let op = super::operator("fs", [("root".into(), ".".into())].into()).unwrap();
        let r = all(&op, "/").await;
        assert!(r.iter().any(|e| e.name == "Cargo.toml" && !e.is_dir));
        assert!(r.iter().any(|e| e.name == "src" && e.is_dir));
        assert!(all(&op, "/src").await.iter().any(|e| e.name == "core.rs"));
        assert!(all(&op, "/src").await.iter().all(|e| e.path.starts_with("src/")));
    }

    #[tokio::test]
    async fn searches_recursively() {
        let op = super::operator("fs", [("root".into(), ".".into())].into()).unwrap();
        let (mut got, mut scanned) = (vec![], 0);
        super::scan(&op, "/", "core", &["rs".to_string()], |h| {
            got.extend(h.entries);
            scanned = h.scanned;
            true
        })
        .await
        .unwrap();
        assert!(got.iter().any(|e| e.path == "src/core.rs"));
        assert!(got.iter().all(|e| e.name.ends_with(".rs") && e.name.contains("core")));
        assert!(scanned > got.len() as u64);
    }

    #[tokio::test]
    async fn crud_roundtrip() {
        use std::fs;
        let base = std::env::temp_dir()
            .join(format!("ztorage-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let local = base.join("local").join("photos");
        fs::create_dir_all(local.join("sub")).unwrap();
        fs::write(local.join("a.txt"), "hello").unwrap();
        fs::write(local.join("sub").join("b.txt"), "world").unwrap();
        let remote = base.join("remote");
        fs::create_dir_all(&remote).unwrap();
        let op = super::operator("fs", [("root".into(), remote.to_string_lossy().into())].into()).unwrap();

        // create: upload a folder tree, then a second time everything is skipped, not overwritten
        let s = super::upload_core(&op, "/", std::slice::from_ref(&local), || true, |_| {}).await.unwrap();
        assert_eq!((s.done, s.skipped, s.failed.len()), (2, 0, 0));
        assert_eq!(op.read("photos/sub/b.txt").await.unwrap().to_vec(), b"world");
        let s = super::upload_core(&op, "/", std::slice::from_ref(&local), || true, |_| {}).await.unwrap();
        assert_eq!((s.done, s.skipped), (0, 2));

        // update: move a folder (rename into a new parent); refuses to clobber or to move into itself
        super::move_core(&op, "fs", "photos", "docs/pics", true).await.unwrap();
        assert!(op.exists("docs/pics/sub/b.txt").await.unwrap() && !op.exists("photos/a.txt").await.unwrap());
        assert!(super::move_core(&op, "fs", "docs", "docs/pics/x", true).await.is_err());
        super::move_core(&op, "fs", "docs/pics/a.txt", "a2.txt", false).await.unwrap();
        assert!(op.exists("a2.txt").await.unwrap());
        let st = op.stat("a2.txt").await.unwrap();
        assert_eq!(op.read("a2.txt").await.unwrap().to_vec(), b"hello", "content after move (stat size {})", st.content_length());

        // read: download the folder back out
        let out = base.join("out");
        let items = [super::Item { path: "docs/pics".into(), is_dir: true }, super::Item { path: "a2.txt".into(), is_dir: false }];
        let s = super::download_core(&op, &items, &out, || true, |_| {}).await.unwrap();
        assert_eq!((s.done, s.failed.len()), (2, 0));
        assert_eq!(fs::read_to_string(out.join("pics").join("sub").join("b.txt")).unwrap(), "world");
        assert_eq!(fs::read_to_string(out.join("a2.txt")).unwrap(), "hello");

        // delete
        op.delete_with("docs/").recursive(true).await.unwrap();
        assert!(!op.exists("docs/pics/sub/b.txt").await.unwrap());
        fs::remove_dir_all(&base).unwrap();
    }
}
