//! Updates from GitHub Releases. Windows swaps the running exe for the new one; macOS and Linux open the release page.
use crate::app::{App, Msg, ToastKind};

// The /releases/latest redirect needs no API call, so it has no rate limit (the API allows 60 requests an hour per address).
const LATEST: &str = "https://github.com/zikrifikri21/ztorage/releases/latest";
const DOWNLOAD: &str = "https://github.com/zikrifikri21/ztorage/releases/download";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug)]
pub struct Release {
    pub version: String,
    /// The release page, for platforms that update by hand.
    pub page: String,
    /// The Windows zip.
    pub zip: String,
}

#[derive(Default, Clone)]
pub enum State {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Installing,
}

/// True when `new` is a higher x.y.z than `old` (a leading "v" and any suffix are ignored).
fn newer(new: &str, old: &str) -> bool {
    let n = |v: &str| v.trim_start_matches('v').split('.').map(|p| p.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
    n(new) > n(old)
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder().user_agent("ztorage-updater").redirect(reqwest::redirect::Policy::none()).build().map_err(|e| e.to_string())
}

async fn latest() -> Result<Option<Release>, String> {
    let res = client()?.get(LATEST).send().await.map_err(|e| e.to_string())?;
    let tag = res
        .headers()
        .get(reqwest::header::LOCATION)
        .and_then(|l| l.to_str().ok())
        .and_then(|l| l.rsplit('/').next())
        .ok_or("GitHub did not name a latest release")?;
    let version = tag.trim_start_matches('v').to_string();
    if !newer(&version, VERSION) {
        return Ok(None);
    }
    Ok(Some(Release {
        page: format!("https://github.com/zikrifikri21/ztorage/releases/tag/{tag}"),
        zip: format!("{DOWNLOAD}/{tag}/Ztorage-{version}-windows-x64.zip"),
        version,
    }))
}

/// Downloads the zip and replaces the running exe (a running exe can be renamed but not overwritten); then starts the new one.
async fn install_windows(url: String) -> Result<(), String> {
    let bytes =
        reqwest::get(&url).await.and_then(|r| r.error_for_status()).map_err(|e| e.to_string())?.bytes().await.map_err(|e| e.to_string())?;
    tokio::task::spawn_blocking(move || {
        use std::io::Read;
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
        let mut new = Vec::new();
        zip.by_name("Ztorage.exe").map_err(|e| e.to_string())?.read_to_end(&mut new).map_err(|e| e.to_string())?;
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let old = exe.with_extension("old");
        let _ = std::fs::remove_file(&old);
        let hint =
            |e: std::io::Error| format!("Couldn't replace {}: {e}. Download the update from the release page instead.", exe.display());
        std::fs::rename(&exe, &old).map_err(hint)?;
        if let Err(e) = std::fs::write(&exe, &new) {
            let _ = std::fs::rename(&old, &exe);
            return Err(hint(e));
        }
        std::process::Command::new(&exe).spawn().map(drop).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

impl App {
    /// Quiet at startup; `manual` also reports "up to date" and errors.
    pub fn check_updates(&mut self, manual: bool) {
        if matches!(self.upd, State::Checking | State::Installing) {
            return;
        }
        self.upd = State::Checking;
        let sink = self.sink();
        self.rt.spawn(async move { sink.send(Msg::Update { manual, res: latest().await }) });
    }

    pub fn install_update(&mut self, r: Release) {
        self.upd = State::Installing;
        if !cfg!(windows) {
            self.upd = State::Available(r.clone());
            if let Err(e) = open::that(&r.page) {
                self.toast(ToastKind::Error, "Couldn't open the release page", e.to_string());
            }
            return;
        }
        let (sink, url) = (self.sink(), r.zip.clone());
        self.rt.spawn(async move { sink.send(Msg::Updated { rel: r, res: install_windows(url).await }) });
    }

    pub fn on_update(&mut self, manual: bool, res: Result<Option<Release>, String>) {
        match res {
            Ok(Some(r)) => {
                if !matches!(self.upd, State::Available(_)) || manual {
                    self.toast(ToastKind::Info, "Update available", format!("Ztorage {} is ready. Install it in Settings.", r.version));
                }
                self.upd = State::Available(r);
            }
            Ok(None) => {
                self.upd = State::UpToDate;
                if manual {
                    self.toast(ToastKind::Success, "You're up to date", format!("Ztorage {VERSION} is the latest."));
                }
            }
            Err(e) => {
                self.upd = State::Idle;
                if manual {
                    self.toast(ToastKind::Error, "Couldn't check for updates", e);
                }
            }
        }
    }

    pub fn on_updated(&mut self, rel: Release, res: Result<(), String>) {
        match res {
            Ok(()) => self.ctx.send_viewport_cmd(egui::ViewportCommand::Close), // the new version is already starting
            Err(e) => {
                self.upd = State::Available(rel);
                self.toast(ToastKind::Error, "Update failed", e);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::newer;

    #[test]
    fn compares_versions_numerically() {
        assert!(newer("0.5.10", "0.5.9") && newer("v1.0.0", "0.9.9"));
        assert!(!newer("0.5.1", "0.5.1") && !newer("0.4.9", "0.5.0"));
    }
}
