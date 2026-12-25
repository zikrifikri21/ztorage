//! Transfer engine. One TLS control connection (Hello/Offer/Accept/FileDone/Done) plus N parallel TLS data
//! connections carrying 4 MiB `Chunk` frames addressed by (file, offset), so small files never wait on a round trip.
//! Nothing becomes a final file until every chunk is received and verified; until then data lives in `<name>.zpart`
//! with a `<name>.zpart.ranges` sidecar, which is what makes resume possible.
use crate::error::{LinkError, Result};
use crate::identity::{hex, random_bytes};
use crate::paths::{safe_join, unique_name_where};
use crate::tls::{peer_fingerprint, server_name};
use crate::wire::{CHUNK, FileSpec, Frame, MAX_FILES, ResumeInfo, VERSION};
use futures::future::BoxFuture;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinSet;
use tokio::time::timeout;
use tokio_rustls::{TlsAcceptor, TlsConnector};
use tokio_util::sync::CancellationToken;

pub type Sender = std::sync::mpsc::Sender<Event>;
pub type Decide = Arc<dyn Fn(&str, &[FileSpec]) -> BoxFuture<'static, bool> + Send + Sync>;
/// (client fingerprint, client name, client listener port, proof, client ip) -> our device name when accepted.
pub type PairHandler = Arc<dyn Fn(&str, &str, u16, &[u8; 32], IpAddr) -> Option<String> + Send + Sync>;

#[derive(Clone, Debug)]
pub enum Event {
    /// `id` is what `LinkNode::respond` needs; added to the plan's signature.
    Offered {
        id: u64,
        from: String,
        files: Vec<FileSpec>,
        total: u64,
    },
    Progress {
        done: u64,
        total: u64,
        file: String,
        speed_bps: u64,
    },
    FileFinished {
        file: String,
    },
    Finished,
    Failed(String),
    Cancelled,
    /// The link dropped; the transfer is not over. `attempt` counts the sender's retries (0 on the receiving side).
    Reconnecting {
        attempt: u32,
    },
}

/// Test hooks (loopback tests inject faults and count payload bytes); defaults are inert.
pub struct Hooks {
    pub corrupt_next: AtomicBool,
    pub drop_after_chunks: AtomicI64,
    pub sent_bytes: AtomicU64,
    sent_chunks: AtomicI64,
}
impl Default for Hooks {
    fn default() -> Self {
        Self {
            corrupt_next: AtomicBool::new(false),
            drop_after_chunks: AtomicI64::new(i64::MAX),
            sent_bytes: AtomicU64::new(0),
            sent_chunks: AtomicI64::new(0),
        }
    }
}

const HDR: usize = 5 + 48; // encoded Chunk frame
const IO_TIMEOUT: Duration = Duration::from_secs(15);
const STALL: Duration = Duration::from_secs(60);
/// A live receiver reports progress every 200 ms; this much silence means the link is dead (TCP alone takes many minutes to notice).
const SILENCE: Duration = Duration::from_secs(20);
/// How long a receiver keeps an interrupted transfer open for the same device to come back without asking again.
const RESUME_WINDOW: Duration = Duration::from_secs(120);

// ---------- positional file I/O ----------
#[cfg(unix)]
fn write_at(f: &File, buf: &[u8], off: u64) -> std::io::Result<()> {
    std::os::unix::fs::FileExt::write_all_at(f, buf, off)
}
#[cfg(unix)]
fn read_at(f: &File, buf: &mut [u8], off: u64) -> std::io::Result<()> {
    std::os::unix::fs::FileExt::read_exact_at(f, buf, off)
}
#[cfg(windows)]
fn write_at(f: &File, buf: &[u8], off: u64) -> std::io::Result<()> {
    use std::os::windows::fs::FileExt;
    let mut d = 0;
    while d < buf.len() {
        let n = f.seek_write(&buf[d..], off + d as u64)?;
        if n == 0 {
            return Err(std::io::ErrorKind::WriteZero.into());
        }
        d += n;
    }
    Ok(())
}
#[cfg(windows)]
fn read_at(f: &File, buf: &mut [u8], off: u64) -> std::io::Result<()> {
    use std::os::windows::fs::FileExt;
    let mut d = 0;
    while d < buf.len() {
        let n = f.seek_read(&mut buf[d..], off + d as u64)?;
        if n == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        d += n;
    }
    Ok(())
}

fn combine(hashes: &[[u8; 32]]) -> [u8; 32] {
    let mut h = blake3::Hasher::new();
    for x in hashes {
        h.update(x);
    }
    *h.finalize().as_bytes()
}
fn unhex32(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 {
        return None;
    }
    let mut a = [0u8; 32];
    for (k, b) in a.iter_mut().enumerate() {
        *b = u8::from_str_radix(s.get(2 * k..2 * k + 2)?, 16).ok()?;
    }
    Some(a)
}
fn nchunks(size: u64) -> u64 {
    size.div_ceil(CHUNK)
}
fn chunk_len(size: u64, idx: u64) -> u32 {
    (size - idx * CHUNK).min(CHUNK) as u32
}
fn join_err(e: tokio::task::JoinError) -> LinkError {
    LinkError::Other(e.to_string())
}

