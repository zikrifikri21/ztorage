//! Saved connections and settings for the desktop app: a JSON file plus the OS keyring. The storage engine itself lives in
//! the `ztorage-core` crate and is re-exported here, so the rest of the app keeps using `core::...`.
use opendal::Operator;
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

pub use ztorage_core::*;

#[derive(Serialize, Deserialize, Clone)]
pub struct Conn {
    pub id: String,
    pub name: String,
    pub kind: String,   // UI preset: aws, do, s3, gdrive, dropbox, fs
    pub scheme: String, // opendal service: s3, gdrive, dropbox, fs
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

/// The folder a saved "Local folder" connection points at.
pub fn conn_root(id: &str) -> Option<PathBuf> {
    let opts: Opts = serde_json::from_str(&secret(id).ok()?.get_password().ok()?).ok()?;
    opts.get("root").map(PathBuf::from)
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
