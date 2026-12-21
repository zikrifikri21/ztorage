//! Zip compress and extract. Blocking: run on a background worker.
#![allow(dead_code)]

use chrono::{Datelike, Local, TimeZone, Timelike};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

const CANCELLED: &str = "Cancelled";

struct Item {
    path: PathBuf,
    name: String,
    dir: bool,
    size: u64,
}

fn at(path: &Path, e: impl std::fmt::Display) -> String {
    format!("{}: {e}", path.display())
}

/// Appends `path` and everything under it; symlinks (and junctions) are left out.
fn walk(path: PathBuf, name: String, skip: &Path, cancel: &AtomicBool, out: &mut Vec<Item>) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        return Err(CANCELLED.into());
    }
    let meta = fs::symlink_metadata(&path).map_err(|e| at(&path, e))?;
    let dir = meta.is_dir();
    if meta.is_symlink() || path == skip || !(dir || meta.is_file()) {
        return Ok(());
    }
    out.push(Item { path: path.clone(), name: name.clone(), dir, size: if dir { 0 } else { meta.len() } });
    if dir {
        for entry in fs::read_dir(&path).map_err(|e| at(&path, e))? {
            let entry = entry.map_err(|e| at(&path, e))?;
            let child = entry.file_name().into_string().map_err(|_| at(&entry.path(), "name is not valid Unicode"))?;
            walk(entry.path(), format!("{name}/{child}"), skip, cancel, out)?;
        }
    }
    Ok(())
}