// ---------- progress meter ----------
struct Meter {
    done: AtomicU64,
    total: u64,
    file: Mutex<String>,
    /// unix ms of the last tick that saw new bytes; lets a failed attempt be timed to its last byte, not to the silence wait
    moved: AtomicU64,
}
fn unix_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}
impl Meter {
    /// Stops reporting the moment `stop` fires (a late Progress after Finished/Failed would resurrect a finished transfer in the UI);
    /// await the handle after cancelling to be sure nothing is still in flight.
    fn spawn_ticker(self: &Arc<Self>, ev: Sender, stop: CancellationToken) -> tokio::task::JoinHandle<()> {
        let m = self.clone();
        tokio::spawn(async move {
            let (mut last, mut speed) = (m.done.load(Relaxed), 0u64);
            let mut tick = tokio::time::interval(Duration::from_millis(200));
            loop {
                tokio::select! { _ = tick.tick() => {}, _ = stop.cancelled() => {} }
                if stop.is_cancelled() {
                    break;
                }
                let now = m.done.load(Relaxed);
                let inst = now.saturating_sub(last) * 5;
                if now != last {
                    m.moved.store(unix_ms(), Relaxed);
                }
                last = now;
                speed = if speed == 0 { inst } else { (speed * 6 + inst * 4) / 10 };
                let _ = ev.send(Event::Progress { done: now, total: m.total, file: m.file.lock().unwrap().clone(), speed_bps: speed });
            }
        })
    }
}

/// One line per attempt in `transfers.log` (set by `LinkNode::start`): who, how much, how long, how fast.
static LOG: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
pub(crate) fn set_log(p: PathBuf) {
    let _ = LOG.set(p);
}
struct Timed {
    role: &'static str,
    peer: String,
    meter: Arc<Meter>,
    from: u64,
    t0: std::time::Instant,
    t0_ms: u64,
    ok: bool,
}
impl Timed {
    fn new(role: &'static str, peer: String, meter: &Arc<Meter>) -> Self {
        Timed {
            role,
            peer,
            meter: meter.clone(),
            from: meter.done.load(Relaxed),
            t0: std::time::Instant::now(),
            t0_ms: unix_ms(),
            ok: false,
        }
    }
}
impl Drop for Timed {
    fn drop(&mut self) {
        use std::io::Write;
        let Some(p) = LOG.get() else { return };
        // a failed attempt ends at its last byte, not after the 20 s wait that noticed the drop
        let last = self.meter.moved.load(Relaxed);
        let s = if self.ok || last <= self.t0_ms { self.t0.elapsed().as_secs_f64() } else { (last - self.t0_ms) as f64 / 1000.0 };
        let b = self.meter.done.load(Relaxed).saturating_sub(self.from) as f64 / 1_048_576.0;
        let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let line = format!(
            "{at} {} {} {b:.1} MiB in {s:.2}s = {:.1} MiB/s {}\n",
            self.role,
            self.peer,
            b / s.max(0.001),
            if self.ok { "ok" } else { "failed" }
        );
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
            let _ = f.write_all(line.as_bytes());
        }
    }
}

// ---------- sender ----------
struct Entry {
    path: PathBuf,
    spec: FileSpec,
}

fn scan(paths: &[PathBuf]) -> Result<Vec<Entry>> {
    fn walk(dir: &Path, rel: &str, out: &mut Vec<Entry>) -> Result<()> {
        let mut any = false;
        let mut kids: Vec<_> = std::fs::read_dir(dir)?.filter_map(|e| e.ok()).collect();
        kids.sort_by_key(|e| e.file_name());
        for e in kids {
            let m = std::fs::symlink_metadata(e.path())?;
            let name = format!("{rel}/{}", e.file_name().to_string_lossy());
            if m.is_dir() {
                any = true;
                walk(&e.path(), &name, out)?;
            } else if m.is_file() {
                any = true;
                out.push(Entry { path: e.path(), spec: FileSpec { rel_path: name, size: m.len() } });
            }
        }
        if !any {
            out.push(Entry { path: dir.to_path_buf(), spec: FileSpec { rel_path: format!("{rel}/"), size: 0 } });
        }
        Ok(())
    }
    let mut out = vec![];
    for p in paths {
        let name = p.file_name().ok_or_else(|| LinkError::Other(format!("{} has no name", p.display())))?.to_string_lossy().to_string();
        if std::fs::metadata(p)?.is_dir() {
            walk(p, &name, &mut out)?;
        } else {
            out.push(Entry { path: p.clone(), spec: FileSpec { rel_path: name, size: std::fs::metadata(p)?.len() } });
        }
    }
    if out.is_empty() || out.len() > MAX_FILES {
        return Err(LinkError::Other(format!("nothing to send, or more than {MAX_FILES} files")));
    }
    Ok(out)
}

