//! Drives, the user's known folders and the recycle bin.
#![allow(dead_code)]

use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct Drive {
    pub root: PathBuf,
    /// Volume name, or the kind of drive ("Local Disk", "USB Drive", ...). Never includes the letter.
    pub label: String,
    /// Bytes; 0 when unknown (unreachable network drive, non-Windows).
    pub total: u64,
    pub free: u64,
    pub removable: bool,
}

/// May block up to ~1 s on a dead network drive, so don't call it every frame.
#[cfg(windows)]
pub fn drives() -> Vec<Drive> {
    use std::sync::mpsc;
    use std::time::{Duration, Instant};
    use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    use windows::core::HSTRING;

    // Values of the DRIVE_* constants, which live behind a feature we don't enable.
    const REMOVABLE: u32 = 2;
    const REMOTE: u32 = 4;
    const CDROM: u32 = 5;

    let mask = unsafe { GetLogicalDrives() };
    // One thread per drive: a sleeping or disconnected one must not stall the others.
    // ponytail: a hung query leaves its thread behind until Windows gives up; cache the list if this gets polled.
    let pending: Vec<_> = (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| {
            let root = format!("{}:\\", (b'A' + i) as char);
            let kind = unsafe { GetDriveTypeW(&HSTRING::from(root.as_str())) };
            let (tx, rx) = mpsc::channel();
            let r = root.clone();
            std::thread::spawn(move || tx.send(volume(&r)));
            (root, kind, rx)
        })
        .collect();

    let deadline = Instant::now() + Duration::from_secs(1);
    pending
        .into_iter()
        .filter_map(|(root, kind, rx)| {
            let (label, total, free) = match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(Some(v)) => v,
                // Empty card reader or optical drive: hide it, like Explorer does.
                Ok(None) if kind == REMOVABLE || kind == CDROM => return None,
                _ => Default::default(),
            };
            let label = if !label.is_empty() {
                label
            } else {
                match kind {
                    REMOVABLE => "USB Drive",
                    REMOTE => "Network Drive",
                    CDROM => "CD Drive",
                    _ => "Local Disk",
                }
                .to_string()
            };
            Some(Drive { root: root.into(), label, total, free, removable: kind == REMOVABLE || kind == CDROM })
        })
        .collect()
}

/// (volume name, total, free) or None when there is no readable volume.
#[cfg(windows)]
fn volume(root: &str) -> Option<(String, u64, u64)> {
    use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetVolumeInformationW};
    use windows::core::HSTRING;

    // Declared here so we don't need the Win32_System_Diagnostics_Debug feature.
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetThreadErrorMode(mode: u32, old: *mut u32) -> i32;
    }
    const SEM_FAILCRITICALERRORS: u32 = 1;

    let root = HSTRING::from(root);
    let mut name = [0u16; 261];
    let (mut total, mut free) = (0u64, 0u64);
    unsafe {
        // No "insert a disk" dialog. Per thread, and this thread ends right after.
        SetThreadErrorMode(SEM_FAILCRITICALERRORS, std::ptr::null_mut());
        GetVolumeInformationW(&root, Some(&mut name), None, None, None, None).ok()?;
        // `free` is what this user may use (quotas), same as Explorer.
        let _ = GetDiskFreeSpaceExW(&root, Some(&mut free), Some(&mut total), None);
    }
    let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
    Some((String::from_utf16_lossy(&name[..len]), total, free))
}

/// "/" plus mounted volumes. ponytail: no sizes (needs statvfs, i.e. a libc dependency).
#[cfg(not(windows))]
pub fn drives() -> Vec<Drive> {
    let drive = |root: PathBuf, label: String, removable| Drive { root, label, total: 0, free: 0, removable };
    let mut out = vec![drive("/".into(), "File System".into(), false)];
    let user = std::env::var("USER").unwrap_or_default();
    for base in ["/Volumes".to_string(), format!("/media/{user}"), format!("/run/media/{user}")] {
        for e in std::fs::read_dir(base).into_iter().flatten().flatten() {
            // macOS links the boot volume into /Volumes; "/" already covers it.
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                out.push(drive(e.path(), e.file_name().to_string_lossy().into_owned(), true));
            }
        }
    }
    out
}

/// (display name, path) of the folders that exist on this computer.
pub fn known_folders() -> Vec<(String, PathBuf)> {
    [
        ("Desktop", dirs::desktop_dir()),
        ("Downloads", dirs::download_dir()),
        ("Documents", dirs::document_dir()),
        ("Pictures", dirs::picture_dir()),
        ("Music", dirs::audio_dir()),
        ("Videos", dirs::video_dir()),
        ("Home", dirs::home_dir()),
    ]
    .into_iter()
    .filter_map(|(name, path)| Some((name.to_string(), path.filter(|p| p.is_dir())?)))
    .collect()
}

/// Moves files and folders to the recycle bin. What can't be recycled stays where it is and is
/// reported as an error; nothing is deleted permanently. Blocks, so call it off the UI thread.
pub fn recycle(paths: &[PathBuf]) -> Result<(), String> {
    trash::delete_all(paths).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_drives_and_folders() {
        let d = drives();
        assert!(!d.is_empty());
        assert!(d.iter().all(|d| !d.label.is_empty() && d.free <= d.total));
        assert!(known_folders().iter().all(|(n, p)| !n.is_empty() && p.is_dir()));
    }

    #[test]
    #[ignore = "puts a small file in the real recycle bin"]
    fn recycles_a_temp_file() {
        let f = std::env::temp_dir().join(format!("ztorage-recycle-test-{}.txt", std::process::id()));
        std::fs::write(&f, b"x").unwrap();
        recycle(std::slice::from_ref(&f)).unwrap();
        assert!(!f.exists());
    }
}
