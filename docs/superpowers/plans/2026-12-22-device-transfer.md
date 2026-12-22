# Device Transfer ("Ztorage Link") Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Two-way local file transfer between any pair of Ztorage devices (desktop/desktop, desktop/Android, Android/Android) over Wi-Fi LAN, with pinned-certificate security, consent, resume and parallel streams (Phase 1 of the spec).

**Architecture:** A new crate `crates/link` (no OpenDAL, no cloud) holds identity, trust store, wire format, TLS, transfer engine, pairing and discovery behind one `LinkNode` API. Desktop uses it directly; Android uses it through `crates/ffi` (UniFFI). The Android send/receive screen is the recoloured `UI-Transfer.html` hosted in a `WebView` driven by real progress events; the desktop gets a "Devices" page.

**Tech Stack:** Rust 2024, tokio, `tokio-rustls`/`rustls` (ring provider), `rcgen`, `blake3`, `mdns-sd`, `qrcode`, egui 0.38, Kotlin/Compose + WebView.

**Spec:** `docs/superpowers/specs/2026-12-22-device-transfer-design.md`

## Global Constraints
- Local files only; `crates/link` must not depend on `opendal`, `reqwest` or `ztorage-core`.
- TLS 1.3 only, mutual auth, peer identity = SHA-256 fingerprint of its self-signed certificate (hex, lowercase); no CA.
- Chunk size 4 MiB; default 4 parallel data streams; integrity BLAKE3; header ≤ 1 KiB, offer ≤ 4 MiB; names/paths ≤ 255 bytes per component, ≤ 100 000 files per offer.
- Receiver writes `<name>.zpart` and renames only after hash verification; nothing is written before `ACCEPT`.
- Reject `..`, absolute paths, drive letters, reserved Windows names, and NUL in any received path.
- Default listener port 53420 (TCP); mDNS service `_ztorage-link._tcp.local.`.
- Android profile keeps `panic = "unwind"`; new FFI types use the existing `ZError`/`Res` pattern.

## Review Focus
- Receiver disk fills or write fails mid-transfer → clean error, `.zpart` kept for resume, no rename.
- Connection drops mid-chunk / network switch → resume continues from completed ranges, no duplicate or truncated final file.
- Duplicate file names in one offer, or an existing file at the destination → never overwrite silently (suffix ` (2)`).
- Peer with changed/unknown certificate (after pairing) → connection refused, user told "device identity changed".
- Zero-byte files, empty folders, and a 100 000-small-file offer → correct result and no per-file round trip stall.

---

### Task 1: `link` crate, identity and trust store
**Files:** Create `crates/link/Cargo.toml`, `crates/link/src/lib.rs`, `crates/link/src/identity.rs`; Modify root `Cargo.toml` (workspace member).
**Interfaces:**
- Produces: `pub struct Identity { pub cert_der: Vec<u8>, pub key_der: Vec<u8>, pub fingerprint: String }`; `Identity::generate(device_name: &str) -> Result<Identity, LinkError>`; `Identity::load_or_create(dir: &Path, device_name: &str) -> Result<Identity, LinkError>`; `pub struct TrustStore`; `TrustStore::open(dir: &Path) -> Result<Self, LinkError>`, `add(&mut self, fp: &str, name: &str)`, `contains(&self, fp: &str) -> bool`, `remove`, `list() -> Vec<Peer>`; `pub struct Peer { pub fingerprint: String, pub name: String }`; `pub enum LinkError` (thiserror-free, `Display`).
- [ ] Step 1: test `identity_is_stable_across_reload` (create in temp dir, reload, same fingerprint, fingerprint is 64 lowercase hex chars) and `trust_store_persists` (add, reopen, `contains` true, `remove` then false).
- [ ] Step 2: run `cargo test -p ztorage-link` → fails (crate missing).
- [ ] Step 3: implement with `rcgen` (ECDSA P-256 self-signed, CN = device name) and a JSON file for the trust store; fingerprint = SHA-256 of `cert_der` (`sha2`).
- [ ] Step 4: run tests → pass. Commit `add link crate with identity and trust store`.