pub async fn connect(addr: SocketAddr, cfg: &Arc<rustls::ClientConfig>) -> Result<tokio_rustls::client::TlsStream<TcpStream>> {
    let tcp = timeout(IO_TIMEOUT, TcpStream::connect(addr)).await.map_err(|_| LinkError::Lost(format!("cannot reach {addr}")))??;
    tcp.set_nodelay(true)?;
    Ok(timeout(IO_TIMEOUT, TlsConnector::from(cfg.clone()).connect(server_name(), tcp))
        .await
        .map_err(|_| LinkError::Tls("handshake timed out".into()))??)
}

pub async fn send(
    addr: SocketAddr,
    cfg: Arc<rustls::ClientConfig>,
    paths: Vec<PathBuf>,
    streams: usize,
    ev: Sender,
    cancel: CancellationToken,
) -> Result<()> {
    send_with(addr, cfg, "", paths, streams, ev, cancel, Arc::new(Hooks::default())).await
}

/// Like `send`, with the sender's display name (shown in the receiver's consent prompt) and test hooks.
/// Emits exactly one of Finished / Failed / Cancelled.
#[allow(clippy::too_many_arguments)]
pub async fn send_with(
    addr: SocketAddr,
    cfg: Arc<rustls::ClientConfig>,
    name: &str,
    paths: Vec<PathBuf>,
    streams: usize,
    ev: Sender,
    cancel: CancellationToken,
    hooks: Arc<Hooks>,
) -> Result<()> {
    let r = tokio::select! {
        r = send_attempt(addr, cfg, name, paths, streams, &ev, &hooks) => r,
        _ = cancel.cancelled() => Err(LinkError::Cancelled),
    };
    let _ = ev.send(match &r {
        Ok(()) => Event::Finished,
        Err(LinkError::Cancelled) => Event::Cancelled,
        Err(e) => Event::Failed(e.to_string()),
    });
    r
}