/// `io::copy` with cancellation and progress.
fn copy(from: &mut impl Read, to: &mut impl Write, cancel: &AtomicBool, mut wrote: impl FnMut(u64)) -> Result<(), String> {
    let mut buf = vec![0; 64 * 1024];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(CANCELLED.into());
        }
        match from.read(&mut buf) {
            Ok(0) => return Ok(()),
            Ok(n) => {
                to.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                wrote(n as u64);
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// Zips `paths` (files or folders) into the new file `dest_zip`; never overwrites one.
/// A cancelled or failed run removes the partial zip. Progress is in source bytes.
pub fn compress(paths: &[PathBuf], dest_zip: &Path, cancel: &AtomicBool, mut on_progress: impl FnMut(u64, u64)) -> Result<(), String> {
    let dest = std::path::absolute(dest_zip).map_err(|e| at(dest_zip, e))?;
    let mut items = Vec::new();
    for path in paths {
        let path = std::path::absolute(path).map_err(|e| at(path, e))?;
        let name = path.file_name().and_then(|n| n.to_str()).ok_or_else(|| at(&path, "cannot be added to a zip"))?.to_owned();
        walk(path, name, &dest, cancel, &mut items)?;
    }
    let total = items.iter().map(|i| i.size).sum();

    let file = File::create_new(&dest).map_err(|e| at(&dest, e))?;
    let result = (|| {
        let mut zip = ZipWriter::new(file);
        let mut done = 0;
        on_progress(done, total);
        for item in &items {
            if cancel.load(Ordering::Relaxed) {
                return Err(CANCELLED.to_string());
            }
            let mut options = SimpleFileOptions::default().large_file(item.size >= u32::MAX.into());
            if let Some(time) = zip_time(&item.path) {
                options = options.last_modified_time(time);
            }
            if item.dir {
                zip.add_directory(item.name.as_str(), options).map_err(|e| at(&item.path, e))?;
                continue;
            }
            let mut source = File::open(&item.path).map_err(|e| at(&item.path, e))?;
            zip.start_file(item.name.as_str(), options).map_err(|e| at(&item.path, e))?;
            copy(&mut source, &mut zip, cancel, |n| {
                done += n;
                on_progress(done.min(total), total);
            })?;
        }
        zip.finish().map_err(|e| at(&dest, e))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&dest);
    }
    result
}

/// Zip stores local time.
fn zip_time(path: &Path) -> Option<zip::DateTime> {
    let t = chrono::DateTime::<Local>::from(fs::metadata(path).ok()?.modified().ok()?);
    zip::DateTime::from_date_and_time(
        u16::try_from(t.year()).ok()?,
        t.month() as u8,
        t.day() as u8,
        t.hour() as u8,
        t.minute() as u8,
        t.second() as u8,
    )
    .ok()
}

fn system_time(t: zip::DateTime) -> Option<std::time::SystemTime> {
    Local
        .with_ymd_and_hms(t.year().into(), t.month().into(), t.day().into(), t.hour().into(), t.minute().into(), t.second().into())
        .earliest()
        .map(Into::into)
}

/// The entry name as a relative path, or `None` if it could land outside the target.
fn safe_path(name: &str) -> Option<PathBuf> {
    if name.starts_with(['/', '\\']) || name.contains(['\0', ':']) {
        return None;
    }
    let mut path = PathBuf::new();
    for part in name.split(['/', '\\']) {
        if part.is_empty() || part == "." {
            continue;
        }
        // Windows drops trailing dots and spaces, so ".. " would act as "..".
        if part.trim_end_matches(['.', ' ']).is_empty() {
            return None;
        }
        path.push(part);
    }
    (!path.as_os_str().is_empty()).then_some(path)
}

/// Creates the folders of `relative` under `root`. `Ok(false)` if a file is in the way;
/// an existing link is an error because writing through it would leave `root`.
fn make_dirs(root: &Path, relative: &Path) -> Result<bool, String> {
    let mut dir = root.to_path_buf();
    for part in relative {
        dir.push(part);
        match fs::symlink_metadata(&dir) {
            Ok(m) if m.is_symlink() => return Err(at(&dir, "is a link, not extracting through it")),
            Ok(m) if m.is_dir() => {}
            Ok(_) => return Ok(false),
            Err(_) => fs::create_dir(&dir).map_err(|e| at(&dir, e))?,
        }
    }
    Ok(true)
}

/// Extracts `zip` into `dest_dir` and returns how many entries were skipped (already
/// present, or a symlink). Nothing is overwritten, and an archive with an unsafe path is
/// rejected before anything is written. Files finished before a cancel or error stay.
pub fn extract(zip: &Path, dest_dir: &Path, cancel: &AtomicBool, mut on_progress: impl FnMut(u64, u64)) -> Result<u64, String> {
    let file = File::open(zip).map_err(|e| at(zip, e))?;
    let mut archive = ZipArchive::new(file).map_err(|e| at(zip, e))?;

    let mut total: u64 = 0;
    let mut paths = Vec::with_capacity(archive.len());
    for i in 0..archive.len() {
        let entry = archive.by_index_raw(i).map_err(|e| at(zip, e))?;
        let path = safe_path(entry.name()).ok_or_else(|| format!("Unsafe path in archive: {}", entry.name()))?;
        total = total.saturating_add(entry.size());
        paths.push(path);
    }

    fs::create_dir_all(dest_dir).map_err(|e| at(dest_dir, e))?;
    let (mut done, mut skipped) = (0u64, 0u64);
    on_progress(done, total);
    for (i, path) in paths.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err(CANCELLED.into());
        }
        let mut entry = archive.by_index(i).map_err(|e| at(path, e))?;
        let out = dest_dir.join(path);
        let size = entry.size();
        let folder = if entry.is_dir() { Some(path.as_path()) } else { path.parent() };
        let room = make_dirs(dest_dir, folder.unwrap_or(Path::new("")))?;
        if entry.is_dir() {
            skipped += u64::from(!room);
            continue;
        }
        let created = if room && !entry.is_symlink() {
            match OpenOptions::new().write(true).create_new(true).open(&out) {
                Ok(f) => Some(f),
                Err(_) if fs::symlink_metadata(&out).is_ok() => None,
                Err(e) => return Err(at(&out, e)),
            }
        } else {
            None
        };
        let Some(mut target) = created else {
            skipped += 1;
            done = done.saturating_add(size);
            on_progress(done.min(total), total);
            continue;
        };
        let copied = copy(&mut entry, &mut target, cancel, |n| {
            done = done.saturating_add(n);
            on_progress(done.min(total), total);
        });
        if let Err(e) = copied {
            drop(target);
            let _ = fs::remove_file(&out);
            return Err(if e == CANCELLED { e } else { at(&out, e) });
        }
        if let Some(time) = entry.last_modified().and_then(system_time) {
            let _ = target.set_modified(time);
        }
    }
    Ok(skipped)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Tmp(PathBuf);
    impl Tmp {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("ztorage-{tag}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Tmp(dir)
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn roundtrip_and_no_overwrite() {
        let tmp = Tmp::new("zip-roundtrip");
        let src = tmp.0.join("src");
        fs::create_dir_all(src.join("empty")).unwrap();
        fs::write(src.join("a.txt"), b"hello").unwrap();
        let zip = src.join("out.zip"); // inside the source: must not include itself
        let go = AtomicBool::new(false);
        let mut last = (0, 0);
        compress(std::slice::from_ref(&src), &zip, &go, |d, t| last = (d, t)).unwrap();
        assert_eq!(last, (5, 5));
        assert!(compress(std::slice::from_ref(&src), &zip, &go, |_, _| {}).is_err());

        let out = tmp.0.join("out");
        assert_eq!(extract(&zip, &out, &go, |_, _| {}).unwrap(), 0);
        assert_eq!(fs::read(out.join("src/a.txt")).unwrap(), b"hello");
        assert!(out.join("src/empty").is_dir());
        assert!(!out.join("src/out.zip").exists());

        fs::write(out.join("src/a.txt"), b"mine").unwrap();
        assert_eq!(extract(&zip, &out, &go, |_, _| {}).unwrap(), 1);
        assert_eq!(fs::read(out.join("src/a.txt")).unwrap(), b"mine");

        let stop = AtomicBool::new(true);
        let other = tmp.0.join("cancelled.zip");
        assert!(compress(&[src], &other, &stop, |_, _| {}).is_err());
        assert!(!other.exists());
    }

    #[test]
    fn rejects_zip_slip() {
        for bad in ["../x", "a/../../x", "a\\..\\..\\x", "/x", "C:/x", "a/.. /x"] {
            assert!(safe_path(bad).is_none(), "{bad}");
        }
        let tmp = Tmp::new("zip-slip");
        let zip = tmp.0.join("evil.zip");
        let mut w = ZipWriter::new(File::create(&zip).unwrap());
        for name in ["fine.txt", "../escaped.txt"] {
            w.start_file(name, SimpleFileOptions::default()).unwrap();
            w.write_all(b"x").unwrap();
        }
        w.finish().unwrap();

        let out = tmp.0.join("out");
        assert!(extract(&zip, &out, &AtomicBool::new(false), |_, _| {}).is_err());
        assert!(!tmp.0.join("escaped.txt").exists());
        assert!(!out.join("fine.txt").exists());
    }
}
