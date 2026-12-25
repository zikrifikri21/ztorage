# Changelog

All notable changes to this project are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/)
and the project adheres to [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.7.0] - 2026-12-25

### Changed
- Device transfer protocol v2: both devices must run the same Ztorage version (older ones say "incompatible version").
- The sender's percentage now follows what the receiver has actually saved. Before it ran 30-50% ahead because it counted bytes pushed into socket buffers.

### Added
- A dropped link (Wi-Fi blip, device asleep) is retried for about a minute and resumes where it stopped, on the same screen and without asking the receiver again.
- Android: notifications when a transfer finishes, fails, or an offer arrives, and the runtime permission Android 13+ needs for them.
- Desktop (Windows): "No Wi-Fi? Share my hotspot" in Pair a device starts the Windows Mobile hotspot (5 GHz when supported) and puts its name and password in the QR. Android joins it (after a system confirmation) and pairs in one scan. A hotspot between two devices is a single hop, about twice as fast as going through a router.
  The Pair a device card now has two clear modes, "Same Wi-Fi" and "This PC's hotspot", with a "Hotspot on" badge, the network name and a tip that the phone's hotspot is faster.
  The hotspot the app turned on is switched off again 90 s after the last device leaves (5 min if none joined) and when the app closes; one you had already on is left alone.
- A transfer log (`transfers.log` next to the app's link data): one line per transfer with size, time and MiB/s.
- Pairing invites list every address of the inviting device, and each is tried for 4 s instead of 15 s.

### Fixed
- Android: a second incoming transfer no longer shows the previous one's 100% screen.

## [0.6.1] - 2026-12-23

### Fixed
- Desktop (Windows): "Show in Explorer" no longer freezes the app or ends with "Operation aborted (0x80004004)" when the Explorer window is closed.
- Desktop: right-click works in an empty folder (New folder, Paste, …).

## [0.6.0] - 2026-12-23

### Added
- Desktop: update from inside the app. Settings → Updates checks GitHub for a newer release when Ztorage starts (or on demand). On Windows "Update now" downloads it, swaps the app and restarts; on macOS and Linux it opens the release page.

## [0.5.1] - 2026-12-23

### Added
- Desktop: "Copy as path" in the file context menu.
- Desktop: local images, videos and PDFs show a thumbnail in the list view too, and on macOS and Linux (QuickLook on macOS). Cloud files keep their icon.

### Fixed
- Android: Scan QR closed the app in release builds.
- macOS and Linux: Open, Show in Finder / file manager and Open terminal here did nothing.

## [0.5.0] - 2026-12-22

Ztorage Link: send files directly between your own devices on the local network.

### Added
- Ztorage Link: phone to phone, phone to computer and computer to computer. Mutual TLS 1.3 with pinned certificates, QR or code pairing, automatic discovery on the local network, 4 parallel streams, BLAKE3 integrity checks, resume after a dropped connection and a consent prompt on the receiving device. Local only: cloud storage is never touched.
- Android: a native transfer screen with a liquid-glass lens you can drag, and a "Send again" button.
- Android: pick files in Home or Files, then Send with Ztorage or Share from the Send button or a file's menu.
- Android: Home supports multi-select, and thumbnails for images and videos in lists and grids.
- Desktop: a Devices page with pairing, incoming offers and progress.

### Changed
- Android: Home opens instantly from the last result and refreshes behind it; local storage no longer shows loading skeletons.
- Android: menus open next to the button that was tapped and stay put while open.
- A dropped connection now says "Connection lost" and how to resume, instead of a raw I/O error.

### Fixed
- Android: the bottom tab bar no longer shows a doubled icon and label while you hold and drag it.

## [0.4.0] - 2026-12-21

The desktop app can now stand in for File Explorer on local folders.

### Added
- This PC: drives and known folders are listed automatically, with tabs for several locations.
- Explorer habits: Ctrl+C/X/V, F2, Delete to the Recycle Bin, Open with, Properties, Show in Explorer, Open in terminal, drag and drop to and from Explorer.
- Windows integration: thumbnails, the native context menu, ZIP compress and extract, and an opt-in setting to open folders with Ztorage.
- Search: results as a list with a Location column, highlighted matches and sorting by relevance; click a location to jump to the file.
- Filters: file types (multi-select), date range with a calendar, size ranges, removable chips and "Clear all".
- Selection: drag a box to select and click empty space to clear it, in card view too.

### Changed
- Local folders use a faster native search.

## [0.3.0] - 2026-12-21

### Added
- Android app (preview, Android 8.0+): Kotlin + Jetpack Compose with a Liquid Glass interface and spring animations, running on the same Rust storage engine through UniFFI.
  - Phone storage overview, grid and list views, search, multi-select, copy/move, rename, delete, share and upload.
  - Cloud connections: Google Drive (your own OAuth client), AWS S3, DigitalOcean Spaces and other S3-compatible services. Secrets are encrypted with the Android Keystore.
  - The APK is signed with a debug key: fine for trying it out, not for the Play Store.

### Changed
- The repository is a Cargo workspace: `crates/core` (storage engine), `crates/ffi` (Kotlin bridge), `apps/desktop` and `apps/mobile`. Desktop behaviour is unchanged.

## [0.2.1] - 2026-12-18

### Fixed
- Overview: "Browse files" and the delete button only reacted on their border (the drag area swallowed the clicks).
- Card view: empty folders no longer show papers inside; folders show 0 to 3 papers depending on what they hold, and "Empty" when there is nothing.
- Card view: no sliver of the back panel around a folder's rounded bottom corners.
- Split view: shared panel edges are one line instead of two.

## [0.2.0] - 2026-12-18

### Added
- Split view: up to 4 panels (one row, 2 x 2 grid, or responsive wrap), each with its own storage, folder, scroll and clickable path. Drag files from one panel to another to copy them between storages.
- Drag a storage card from Overview (or the sidebar) onto a layout palette to split, or right-click it and choose "Open in split panel".
- Card view for files and folders (folders as a stack of papers), switchable next to the List view.
- Settings page: card size, hover lift and folder color, saved to `settings.json`.
- Close button on every panel.

### Changed
- List columns hide Modified, then Size, in narrow panels; the filter row wraps instead of overflowing.

## [0.1.1] - 2026-12-18

### Added
- Google Drive: save your OAuth client once, then add any number of Google accounts with a browser sign-in (no more pasting refresh tokens).

### Fixed
- Ctrl+V now pastes from the system clipboard (it only pasted text copied inside the app before).

### Changed
- Filter state is grouped in one `Filters` struct (internal refactor, no behaviour change).

## [0.1.0]

### Changed
- The interface is native (Rust + [egui](https://github.com/emilk/egui)); there is no embedded browser or WebView any more. This roughly halves memory use.

### Added
- Connect AWS S3, DigitalOcean Spaces, S3-compatible services, Google Drive, Dropbox and local folders. Credentials are kept in the OS keychain.
- Streaming file listing for large folders, sorting, and filters by name, type (extension suggestions), modified date and size.
- Search through every subfolder, with live progress and Stop.
- Preview for images and text inside the app; videos, audio and PDFs open in your default app.
- Create folders, upload files and folders (button or drag and drop from the file manager), download, rename, move (drag and drop) and delete, with marquee selection and a context menu.
- Light and dark themes built from the logo colour; every text and UI colour pair meets WCAG 2.2 AA.
- Release builds for macOS (universal .dmg), Windows (.zip) and Linux (.deb) made by GitHub Actions.