/// One try, without the terminal event: `LinkNode::send` retries and reports.
pub(crate) async fn send_attempt(
    addr: SocketAddr,
    cfg: Arc<rustls::ClientConfig>,
    name: &str,
    paths: Vec<PathBuf>,
    streams: usize,
    ev: &Sender,
    hooks: &Arc<Hooks>,
) -> Result<()> {
    let entries = Arc::new(tokio::task::spawn_blocking(move || scan(&paths)).await.map_err(join_err)??);
    let specs: Vec<FileSpec> = entries.iter().map(|e| e.spec.clone()).collect();
    let total: u64 = specs.iter().map(|s| s.size).sum();
    let (mut crd, mut cwr) = tokio::io::split(connect(addr, &cfg).await?);
    let session = u64::from_le_bytes(random_bytes::<8>());
    Frame::Hello { version: VERSION, name: name.to_string() }.write(&mut cwr).await?;
    Frame::Offer { session, files: specs.clone() }.write(&mut cwr).await?;
    // the receiver is waiting for a person to press Accept, so no short timeout here
    let resume = match Frame::read(&mut crd).await? {
        Frame::Accept { resume } => resume,
        Frame::Deny { reason } => return Err(LinkError::Denied(reason)),
        f => return Err(LinkError::Protocol(format!("unexpected {f:?}"))),
    };

    // chunk tasks, minus the ranges the receiver already has
    let mut have: HashMap<u32, HashSet<u64>> = HashMap::new();
    for ResumeInfo { file, done_ranges } in resume {
        let Some(sp) = specs.get(file as usize) else { continue };
        let set = have.entry(file).or_default();
        for (s, e) in done_ranges {
            let mut off = s.div_ceil(CHUNK) * CHUNK;
            while off < sp.size && (off + CHUNK).min(sp.size) <= e {
                set.insert(off);
                off += CHUNK;
            }
        }
    }
    let mut tasks: Vec<(u32, u64, bool)> = vec![]; // (file, chunk idx, already on the receiver)
    let mut skipped_bytes = 0u64;
    for (i, sp) in specs.iter().enumerate() {
        for c in 0..nchunks(sp.size) {
            let skip = have.get(&(i as u32)).is_some_and(|s| s.contains(&(c * CHUNK)));
            if skip {
                skipped_bytes += chunk_len(sp.size, c) as u64;
            }
            tasks.push((i as u32, c, skip));
        }
    }
    let live = tasks.iter().filter(|t| !t.2).count();
    let tasks = Arc::new(tasks);
    let meter = Arc::new(Meter { done: AtomicU64::new(skipped_bytes), total, file: Mutex::new(String::new()), moved: AtomicU64::new(0) });
    let mut timed = Timed::new("send", addr.to_string(), &meter);
    let stop = CancellationToken::new();
    let ticker = meter.spawn_ticker(ev.clone(), stop.clone());
    let _stop = stop.clone().drop_guard();
    // The receiver's own progress frames drive the meter; the first frame that is not one is its verdict (a JoinSet aborts on drop).
    let mut verdict = JoinSet::new();
    let m = meter.clone();
    verdict.spawn(async move {
        loop {
            match timeout(SILENCE, Frame::read(&mut crd)).await {
                Ok(Ok(Frame::Progress { done })) => m.done.store(done, Relaxed),
                Ok(r) => break r,
                Err(_) => break Err(LinkError::Lost("connection lost: the other device stopped answering".into())),
            }
        }
    });

    let hashes = Arc::new(Mutex::new(specs.iter().map(|s| vec![[0u8; 32]; nchunks(s.size) as usize]).collect::<Vec<_>>()));
    let remaining: Arc<Vec<AtomicUsize>> = Arc::new(specs.iter().map(|s| AtomicUsize::new(nchunks(s.size) as usize)).collect());
    let next = Arc::new(AtomicUsize::new(0));
    let mut set = JoinSet::new();
    let workers = if live == 0 { 0 } else { streams.clamp(1, 16).min(tasks.len()) };
    for _ in 0..workers {
        let (cfg, tasks, entries, hashes, meter, next, hooks, remaining, ev) = (
            cfg.clone(),
            tasks.clone(),
            entries.clone(),
            hashes.clone(),
            meter.clone(),
            next.clone(),
            hooks.clone(),
            remaining.clone(),
            ev.clone(),
        );
        set.spawn(async move {
            let mut c = connect(addr, &cfg).await?;
            Frame::Join { session }.write(&mut c).await?;
            loop {
                let i = next.fetch_add(1, Relaxed);
                let Some(&(file, idx, skip)) = tasks.get(i) else { break };
                let e = &entries[file as usize];
                let (off, len) = (idx * CHUNK, chunk_len(e.spec.size, idx));
                let path = e.path.clone();
                let corrupt = !skip && hooks.corrupt_next.swap(false, Relaxed);
                let (buf, hash) = tokio::task::spawn_blocking(move || -> Result<(Vec<u8>, [u8; 32])> {
                    let mut buf = vec![0u8; HDR + len as usize];
                    read_at(&File::open(path)?, &mut buf[HDR..], off)?;
                    let hash = *blake3::hash(&buf[HDR..]).as_bytes();
                    if !skip {
                        buf[..HDR].copy_from_slice(&Frame::Chunk { file, offset: off, len, hash }.encode()?);
                        if corrupt {
                            buf[HDR] ^= 0xff;
                        }
                    }
                    Ok((buf, hash))
                })
                .await
                .map_err(join_err)??;
                hashes.lock().unwrap()[file as usize][idx as usize] = hash;
                if !skip {
                    if hooks.sent_chunks.fetch_add(1, Relaxed) >= hooks.drop_after_chunks.load(Relaxed) {
                        return Err(LinkError::Lost("connection dropped (test hook)".into()));
                    }
                    c.write_all(&buf).await?;
                    hooks.sent_bytes.fetch_add(len as u64, Relaxed);
                    *meter.file.lock().unwrap() = e.spec.rel_path.clone();
                }
                if remaining[file as usize].fetch_sub(1, Relaxed) == 1 && !skip {
                    let _ = ev.send(Event::FileFinished { file: e.spec.rel_path.clone() });
                }
            }
            c.flush().await?;
            c.shutdown().await.ok();
            // Closing with unread TLS tickets in the socket makes Windows send RST and drop the receiver's buffered data; drain until it closes.
            let _ = timeout(IO_TIMEOUT, tokio::io::copy(&mut c, &mut tokio::io::sink())).await;
            Ok::<(), LinkError>(())
        });
    }
    loop {
        tokio::select! {
            r = set.join_next() => match r {
                Some(r) => r.map_err(join_err)??,
                None => break,
            },
            // the receiver ended the conversation before we finished sending: refusal, failure or silence
            Some(v) = verdict.join_next() => return Err(reply_err(v.map_err(join_err)?)),
        }
    }

    let mut out = vec![];
    for (i, hs) in hashes.lock().unwrap().iter().enumerate() {
        out.extend(Frame::FileDone { file: i as u32, hash: combine(hs) }.encode()?);
    }
    out.extend(Frame::Done.encode()?);
    cwr.write_all(&out).await?;
    cwr.flush().await?;
    let reply = verdict.join_next().await.ok_or_else(|| LinkError::Other("lost the receiver's reply".into()))?.map_err(join_err)?;
    stop.cancel();
    let _ = ticker.await; // no Progress may follow the terminal event
    match reply {
        Ok(Frame::Done) => {
            timed.ok = true;
            Ok(())
        }
        r => Err(reply_err(r)),
    }
}

/// What the receiver's last word on the control connection means for the sender.
fn reply_err(r: Result<Frame>) -> LinkError {
    match r {
        Ok(Frame::Deny { reason }) => LinkError::Denied(reason),
        Ok(Frame::Cancel) => LinkError::Cancelled,
        Ok(f) => LinkError::Protocol(format!("unexpected {f:?}")),
        Err(e) => e,
    }
}

