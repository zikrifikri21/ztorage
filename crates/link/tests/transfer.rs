use futures::FutureExt;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, mpsc};
use tokio_util::sync::CancellationToken;
use ztorage_link::Identity;
use ztorage_link::tls::{client_config, server_config};
use ztorage_link::transfer::{Event, Hooks, send, send_with, serve};

struct Rig {
    addr: SocketAddr,
    cfg: Arc<rustls::ClientConfig>,
    dest: PathBuf,
    src: PathBuf,
    rx: mpsc::Receiver<Event>,
    tx: mpsc::Sender<Event>,
}

fn tmp(n: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("zlink-t-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

async fn rig(name: &str, accept: bool) -> Rig {
    let (s, c) = (Identity::generate("s").unwrap(), Identity::generate("c").unwrap());
    let cfp = c.fingerprint.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (tx, rx) = mpsc::channel();
    let base = tmp(name);
    let (dest, src) = (base.join("dest"), base.join("src"));
    std::fs::create_dir_all(&dest).unwrap();
    std::fs::create_dir_all(&src).unwrap();
    let d2 = dest.clone();
    let tx2 = tx.clone();
    tokio::spawn(async move {
        let _ =
            serve(listener, server_config(&s, Arc::new(move |fp| fp == cfp)), d2, Arc::new(move |_, _| async move { accept }.boxed()), tx2)
                .await;
    });
    // the client pins the server by fingerprint, which needs the server identity: rebuild it from the listener side
    let cfg = client_config(&c, None);
    Rig { addr, cfg, dest, src, rx, tx }
}

fn data(n: usize, seed: u8) -> Vec<u8> {
    (0..n).map(|i| (i as u8).wrapping_mul(31).wrapping_add((i >> 8) as u8).wrapping_add(seed)).collect()
}

fn same(a: &Path, b: &Path) {
    let mut n = 0;
    for e in std::fs::read_dir(a).unwrap() {
        let e = e.unwrap();
        let t = b.join(e.file_name());
        if e.path().is_dir() {
            assert!(t.is_dir(), "{t:?} missing");
            same(&e.path(), &t);
        } else {
            assert_eq!(std::fs::read(e.path()).unwrap(), std::fs::read(&t).unwrap(), "{t:?} differs");
        }
        n += 1;
    }
    assert_eq!(n, std::fs::read_dir(b).unwrap().count(), "extra entries in {b:?}");
}

async fn go(r: &Rig, paths: Vec<PathBuf>, streams: usize) -> ztorage_link::Result<()> {
    send(r.addr, r.cfg.clone(), paths, streams, r.tx.clone(), CancellationToken::new()).await
}

#[tokio::test]
async fn sends_tree_and_hashes_match() {
    let r = rig("tree", true).await;
    let root = r.src.join("photos");
    std::fs::create_dir_all(root.join("a/b")).unwrap();
    std::fs::create_dir_all(root.join("empty")).unwrap();
    std::fs::write(root.join("zero.bin"), b"").unwrap();
    std::fs::write(root.join("a/small.txt"), b"hello").unwrap();
    std::fs::write(root.join("a/b/big.bin"), data(10 * 1024 * 1024 + 123, 1)).unwrap();
    let single = r.src.join("single.dat");
    std::fs::write(&single, data(5000, 9)).unwrap();
    go(&r, vec![root.clone(), single.clone()], 4).await.unwrap();
    assert_eq!(std::fs::read(r.dest.join("single.dat")).unwrap(), data(5000, 9));
    same(&root, &r.dest.join("photos"));
    assert!(!std::fs::read_dir(r.dest.join("photos/a/b")).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().contains("zpart")));
    assert!(r.rx.try_iter().any(|e| matches!(e, Event::Finished)));
}

#[tokio::test]
async fn denied_offer_writes_nothing() {
    let r = rig("deny", false).await;
    std::fs::write(r.src.join("a.txt"), b"secret").unwrap();
    let e = go(&r, vec![r.src.join("a.txt")], 4).await.unwrap_err();
    assert!(e.to_string().contains("declined"), "{e}");
    assert_eq!(std::fs::read_dir(&r.dest).unwrap().count(), 0);
}

#[tokio::test]
async fn existing_file_gets_suffix() {
    let r = rig("suffix", true).await;
    std::fs::write(r.dest.join("a.txt"), b"old").unwrap();
    std::fs::write(r.src.join("a.txt"), b"new").unwrap();
    go(&r, vec![r.src.join("a.txt")], 2).await.unwrap();
    assert_eq!(std::fs::read(r.dest.join("a.txt")).unwrap(), b"old");
    assert_eq!(std::fs::read(r.dest.join("a (2).txt")).unwrap(), b"new");
}

#[tokio::test]
async fn corrupt_chunk_is_rejected() {
    let r = rig("corrupt", true).await;
    std::fs::write(r.src.join("a.bin"), data(100_000, 3)).unwrap();
    let hooks = Arc::new(Hooks::default());
    hooks.corrupt_next.store(true, Relaxed);
    let res = send_with(r.addr, r.cfg.clone(), "t", vec![r.src.join("a.bin")], 2, r.tx.clone(), CancellationToken::new(), hooks).await;
    assert!(res.is_err());
    assert!(!r.dest.join("a.bin").exists());
}

#[tokio::test]
async fn resume_after_drop_completes() {
    let r = rig("resume", true).await;
    let big = data(20 * 1024 * 1024, 5);
    std::fs::write(r.src.join("big.bin"), &big).unwrap();
    let h1 = Arc::new(Hooks::default());
    h1.drop_after_chunks.store(2, Relaxed);
    let first = send_with(r.addr, r.cfg.clone(), "t", vec![r.src.join("big.bin")], 1, r.tx.clone(), CancellationToken::new(), h1).await;
    assert!(first.is_err());
    assert!(!r.dest.join("big.bin").exists());
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    assert!(r.dest.join("big.bin.zpart").exists(), "partial file must be kept");
    let h2 = Arc::new(Hooks::default());
    send_with(r.addr, r.cfg.clone(), "t", vec![r.src.join("big.bin")], 1, r.tx.clone(), CancellationToken::new(), h2.clone())
        .await
        .unwrap();
    assert_eq!(std::fs::read(r.dest.join("big.bin")).unwrap(), big);
    let resent = h2.sent_bytes.load(Relaxed);
    assert!(resent < 20 * 1024 * 1024 && resent > 0, "resent {resent} bytes, expected fewer than the full 20 MiB");
    assert!(!r.dest.join("big.bin.zpart").exists() && !r.dest.join("big.bin.zpart.ranges").exists());
}

#[tokio::test]
#[ignore = "slow: run manually"]
async fn hundred_thousand_small_files_finish() {
    let r = rig("many", true).await;
    let root = r.src.join("many");
    for d in 0..100 {
        std::fs::create_dir_all(root.join(format!("d{d}"))).unwrap();
        for f in 0..1000 {
            std::fs::write(root.join(format!("d{d}/f{f}.txt")), format!("{d}-{f}")).unwrap();
        }
    }
    let t = std::time::Instant::now();
    go(&r, vec![root.clone()], 4).await.unwrap();
    println!("100k files in {:?}", t.elapsed());
    assert_eq!(std::fs::read(r.dest.join("many/d99/f999.txt")).unwrap(), b"99-999");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "slow: run manually with --nocapture"]
async fn loopback_throughput_bench() {
    let r = rig("bench", true).await;
    let size = 1024 * 1024 * 1024usize;
    let chunk = data(4 * 1024 * 1024, 7);
    {
        use std::io::Write;
        let mut f = std::fs::File::create(r.src.join("big.bin")).unwrap();
        for _ in 0..size / chunk.len() {
            f.write_all(&chunk).unwrap();
        }
    }
    for streams in [1, 4, 8] {
        let _ = std::fs::remove_file(r.dest.join("big.bin"));
        for e in std::fs::read_dir(&r.dest).unwrap() {
            let _ = std::fs::remove_file(e.unwrap().path());
        }
        let t = std::time::Instant::now();
        go(&r, vec![r.src.join("big.bin")], streams).await.unwrap();
        let s = t.elapsed().as_secs_f64();
        println!("streams={streams}: {:.0} MiB/s", size as f64 / 1048576.0 / s);
    }
}

/// A Progress after the terminal event made UIs resurrect a finished transfer ("100% forever").
#[tokio::test]
async fn nothing_follows_the_terminal_event() {
    let r = rig("late", true).await;
    let f = r.src.join("x.bin");
    std::fs::write(&f, data(3 * 1024 * 1024, 5)).unwrap();
    for _ in 0..3 {
        go(&r, vec![f.clone()], 2).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(600)).await; // > 2 ticker periods
    }
    let evs: Vec<Event> = r.rx.try_iter().collect();
    let last_terminal = evs.iter().rposition(|e| matches!(e, Event::Finished)).expect("finished");
    assert!(!evs[last_terminal + 1..].iter().any(|e| matches!(e, Event::Progress { .. })), "Progress after Finished");
}