### Task 2: Wire format and path safety
**Files:** Create `crates/link/src/wire.rs`, `crates/link/src/paths.rs`.
**Interfaces:**
- Produces: `pub struct FileSpec { pub rel_path: String, pub size: u64 }`; `pub enum Frame { Hello{version:u8, name:String}, Offer{files:Vec<FileSpec>}, Accept{resume:Vec<ResumeInfo>}, Deny{reason:String}, Chunk{file:u32, offset:u64, len:u32, hash:[u8;32]}, FileDone{file:u32, hash:[u8;32]}, Done, Cancel }`; `Frame::write<W: AsyncWrite+Unpin>(&self, w:&mut W) -> Result<()>` and `Frame::read<R: AsyncRead+Unpin>(r:&mut R) -> Result<Frame>` (length-prefixed, bincode-free hand-rolled little-endian; enforces the size limits); `pub struct ResumeInfo { pub file: u32, pub done_ranges: Vec<(u64,u64)> }`; `paths::safe_join(root:&Path, rel:&str) -> Result<PathBuf, LinkError>`; `paths::unique_name(dir:&Path, name:&str) -> PathBuf`.
- [ ] Step 1: tests `frame_roundtrip_all_variants`, `oversized_offer_is_rejected` (offer > 4 MiB or > 100 000 files), `truncated_frame_errors`, `safe_join_rejects_traversal` (`../x`, `/etc/x`, `C:\x`, `a/../../b`, `CON`, `a\0b`), `unique_name_adds_suffix` (`a.txt` exists → `a (2).txt`).
- [ ] Step 2: run → fail. Step 3: implement. Step 4: run → pass. Commit `add wire frames and path safety`.

### Task 3: Mutual-TLS with pinned fingerprints
**Files:** Create `crates/link/src/tls.rs`.
**Interfaces:**
- Consumes: `Identity`, `TrustStore`.
- Produces: `tls::server_config(id:&Identity, trust: Arc<dyn Fn(&str)->bool + Send + Sync>) -> Arc<rustls::ServerConfig>`; `tls::client_config(id:&Identity, expect: Option<String>) -> Arc<rustls::ClientConfig>`; `tls::peer_fingerprint(conn_certs:&[CertificateDer]) -> Option<String>`. Custom verifiers accept a cert only if its fingerprint satisfies `trust` (server side) or equals `expect` (client side; `None` = accept any, used only during pairing).
- [ ] Step 1: tests over `tokio::io::duplex`: `paired_peers_connect`, `unknown_client_is_refused`, `wrong_pinned_server_is_refused`.
- [ ] Step 2–4: fail → implement (rustls `dangerous()` custom `ServerCertVerifier`/`ClientCertVerifier`, TLS 1.3 only) → pass. Commit `add pinned mutual tls`.

### Task 4: Transfer engine (send, receive, parallel, resume)
**Files:** Create `crates/link/src/transfer.rs`; Test `crates/link/tests/transfer.rs`.
**Interfaces:**
- Consumes: `Frame`, `safe_join`, `unique_name`, tls configs.
- Produces: `pub enum Event { Offered{from:String, files:Vec<FileSpec>, total:u64}, Progress{done:u64, total:u64, file:String, speed_bps:u64}, FileFinished{file:String}, Finished, Failed(String), Cancelled }`; `pub async fn send(addr: SocketAddr, cfg: Arc<ClientConfig>, paths: Vec<PathBuf>, streams: usize, ev: Sender<Event>, cancel: CancellationToken) -> Result<()>`; `pub async fn serve(listener: TcpListener, cfg: Arc<ServerConfig>, dest: PathBuf, decide: Arc<dyn Fn(&str,&[FileSpec])->BoxFuture<bool>+Send+Sync>, ev: Sender<Event>) -> Result<()>`. Control connection carries Hello/Offer/Accept/Done; N extra TLS connections carry `Chunk` frames + payload; many small files are packed into chunks addressed by `(file, offset)` so there is no per-file round trip.
- [ ] Step 1: integration tests on loopback with a temp dir: `sends_tree_and_hashes_match` (nested dirs, zero-byte file, 10 MiB file), `denied_offer_writes_nothing`, `resume_after_drop_completes` (kill the connection after N chunks, re-send, final bytes equal, only missing ranges resent — assert via counted bytes), `hundred_thousand_small_files_finish` (marked `#[ignore]` for speed, run manually), `existing_file_gets_suffix`, `corrupt_chunk_is_rejected` (flip a byte in transit via test hook).
- [ ] Step 2: run → fail. Step 3: implement `send`/`serve` (blake3 per chunk, `.zpart` temp, rename after final hash, resume ranges from existing `.zpart` + sidecar `.zpart.ranges`). Step 4: run → pass. Commit `add transfer engine`.