// ---------- receiver ----------
struct RFile {
    spec: FileSpec,
    fin: PathBuf,
    part: PathBuf,
    side: PathBuf,
    hashes: Mutex<Vec<Option<[u8; 32]>>>,
}
impl RFile {
    fn is_dir(&self) -> bool {
        self.spec.rel_path.ends_with('/')
    }
}
struct Session {
    peer: String,
    files: Vec<RFile>,
    remaining: AtomicU64,
    failed: Mutex<Option<String>>,
    meter: Arc<Meter>,
}
impl Session {
    fn fail(&self, m: String) {
        self.failed.lock().unwrap().get_or_insert(m);
    }
}

pub struct Server {
    dest: Arc<Mutex<PathBuf>>,
    decide: Decide,
    ev: Sender,
    trusted: Arc<dyn Fn(&str) -> bool + Send + Sync>,
    pair: Option<PairHandler>,
    sessions: Mutex<HashMap<u64, Arc<Session>>>,
    /// Transfers whose link dropped: peer fingerprint -> (what was offered, when). The same device offering the same files again
    /// within RESUME_WINDOW continues without a new consent prompt.
    interrupted: Mutex<HashMap<String, (Vec<FileSpec>, tokio::time::Instant)>>,
}

pub async fn serve(listener: TcpListener, cfg: Arc<rustls::ServerConfig>, dest: PathBuf, decide: Decide, ev: Sender) -> Result<()> {
    Server::new(Arc::new(Mutex::new(dest)), decide, ev, Arc::new(|_| true), None).run(listener, cfg).await
}

impl Server {
    /// `trusted` gates transfers (the TLS layer may admit unknown peers during pairing); `pair` answers `Pair` frames.
    pub fn new(
        dest: Arc<Mutex<PathBuf>>,
        decide: Decide,
        ev: Sender,
        trusted: Arc<dyn Fn(&str) -> bool + Send + Sync>,
        pair: Option<PairHandler>,
    ) -> Arc<Self> {
        Arc::new(Self { dest, decide, ev, trusted, pair, sessions: Mutex::new(HashMap::new()), interrupted: Mutex::new(HashMap::new()) })
    }

    pub async fn run(self: Arc<Self>, listener: TcpListener, cfg: Arc<rustls::ServerConfig>) -> Result<()> {
        let acceptor = TlsAcceptor::from(cfg);
        loop {
            let (tcp, remote) = listener.accept().await?;
            let (me, acc) = (self.clone(), acceptor.clone());
            tokio::spawn(async move {
                if let Err(e) = me.conn(tcp, remote, acc).await
                    && !matches!(e, LinkError::Io(_) | LinkError::Tls(_))
                {
                    let _ = me.ev.send(Event::Failed(e.to_string()));
                }
            });
        }
    }

    async fn conn(self: &Arc<Self>, tcp: TcpStream, remote: SocketAddr, acc: TlsAcceptor) -> Result<()> {
        tcp.set_nodelay(true)?;
        let mut tls = timeout(IO_TIMEOUT, acc.accept(tcp)).await.map_err(|_| LinkError::Tls("handshake timed out".into()))??;
        let fp =
            tls.get_ref().1.peer_certificates().and_then(peer_fingerprint).ok_or_else(|| LinkError::Tls("no client certificate".into()))?;
        // before consent only one tiny bounded frame is parsed
        let first = timeout(IO_TIMEOUT, Frame::read(&mut tls)).await.map_err(|_| LinkError::Protocol("first frame timed out".into()))??;
        if let Frame::Pair { name, port, proof } = first {
            match self.pair.as_ref().and_then(|h| h(&fp, &name, port, &proof, remote.ip())) {
                Some(n) => Frame::PairOk { name: n }.write(&mut tls).await?,
                None => Frame::Deny { reason: "pairing refused".into() }.write(&mut tls).await?,
            }
            let _ = tls.shutdown().await;
            return Ok(());
        }
        if !(self.trusted)(&fp) {
            Frame::Deny { reason: "device not paired".into() }.write(&mut tls).await?;
            return Ok(());
        }
        match first {
            Frame::Join { session } => {
                let s = self
                    .sessions
                    .lock()
                    .unwrap()
                    .get(&session)
                    .cloned()
                    .filter(|s| s.peer == fp)
                    .ok_or_else(|| LinkError::Protocol("unknown session".into()))?;
                self.data(tls, s).await
            }
            Frame::Hello { version, name } => {
                if version != VERSION {
                    Frame::Deny { reason: "incompatible version".into() }.write(&mut tls).await?;
                    return Err(LinkError::Protocol("incompatible version".into()));
                }
                self.control(tls, fp, name).await
            }
            f => Err(LinkError::Protocol(format!("unexpected first frame {f:?}"))),
        }
    }

