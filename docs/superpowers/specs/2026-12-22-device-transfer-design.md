# Device-to-device transfer ("Ztorage Link") — design

Status: draft for approval. Date: 2026-12-22.

## Intent
Send files directly between the user's own devices — mobile↔mobile, desktop↔mobile, desktop↔desktop, in both directions — over Wi-Fi or a cable, fast and safe. Local files only: nothing here touches cloud storage, OpenDAL connections, or any server outside the user's network.

## Goals
- One protocol, one codebase (`crates/core`), used by desktop directly and by Android through the existing UniFFI bridge (`crates/ffi`).
- Throughput limited by the link (Wi-Fi / USB), not by our code or crypto.
- Mutual authentication and encryption; no cloud, no account, no relay.
- Receiver consent before any byte is written; resume after interruption; integrity verified.
- Transfer screen based on `C:\laragon\ASSETS\UI-Transfer.html` (swipe-to-send, glass-bubble progress), recoloured to the Ztorage palette.

## Non-goals / anti-goals
- Cloud, internet relays, or accounts. Transfers over the internet.
- iOS and AirDrop/Quick Share interoperability (proprietary, needs AWDL; the app's mobile side is Android only).
- Browsing a phone's whole filesystem remotely (v1 sends chosen files/folders; browse can come later on the same protocol).
- A failure even if it "works": accepting data from an unpaired or unconfirmed peer, or writing outside the chosen destination.

## What the big vendors do (research)
| System | Technique | What we take |
|---|---|---|
| Apple AirDrop | BLE advertisement wakes the Wi-Fi side; data goes over AWDL (proprietary ad-hoc Wi-Fi) using HTTPS `/Discover`, `/Ask`, `/Upload`. Reverse-engineered by OpenDrop/OWL: unauthenticated "everyone" mode has no peer authentication. | Two-stage: cheap discovery, then a high-bandwidth link; an explicit **Ask** (consent) step before Upload. Not AWDL (needs special Wi-Fi drivers). Lesson: never skip peer authentication. |
| Huawei Share / OneHop | Bluetooth finds the peer, **Wi-Fi Direct** carries data (Huawei claims up to 80 MB/s, marketing figure); OneHop adds NFC tap to start. | Dedicated direct link instead of going through the router; a "tap-like" instant pairing → we use QR. |
| Google Quick Share / Nearby Connections | BLE/Bluetooth for discovery+auth, then **bandwidth upgrade** to the fastest medium available (Wi-Fi Direct, Wi-Fi LAN, WebRTC fallback); UKEY2 handshake. Bluetooth/WebRTC are slow paths. | A **medium ladder**: start on any reachable path, upgrade to the fastest. |
| Xiaomi/Oppo/vivo/Samsung (MTA) | Cross-brand local standard; reported ~20 MB/s. | Shows the floor users accept; we aim well above. |
| LocalSend | HTTPS REST, multicast discovery (224.0.0.167:53317), prepare-upload → upload with session/file tokens. | Prepare→upload consent flow and session tokens; but one HTTP request per file is slower for many small files, so we use our own framing. |

Security research on AirDrop/Quick Share (arXiv 2606.26967, preprint) flags zero-click risk from parsing complex formats (plists, CPIO, protobuf, key-exchange blobs) in privileged code before the user accepts. We therefore parse only a tiny fixed binary header pre-consent, with hard length limits.

Not verified: actual AirDrop throughput, Huawei internals beyond Wi-Fi Direct, whether Samsung/Xiaomi/Oppo share apps interoperate directly. Speed figures above are vendor claims.

## Approaches considered
- **A — own protocol: TCP + mutual TLS 1.3 (rustls), parallel streams, medium ladder (chosen direction).** Fastest and fully controlled; most work.
- B — LocalSend-style HTTPS REST. Simpler, interoperable with LocalSend, but slower for many files.
- C — QUIC (`quinn`). Helps on lossy links, no clear gain on home Wi-Fi, heavier on phones.
Rejected: MTP (slow, flaky), SFTP/SSH, WebRTC data channel, Bluetooth for data, AOA/libusb.

## Design (approach A)
**Roles.** Every device runs both a listener and a sender. Identity = a self-signed Ed25519/ECDSA certificate generated on first run; its SHA-256 fingerprint is the device ID.

**Pairing (once per peer pair).** The receiving device shows a QR (and a 6-digit fallback) containing: device name, candidate addresses, port, certificate fingerprint, one-time secret. The scanner connects, TLS-pins that fingerprint, proves the secret, and both sides store each other's fingerprint. Later connections are mutual TLS with pinned fingerprints — no prompts, no CA.

**Discovery.** Paired devices announce via mDNS (`mdns-sd` on desktop, `NsdManager` on Android) on the shared LAN. Android also uses BLE advertisement to wake the peer's listener when the app is backgrounded (Phase 2).

**Medium ladder (fastest first).**
1. Same Wi-Fi/LAN (any pair).
2. Wi-Fi Direct / local-only hotspot — mobile↔mobile and mobile→desktop with no router (Android `WifiP2pManager`; the desktop joins the phone's hotspot network).
3. USB cable, desktop↔mobile: `adb reverse` tunnel carrying the *same* protocol (needs USB debugging); USB tethering works automatically as an ordinary LAN fallback.
4. Desktop↔desktop cable: Ethernet/USB-Ethernet is just LAN.
The app picks the best reachable path and moves to a faster one if it appears mid-session.

**Transfer protocol (over TLS 1.3, AES-GCM/ChaCha20 chosen by hardware).**
1. `HELLO` (fixed-size header, ≤ 1 KiB, hard limits) → `OFFER` (file list: names, sizes, total) → receiver `ACCEPT`/`DENY` (UI consent).
2. Data on N parallel TCP streams (N = 3–4 by default, adapt to RTT/bandwidth), each carrying 4–8 MiB chunks tagged (file, offset). Many small files are batched into a continuous stream with no per-file round trip.
3. BLAKE3 per chunk plus a final per-file hash; the receiver writes to a temp name and renames after verification.
4. Resume: receiver reports completed ranges; sender continues from them.
5. Path rules: names are normalised, `..`, absolute paths, drive letters and reserved names rejected; writes confined to the chosen destination.
6. No compression for already-compressed types (images, video, zip, apk); optional zstd for text-like data.

**UI.**
- Android: send screen from the mock — swipe up to send, glass-bubble per file, % and file name, Cancel/Done — real data instead of the simulated `FILES`/`SPEED`. Palette taken from the app theme.
- Desktop (egui): "Devices" page with paired devices, QR pairing, drag files onto a device, a progress card using the same visual language (egui custom GL shader is optional polish; Phase 1 uses a simpler animated bubble).
- Receiver: system-style prompt "Receive N files (X MB) from <device>?".

## Constraints
- Android app is Kotlin + Rust core via UniFFI (panics unwind, `profile.android`). No new native toolchain.
- Desktop is egui/eframe; Windows is the primary dev target. `adb.exe` is not on PATH (found under the Android SDK `platform-tools`); cable fast path must locate or bundle it.
- Windows firewall must allow the listener (prompt once).

## Decided
- Direction: two-way, all three device pairs, local only.
- Approach A with vendor-inspired medium ladder and consent step.
- Cable path requires USB debugging (one-time setup) for the fast path.

## My calls (change if wrong)
- QR + pinned certificates instead of PAKE/PIN-only pairing.
- BLAKE3 for integrity; 4–8 MiB chunks; 3–4 streams.
- Phase 1 = LAN + QR pairing + consent + transfer + resume + both UIs. Phase 2 = Wi-Fi Direct, BLE wake-up, `adb reverse` fast path. Phase 3 = remote browse.
- Android-only on mobile.

## Left to the builder
Crate choices (`rustls` + `rcgen`, `blake3`, `mdns-sd`), exact framing bytes, adaptive stream count, Kotlin foreground service for background receive, Wi-Fi Direct permission flow, test strategy (loopback integration tests, forced-disconnect resume test, path-traversal tests).