### Task 5: Pairing (QR payload and handshake)
**Files:** Create `crates/link/src/pairing.rs`.
**Interfaces:**
- Produces: `pub struct PairInvite { pub name:String, pub addrs:Vec<SocketAddr>, pub fingerprint:String, pub secret:[u8;16] }`; `PairInvite::to_uri(&self)->String` (`ztorage://pair?...`), `PairInvite::parse(uri:&str)->Result<Self>`; `pub async fn accept_pairing(listener, id, invite:&PairInvite, trust:&mut TrustStore) -> Result<Peer>` (inviter side); `pub async fn pair_with(invite:&PairInvite, id:&Identity, trust:&mut TrustStore) -> Result<Peer>` (scanner side: pin `invite.fingerprint`, send HMAC(secret, both fingerprints); both sides then store each other).
- Also: `PairInvite::short_code(&self) -> String` (6 digits derived from `secret`, shown next to the QR; typing it plus the inviter's address reproduces the same invite via `PairInvite::from_code(addr, fingerprint_hint, code)`).
- [ ] Step 1: tests `short_code_is_six_digits`, `uri_roundtrip`, `parse_rejects_garbage`, `pairing_stores_both_sides`, `wrong_secret_is_rejected_and_not_trusted`, `reused_secret_is_rejected` (one-time).
- [ ] Steps 2–4 and commit `add pairing`.

### Task 6: Discovery (mDNS)
**Files:** Create `crates/link/src/discovery.rs`.
**Interfaces:**
- Produces: `pub struct Discovery`; `Discovery::announce(id:&Identity, port:u16)`; `Discovery::browse() -> Receiver<Found>` where `Found { fingerprint_prefix:String, name:String, addrs:Vec<IpAddr>, port:u16 }`; `Discovery::stop()`. TXT carries the first 16 hex chars of the fingerprint; callers match it against the trust store and then verify via TLS.
- [ ] Step 1: test `announce_is_seen_on_loopback` (two `Discovery` in one process, found within 3 s). Steps 2–4, commit `add mdns discovery`.

### Task 7: `LinkNode` API
**Files:** Create `crates/link/src/node.rs`; export from `lib.rs`.
**Interfaces:**
- Consumes: all previous modules.
- Produces: `LinkNode::start(dir:PathBuf, device_name:String, download_dir:PathBuf) -> Result<LinkNode>`; `invite() -> PairInvite`; `pair(uri:&str) -> Result<Peer>`; `peers() -> Vec<Peer>`; `online() -> Vec<(Peer, SocketAddr)>`; `send(peer_fp:&str, paths:Vec<PathBuf>) -> TransferHandle`; `subscribe() -> Receiver<Event>`; `respond(offer_id:u64, accept:bool)`; `cancel(handle)`; `set_download_dir`.
- [ ] Step 1: test two `LinkNode`s in one process: `pair_then_send_file_both_directions`. Steps 2–4, commit `add LinkNode`.

### Task 8: FFI for Android
**Files:** Modify `crates/ffi/Cargo.toml`, `crates/ffi/src/lib.rs`; Create `crates/ffi/src/link.rs`.
**Interfaces:**
- Produces (UniFFI): `FfiLinkNode` object (`start`, `invite_uri`, `pair`, `peers`, `online`, `send`, `respond`, `cancel`), `FfiLinkEvent` enum mirroring `Event`, and a callback interface `LinkListener { fn on_event(e: FfiLinkEvent) }`.
- [ ] Step 1: Rust test `ffi_link_pairs_and_sends` using the Rust-side objects. Step 2–4. Commit `expose link through ffi`. Run `cargo check -p ztorage-ffi --profile android` (or host check when no NDK).

### Task 9: Desktop "Devices" page
**Files:** Create `apps/desktop/src/devices.rs`; Modify `apps/desktop/src/app.rs` (Page enum, sidebar item `nav_item("smartphone","Devices")`), `apps/desktop/src/icons.rs` + `assets/icons/smartphone.svg`, `apps/desktop/Cargo.toml` (`ztorage-link`, `qrcode`).
**Interfaces:**
- Consumes: `LinkNode`. Produces: `App::devices_view(&mut self, ui)`, `App::link_tick(&mut self)` (drains `Event`s, shows consent dialog via `Dialog::Confirm`-style prompt, toasts on finish).
- Behavior: paired devices list with online dot; "Pair a device" shows QR (`qrcode` painted as egui rects) and the 6-digit fallback; drop files on a device card or "Send files…" via `rfd`; progress card in the Ztorage palette (animated bubble, % and file name, Cancel); receive folder setting in Settings.
- [ ] Step 1: unit test `qr_matrix_matches_uri_length`-style pure test for the QR painter helper (`devices::qr_cells(uri) -> (usize, Vec<bool>)`). Steps 2–4: implement, `cargo check`, `cargo test`, then run the app and verify pairing two instances (second with `ZTORAGE_DATA_DIR` override) by hand. Commit `add desktop devices page`.

### Task 10: Android transfer screen (WebView + recoloured mock)
**Files:** Create `apps/mobile/app/src/main/assets/transfer.html` (copy of `C:\laragon\ASSETS\UI-Transfer.html`, recoloured), `apps/mobile/app/src/main/kotlin/app/ztorage/mobile/ui/screens/TransferScreen.kt`, `.../data/LinkRepository.kt`; Modify `ZtorageApp.kt` (route + nav entry), `AndroidManifest.xml` (INTERNET, ACCESS_WIFI_STATE, CHANGE_WIFI_MULTICAST_STATE, NEARBY_WIFI_DEVICES, CAMERA for QR scan, foreground service for receiving).
**Interfaces:**
- Consumes: `FfiLinkNode`, theme colours from `ui/theme`. Produces: `window.Ztorage` JS bridge (`pickFiles()`, `cancel()`), and JS callbacks `onProgress(done,total,file,speed)`, `onFinished()`, `onFailed(msg)` replacing the simulated `FILES`/`SPEED` code; HTML colours replaced with CSS variables injected from the Compose theme (background, card, primary, foreground).
- [ ] Step 1: JVM unit test for `LinkRepository` event mapping (`FfiLinkEvent` → JS call strings) using a fake listener. Steps 2–4: implement, `./gradlew :app:assembleDebug`, install, verify on a device: pair by QR, send to desktop and back. Commit `add android transfer screen`.

### Task 11: Phase-1 verification and docs
**Files:** Modify `README.md`, `CHANGELOG.md`, `apps/mobile/README.md`.
- [ ] Step 1: `cargo test --workspace`, `cargo clippy --workspace -- -D warnings`.
- [ ] Step 2: measure loopback throughput with the `#[ignore]` bench test and record real Wi-Fi throughput from a desktop↔phone transfer in the changelog (measured, not claimed).
- [ ] Step 3: document pairing, firewall prompt and receive folder. Commit `document device transfer`.

## Not in this plan (spec Phase 2/3)
Wi-Fi Direct, BLE wake-up, `adb reverse` fast path, remote browsing, egui GL glass shader.
