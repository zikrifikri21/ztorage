//! Fast recursive search of a local folder: std::fs on a few threads.
//! Matches like `ztorage_core::scan`: case-insensitive name substring plus optional extensions;
//! folders match only when no extension is given; hidden files are included.
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};

const BATCH_HITS: usize = 50;
const BATCH_TIME: Duration = Duration::from_millis(250);

#[derive(Debug, Clone)]
pub struct Hit {
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    /// Unix seconds.
    pub modified: Option<i64>,
}

#[derive(Debug, Default)]
pub struct Batch {
    /// Entries looked at so far (running total).
    pub scanned: u64,
    /// Folders or entries that couldn't be read so far (running total).
    pub unreadable: u64,
    /// New matches since the previous batch.
    pub hits: Vec<Hit>,
}

#[derive(Default)]
struct Queue {
    dirs: Vec<PathBuf>,
    busy: usize,
}

/// Blocks until the walk is done or `cancel` is set; `on` runs on the calling thread.
/// `name` must already be lowercase, `exts` lowercase without the dot. Symlinks and junctions
/// can match but are never entered.
pub fn search(root: &Path, name: &str, exts: &[String], cancel: &AtomicBool, mut on: impl FnMut(Batch)) {
    let queue = Mutex::new(Queue { dirs: vec![root.to_path_buf()], busy: 0 });
    let wake = Condvar::new();
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 8);
    std::thread::scope(|s| {
        let (tx, rx) = mpsc::channel();
        for _ in 0..threads {
            let (tx, queue, wake) = (tx.clone(), &queue, &wake);
            s.spawn(move || worker(queue, wake, name, exts, cancel, tx));
        }
        drop(tx);

        let mut batch = Batch::default();
        let mut last = Instant::now();
        loop {
            match rx.recv_timeout(BATCH_TIME.saturating_sub(last.elapsed())) {
                Ok(found) => {
                    batch.scanned += found.scanned;
                    batch.unreadable += found.unreadable;
                    for hit in found.hits {
                        batch.hits.push(hit);
                        if batch.hits.len() >= BATCH_HITS {
                            flush(&mut batch, &mut on);
                            last = Instant::now();
                        }
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            if last.elapsed() >= BATCH_TIME {
                flush(&mut batch, &mut on);
                last = Instant::now();
            }
        }
        flush(&mut batch, &mut on);
    });
}

/// Sends the pending hits; the counters carry over.
fn flush(batch: &mut Batch, on: &mut impl FnMut(Batch)) {
    on(Batch { scanned: batch.scanned, unreadable: batch.unreadable, hits: std::mem::take(&mut batch.hits) });
}

fn worker(queue: &Mutex<Queue>, wake: &Condvar, name: &str, exts: &[String], cancel: &AtomicBool, tx: Sender<Batch>) {
    let mut q = queue.lock().unwrap();
    loop {
        if cancel.load(Relaxed) {
            break;
        }
        let Some(dir) = q.dirs.pop() else {
            if q.busy == 0 {
                break;
            }
            q = wake.wait(q).unwrap();
            continue;
        };
        q.busy += 1;
        drop(q);
        let mut subdirs = vec![];
        let found = read(&dir, name, exts, cancel, &mut subdirs);
        let _ = tx.send(found);
        q = queue.lock().unwrap();
        q.busy -= 1;
        q.dirs.append(&mut subdirs);
        wake.notify_all();
    }
    wake.notify_all();
}

/// One folder; its counters are deltas.
fn read(dir: &Path, name: &str, exts: &[String], cancel: &AtomicBool, subdirs: &mut Vec<PathBuf>) -> Batch {
    let mut out = Batch::default();
    let Ok(entries) = fs::read_dir(dir) else {
        out.unreadable = 1;
        return out;
    };
    for entry in entries {
        if cancel.load(Relaxed) {
            break;
        }
        let Ok((entry, kind)) = entry.and_then(|e| e.file_type().map(|t| (e, t))) else {
            out.unreadable += 1;
            continue;
        };
        out.scanned += 1;
        // False for symlinks and junctions, so loops are impossible.
        if kind.is_dir() {
            subdirs.push(entry.path());
        }
        let file_name = entry.file_name();
        let file_name = file_name.to_string_lossy();
        if !name.is_empty() && !file_name.to_lowercase().contains(name) {
            continue;
        }
        // A link to a folder counts as a folder. Only matches pay for this lookup.
        let is_dir = kind.is_dir() || (kind.is_symlink() && entry.path().is_dir());
        if !exts.is_empty() {
            let ext = file_name.rsplit_once('.').filter(|(stem, _)| !stem.is_empty()).map(|(_, x)| x.to_lowercase());
            if is_dir || !ext.is_some_and(|x| exts.contains(&x)) {
                continue;
            }
        }
        // Free on Windows (comes with the listing); one stat per match elsewhere.
        let meta = entry.metadata().ok();
        out.hits.push(Hit {
            path: entry.path(),
            is_dir,
            size: meta.as_ref().filter(|_| !is_dir).map_or(0, |m| m.len()),
            modified: meta.and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs a search and returns (scanned, unreadable, sorted relative paths).
    fn run(root: &Path, name: &str, exts: &[&str]) -> (u64, u64, Vec<String>) {
        let exts: Vec<String> = exts.iter().map(|s| s.to_string()).collect();
        let (mut scanned, mut unreadable, mut hits) = (0, 0, vec![]);
        search(root, name, &exts, &AtomicBool::new(false), |b| {
            assert!(b.hits.len() <= BATCH_HITS);
            (scanned, unreadable) = (b.scanned, b.unreadable);
            hits.extend(b.hits.iter().map(|h| h.path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/")));
        });
        hits.sort();
        (scanned, unreadable, hits)
    }

    fn temp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ztorage-search-{tag}-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn matches_names_and_extensions() {
        let d = temp("match");
        fs::create_dir_all(d.join("a/Ztorage-App")).unwrap();
        fs::write(d.join("a/Ztorage-App/ztorage.RS"), b"hi").unwrap();
        fs::write(d.join("a/.ztorage"), b"").unwrap();
        fs::write(d.join("a/other.rs"), b"").unwrap();

        let (scanned, unreadable, hits) = run(&d, "ztorage", &[]);
        assert_eq!((scanned, unreadable), (5, 0));
        assert_eq!(hits, ["a/.ztorage", "a/Ztorage-App", "a/Ztorage-App/ztorage.RS"]);
        assert_eq!(run(&d, "", &["rs"]).2, ["a/Ztorage-App/ztorage.RS", "a/other.rs"]);
        assert_eq!(run(&d, "ztorage", &["rs"]).2, ["a/Ztorage-App/ztorage.RS"]);
        assert_eq!(run(&d.join("missing"), "", &[]).1, 1);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn batches_cancels_and_skips_links() {
        let d = temp("batch");
        fs::create_dir(d.join("sub")).unwrap();
        for i in 0..120 {
            fs::write(d.join(format!("sub/f{i}")), b"").unwrap();
        }
        // A link back to the root would loop forever if followed.
        #[cfg(unix)]
        let linked = std::os::unix::fs::symlink(&d, d.join("sub/loop")).is_ok();
        #[cfg(windows)]
        let linked = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(d.join("sub").join("loop"))
            .arg(&d)
            .output()
            .is_ok_and(|o| o.status.success());

        assert_eq!(run(&d, "f", &[]).2.len(), 120);
        if linked {
            assert_eq!(run(&d, "loop", &[]), (122, 0, vec!["sub/loop".to_string()]));
            // Remove the link itself first so cleanup never walks through it.
            fs::remove_dir(d.join("sub/loop")).or_else(|_| fs::remove_file(d.join("sub/loop"))).unwrap();
        }

        let mut n = 0;
        search(&d, "", &[], &AtomicBool::new(true), |b| n += b.scanned);
        assert_eq!(n, 0);
        fs::remove_dir_all(&d).unwrap();
    }

    /// `ZTORAGE_BENCH=C:\some\folder cargo test --release -p ztorage bench_search -- --ignored --nocapture`
    #[test]
    #[ignore = "benchmark, read-only"]
    fn bench_search() {
        let root = PathBuf::from(std::env::var_os("ZTORAGE_BENCH").expect("set ZTORAGE_BENCH"));
        let start = Instant::now();
        let (scanned, unreadable, hits) = run(&root, "ztorage", &[]);
        println!("scanned {scanned}, unreadable {unreadable}, hits {} in {:?}", hits.len(), start.elapsed());
    }
}