    async fn control<S: AsyncRead + AsyncWrite + Unpin + Send + 'static>(
        self: &Arc<Self>,
        mut tls: S,
        fp: String,
        name: String,
    ) -> Result<()> {
        let (session, specs) =
            match timeout(IO_TIMEOUT, Frame::read(&mut tls)).await.map_err(|_| LinkError::Protocol("offer timed out".into()))?? {
                Frame::Offer { session, files } => (session, files),
                f => return Err(LinkError::Protocol(format!("expected offer, got {f:?}"))),
            };
        let dest = self.dest.lock().unwrap().clone();
        let files = match prepare(&dest, &specs) {
            Ok(f) => f,
            Err(e) => {
                Frame::Deny { reason: e.to_string() }.write(&mut tls).await?;
                return Err(e);
            }
        };
        // the same device coming back with the same files continues what it was doing: no second prompt, same transfer on screen
        let again = {
            let live = self.sessions.lock().unwrap().values().any(|s| s.peer == fp && s.files.iter().map(|f| &f.spec).eq(specs.iter()));
            let cut = self.interrupted.lock().unwrap().remove(&fp).is_some_and(|(sp, t)| sp == specs && t.elapsed() < RESUME_WINDOW);
            live || cut
        };
        if !again && !(self.decide)(&name, &specs).await {
            Frame::Deny { reason: "declined".into() }.write(&mut tls).await?;
            return Ok(());
        }
        // consent given: from here on we may touch the disk
        let total: u64 = specs.iter().map(|s| s.size).sum();
        let (files, resume, have) = match tokio::task::spawn_blocking(move || materialize(files)).await.map_err(join_err)? {
            Ok(x) => x,
            Err(e) => {
                Frame::Deny { reason: e.to_string() }.write(&mut tls).await?;
                let _ = self.ev.send(Event::Failed(e.to_string()));
                return Ok(());
            }
        };
        let all: u64 = files.iter().map(|f| nchunks(f.spec.size)).sum();
        let meter = Arc::new(Meter { done: AtomicU64::new(have), total, file: Mutex::new(String::new()), moved: AtomicU64::new(0) });
        let remaining = all - resume.iter().map(|r| r.done_ranges.len() as u64).sum::<u64>();
        let s = Arc::new(Session {
            peer: fp.clone(),
            files,
            remaining: AtomicU64::new(remaining),
            failed: Mutex::new(None),
            meter: meter.clone(),
        });
        self.sessions.lock().unwrap().insert(session, s.clone());
        let mut timed = Timed::new("recv", fp[..8.min(fp.len())].to_string(), &meter);
        let stop = CancellationToken::new();
        let ticker = meter.spawn_ticker(self.ev.clone(), stop.clone());
        let _stop = stop.clone().drop_guard();
        let (mut rd, wr) = tokio::io::split(tls);
        let wr = Arc::new(tokio::sync::Mutex::new(wr));
        let r = self.drive(&mut rd, &wr, &s, resume).await;
        stop.cancel();
        let _ = ticker.await; // no Progress may follow the terminal event
        let others = {
            let mut sessions = self.sessions.lock().unwrap();
            sessions.remove(&session);
            sessions.values().any(|o| o.peer == fp) // a retry already took over: this one dying is not news
        };
        match r {
            Ok(()) => {
                timed.ok = true;
                let _ = self.ev.send(Event::Finished);
            }
            Err(LinkError::Cancelled) => {
                let _ = self.ev.send(Event::Cancelled);
            }
            Err(LinkError::Lost(m)) => {
                if !others {
                    self.interrupted_by(fp, specs, m);
                }
            }
            Err(e) => {
                let _ = Frame::Deny { reason: e.to_string() }.write(&mut *wr.lock().await).await;
                let _ = self.ev.send(Event::Failed(e.to_string()));
            }
        }
        Ok(())
    }

    /// The link dropped mid-transfer: keep the partial data and the screen, and give the sender RESUME_WINDOW to come back.
    fn interrupted_by(self: &Arc<Self>, fp: String, specs: Vec<FileSpec>, why: String) {
        let at = tokio::time::Instant::now();
        self.interrupted.lock().unwrap().insert(fp.clone(), (specs, at));
        let _ = self.ev.send(Event::Reconnecting { attempt: 0 });
        let me = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(RESUME_WINDOW).await;
            let mut m = me.interrupted.lock().unwrap();
            if m.get(&fp).is_some_and(|e| e.1 == at) {
                m.remove(&fp);
                let _ = me.ev.send(Event::Failed(why));
            }
        });
    }

    async fn drive<R, W>(&self, rd: &mut R, wr: &Arc<tokio::sync::Mutex<W>>, s: &Arc<Session>, resume: Vec<ResumeInfo>) -> Result<()>
    where
        R: AsyncRead + Unpin,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        Frame::Accept { resume }.write(&mut *wr.lock().await).await?;
        // Tell the sender what is really on disk, and notice a sender that went quiet (no reset arrives when Wi-Fi just vanishes).
        let (rstop, lost) = (CancellationToken::new(), CancellationToken::new());
        let _rstop = rstop.clone().drop_guard();
        let reporter = {
            let (m, wr, rstop, lost) = (s.meter.clone(), wr.clone(), rstop.clone(), lost.clone());
            tokio::spawn(async move {
                let mut tick = tokio::time::interval(Duration::from_millis(200));
                let (mut last, mut since) = (u64::MAX, tokio::time::Instant::now());
                loop {
                    tokio::select! { _ = tick.tick() => {}, _ = rstop.cancelled() => break }
                    let done = m.done.load(Relaxed);
                    if done != last {
                        (last, since) = (done, tokio::time::Instant::now());
                    } else if since.elapsed() > SILENCE {
                        lost.cancel();
                        break;
                    }
                    if (Frame::Progress { done }).write(&mut *wr.lock().await).await.is_err() {
                        break;
                    }
                }
            })
        };
        let mut expect: Vec<Option<[u8; 32]>> = vec![None; s.files.len()];
        loop {
            let f = tokio::select! {
                f = Frame::read(rd) => f.map_err(|e| match e {
                    LinkError::Io(_) => LinkError::Lost("Connection lost; partial data is kept so the transfer can resume.".into()),
                    e => e,
                }),
                _ = lost.cancelled() => Err(LinkError::Lost("Connection lost; partial data is kept so the transfer can resume.".into())),
            };
            match f? {
                Frame::FileDone { file, hash } => {
                    *expect.get_mut(file as usize).ok_or_else(|| LinkError::Protocol("bad file index".into()))? = Some(hash)
                }
                Frame::Cancel => return Err(LinkError::Cancelled),
                Frame::Done => break,
                f => return Err(LinkError::Protocol(format!("unexpected {f:?}"))),
            }
            if let Some(m) = s.failed.lock().unwrap().clone() {
                return Err(LinkError::Other(m));
            }
        }
        // the control connection can finish before the last data chunks are written
        let (mut last, mut since) = (s.meter.done.load(Relaxed), tokio::time::Instant::now());
        while s.remaining.load(Relaxed) > 0 {
            if let Some(m) = s.failed.lock().unwrap().clone() {
                return Err(LinkError::Other(m));
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
            let now = s.meter.done.load(Relaxed);
            if now != last {
                (last, since) = (now, tokio::time::Instant::now());
            } else if since.elapsed() > STALL {
                return Err(LinkError::Other("transfer stalled".into()));
            }
        }
        if let Some(m) = s.failed.lock().unwrap().clone() {
            return Err(LinkError::Other(m));
        }
        let (s2, ev) = (s.clone(), self.ev.clone());
        tokio::task::spawn_blocking(move || finalize(&s2, &expect, &ev)).await.map_err(join_err)??;
        rstop.cancel();
        let _ = reporter.await;
        Frame::Done.write(&mut *wr.lock().await).await?;
        Ok(())
    }

    async fn data<S: AsyncRead + AsyncWrite + Unpin>(&self, mut tls: S, s: Arc<Session>) -> Result<()> {
        let mut pending: Option<tokio::task::JoinHandle<()>> = None;
        let r: Result<()> = async {
            loop {
                let f = match Frame::read(&mut tls).await {
                    Ok(f) => f,
                    Err(LinkError::Io(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
                    Err(e) => return Err(e),
                };
                let Frame::Chunk { file, offset, len, hash } = f else { return Err(LinkError::Protocol("expected chunk".into())) };
                let rf = s.files.get(file as usize).ok_or_else(|| LinkError::Protocol("bad file index".into()))?;
                let size = rf.spec.size;
                if rf.is_dir() || offset % CHUNK != 0 || offset >= size || len != chunk_len(size, offset / CHUNK) {
                    return Err(LinkError::Protocol("bad chunk bounds".into()));
                }
                let mut buf = vec![0u8; len as usize];
                tls.read_exact(&mut buf).await?;
                if *blake3::hash(&buf).as_bytes() != hash {
                    s.fail("a chunk failed its integrity check".into());
                    return Err(LinkError::Protocol("chunk hash mismatch".into()));
                }
                // one write in flight per connection: keep reading the network while the disk works
                if let Some(p) = pending.take() {
                    p.await.ok();
                }
                let s2 = s.clone();
                pending = Some(tokio::task::spawn_blocking(move || {
                    let rf = &s2.files[file as usize];
                    let idx = (offset / CHUNK) as usize;
                    if rf.hashes.lock().unwrap()[idx].is_some() {
                        return;
                    }
                    match write_chunk(rf, offset, &buf, &hash) {
                        Ok(()) => {
                            rf.hashes.lock().unwrap()[idx] = Some(hash);
                            *s2.meter.file.lock().unwrap() = rf.spec.rel_path.clone();
                            s2.meter.done.fetch_add(buf.len() as u64, Relaxed);
                            s2.remaining.fetch_sub(1, Relaxed);
                        }
                        Err(e) => s2.fail(format!("cannot write {}: {e}", rf.spec.rel_path)),
                    }
                }));
            }
            Ok(())
        }
        .await;
        if let Some(p) = pending.take() {
            p.await.ok();
        }
        r
    }
}

fn write_chunk(rf: &RFile, offset: u64, buf: &[u8], hash: &[u8; 32]) -> std::io::Result<()> {
    let multi = rf.spec.size > CHUNK;
    let f = std::fs::OpenOptions::new().write(true).create(true).truncate(false).open(&rf.part)?;
    if multi && f.metadata()?.len() != rf.spec.size {
        f.set_len(rf.spec.size)?;
    }
    write_at(&f, buf, offset)?;
    if multi {
        use std::io::Write;
        writeln!(std::fs::OpenOptions::new().append(true).create(true).open(&rf.side)?, "{} {}", offset / CHUNK, hex(hash))?;
    }
    Ok(())
}

/// Validate the offer and decide final names. Touches no disk state besides existence checks.
fn prepare(dest: &Path, specs: &[FileSpec]) -> Result<Vec<RFile>> {
    if specs.is_empty() || specs.len() > MAX_FILES {
        return Err(LinkError::Protocol("bad file count".into()));
    }
    let mut used: HashSet<PathBuf> = HashSet::new();
    let mut out = Vec::with_capacity(specs.len());
    let mut total = 0u64;
    for sp in specs {
        total = total.checked_add(sp.size).ok_or_else(|| LinkError::Protocol("size overflow".into()))?;
        let is_dir = sp.rel_path.ends_with('/');
        if is_dir && sp.size != 0 {
            return Err(LinkError::Protocol("directory with size".into()));
        }
        let joined = safe_join(dest, &sp.rel_path)?;
        let fin = if is_dir {
            joined
        } else {
            let (dir, name) = (joined.parent().unwrap_or(dest).to_path_buf(), joined.file_name().unwrap().to_string_lossy().to_string());
            unique_name_where(&dir, &name, |p| p.exists() || used.contains(p))
        };
        used.insert(fin.clone());
        let (mut part, mut side) = (fin.clone().into_os_string(), fin.clone().into_os_string());
        part.push(".zpart");
        side.push(".zpart.ranges");
        out.push(RFile {
            hashes: Mutex::new(vec![None; nchunks(sp.size) as usize]),
            spec: sp.clone(),
            fin,
            part: part.into(),
            side: side.into(),
        });
    }
    Ok(out)
}

/// Create folders and read back what an earlier interrupted attempt already stored.
fn materialize(files: Vec<RFile>) -> Result<(Vec<RFile>, Vec<ResumeInfo>, u64)> {
    let mut resume = vec![];
    let mut have = 0u64;
    let mut made: HashSet<PathBuf> = HashSet::new();
    for (i, f) in files.iter().enumerate() {
        let dir = if f.is_dir() { f.fin.clone() } else { f.fin.parent().unwrap().to_path_buf() };
        if made.insert(dir.clone()) {
            std::fs::create_dir_all(&dir)?;
        }
        let size = f.spec.size;
        if size == 0 {
            continue;
        }
        let mut hs = f.hashes.lock().unwrap();
        let partlen = std::fs::metadata(&f.part).map(|m| m.len()).ok();
        if size <= CHUNK {
            // a single-chunk .zpart is only ever written whole, so a full-length file is a verified chunk
            if partlen == Some(size) {
                let mut b = vec![0u8; size as usize];
                if read_at(&File::open(&f.part)?, &mut b, 0).is_ok() {
                    hs[0] = Some(*blake3::hash(&b).as_bytes());
                }
            }
        } else if partlen == Some(size) {
            for l in std::fs::read_to_string(&f.side).unwrap_or_default().lines() {
                let mut it = l.split(' ');
                if let (Some(Ok(idx)), Some(h)) = (it.next().map(str::parse::<usize>), it.next().and_then(unhex32))
                    && idx < hs.len()
                {
                    hs[idx] = Some(h);
                }
            }
        }
        let ranges: Vec<(u64, u64)> = hs
            .iter()
            .enumerate()
            .filter(|(_, h)| h.is_some())
            .map(|(c, _)| (c as u64 * CHUNK, c as u64 * CHUNK + chunk_len(size, c as u64) as u64))
            .collect();
        if ranges.is_empty() {
            let _ = std::fs::remove_file(&f.part);
            let _ = std::fs::remove_file(&f.side);
        } else {
            have += ranges.iter().map(|r| r.1 - r.0).sum::<u64>();
            resume.push(ResumeInfo { file: i as u32, done_ranges: ranges });
        }
    }
    Ok((files, resume, have))
}

/// Verify every file against the sender's whole-file digest, then (and only then) rename everything into place.
fn finalize(s: &Session, expect: &[Option<[u8; 32]>], ev: &Sender) -> Result<()> {
    for (i, f) in s.files.iter().enumerate() {
        if f.is_dir() || f.spec.size == 0 {
            continue;
        }
        let hs: Option<Vec<[u8; 32]>> = f.hashes.lock().unwrap().iter().cloned().collect();
        if !hs.is_some_and(|h| Some(combine(&h)) == expect[i]) {
            let _ = std::fs::remove_file(&f.part);
            let _ = std::fs::remove_file(&f.side);
            return Err(LinkError::Protocol(format!("{} failed verification", f.spec.rel_path)));
        }
    }
    for f in &s.files {
        if f.is_dir() {
            continue;
        }
        if f.spec.size == 0 {
            File::create(&f.fin)?;
        } else {
            std::fs::rename(&f.part, &f.fin)?;
            let _ = std::fs::remove_file(&f.side);
        }
        let _ = ev.send(Event::FileFinished { file: f.spec.rel_path.clone() });
    }
    Ok(())
}
