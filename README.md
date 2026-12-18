<div align="center">

<img src="apps/desktop/assets/logo-mark.png" alt="" width="120" />

# Ztorage

**One desktop app for all your cloud storage.**
Browse, search, preview, upload, download and organize files across S3, DigitalOcean Spaces, Google Drive, Dropbox and local folders, from a single, small, native app.

[![CI](https://github.com/zikrifikri21/ztorage/actions/workflows/ci.yml/badge.svg)](https://github.com/zikrifikri21/ztorage/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Release](https://img.shields.io/github/v/release/zikrifikri21/ztorage?include_prereleases)](https://github.com/zikrifikri21/ztorage/releases)

</div>

## Features

- **Many providers, one interface.** AWS S3, DigitalOcean Spaces, any S3-compatible service (Cloudflare R2, MinIO, Wasabi…), Google Drive, Dropbox and local folders, powered by [Apache OpenDAL](https://opendal.apache.org/).
- **Built for big folders.** Listings stream in as they load and the table only draws the rows you can see, so a folder with tens of thousands of files is usable immediately. Sort by name, size or date.
- **Find anything.** Filter by name, file type (with extension suggestions), modified date range and size. Search every subfolder at once, with live progress and a Stop button.
- **Preview in place.** Images and text open inside the app. Videos, audio and PDFs open in your default app.
- **Full file management.** Create folders, upload files and whole folders (button or drag and drop from your file manager), download, rename, move by dragging, and delete. Drag a box to select many items, or use the right-click menu.
- **Safe by default.** Transfers never overwrite existing files, deletes are confirmed, and credentials live in your operating system's keychain, not in a config file.
- **Light and dark themes** with a color palette verified against WCAG 2.2 AA contrast (a unit test fails if a color pair drops below the limit).
- **Small and native.** One Rust executable of about 11 MB, drawn with [egui](https://github.com/emilk/egui). No Electron, no WebView, no bundled browser. Memory use is about 35–45 MB.
- **No telemetry.** Ztorage only talks to the storage providers you connect.

## Install

Download the file for your system from the [Releases](https://github.com/zikrifikri21/ztorage/releases) page.

| System | File |
|---|---|
| macOS (Apple Silicon and Intel) | `.dmg` |
| Windows 10/11 | `.zip` (unzip and run `Ztorage.exe`) |
| Linux | `.deb` |

**macOS note.** The app is ad-hoc signed but not notarized (notarization needs a paid Apple Developer account). The first time you open it, macOS will block it:
right-click **Ztorage** in Applications → **Open** → **Open**, or run

```sh
xattr -dr com.apple.quarantine /Applications/Ztorage.app
```

## Connecting a provider

Click **Connect storage**, choose a provider, and fill in the fields. Ztorage checks the credentials before saving them.

| Provider | What you need |
|---|---|
| AWS S3 | Bucket, region, access key ID, secret access key |
| DigitalOcean Spaces | Space name, region (for example `sgp1`), access key ID, secret access key |
| S3-compatible | Bucket, endpoint URL, region, access key ID, secret access key |
| Google Drive | Your own OAuth client ID and secret (entered once), then sign in with each Google account in the browser |
| Dropbox | App key (client ID), app secret and a refresh token |
| Local folder | A folder path |

**Google Drive.** Create an OAuth client of type **Desktop app** in [Google Cloud Console](https://console.cloud.google.com/apis/credentials) and enable the Google Drive API. Enter its client ID and secret in Ztorage once (they are kept in your OS keychain). After that, **Connect storage → Google Drive → Sign in with Google** adds any number of accounts through your browser, each with its own saved token.
Ztorage needs the full Drive scope to see files it did not create, and Google treats that scope as restricted: until your OAuth client is verified (or while it is in "Testing" with your accounts listed as test users) Google shows an "unverified app" warning. That is expected for personal use.

**Using more than your own account.** While your OAuth client is in "Testing" status, Google only lets accounts listed under *Google Auth Platform → Audience → Test users* sign in; any other account sees "Error 403: access_denied". Testing status also makes Google expire refresh tokens after **7 days**, so a connection stops working and needs a new sign-in every week. To avoid both, click **Publish app** (status "In production"): anyone can then sign in (up to 100 users while unverified, after clicking *Advanced → Go to … (unsafe)* on Google's warning screen) and tokens no longer expire after a week.

> Dropbox still needs you to paste an app key, secret and refresh token. Sign-in for Dropbox is on the roadmap.

## Keyboard shortcuts

| Keys | Action |
|---|---|
| `Ctrl/⌘ K` | Focus the filter box |
| `Enter` in the filter or type box | Search all subfolders |
| `Ctrl/⌘ A` | Select all |
| `Shift` / `Ctrl/⌘` + click | Select a range / add to selection |
| `Enter` | Open the selected file or folder |
| `F2` | Rename |
| `Delete` | Delete (asks first) |
| `Esc` | Clear selection |
| `Ctrl/⌘ B` | Collapse the sidebar |

## Build from source

You only need [Rust](https://rustup.rs/) (stable). On Linux also install `libdbus-1-dev pkg-config libxkbcommon-dev libwayland-dev libx11-dev`.

```sh
git clone https://github.com/zikrifikri21/ztorage.git
cd ztorage
cargo run --release
```

`cargo test` runs the tests (they use a local folder, so no cloud account is needed), and `cargo clippy --all-targets -- -D warnings` runs the linter.
To build the macOS `.dmg` yourself, run `./apps/desktop/packaging/macos/build-dmg.sh 0.1.0` from the repo root on a Mac. The official files for all three systems are built by [`.github/workflows/build.yml`](.github/workflows/build.yml): push a tag like `v0.1.0` to get a draft release.

## Project layout

```
crates/core/            Storage engine shared by every app: listing, search, transfers, CRUD (OpenDAL, no UI, no saved state)
crates/ffi/             UniFFI bridge that exposes the engine to Kotlin (Android)
apps/desktop/           The desktop app (egui)
  src/main.rs           Window setup
  src/core.rs           Saved connections and settings (JSON + OS keyring); re-exports the engine
  src/app.rs            State, panels, background tasks, sidebar, top bar
  src/files.rs          File list, filters, selection, drag and drop
  src/cards.rs          Card view
  src/split.rs          Split panels, snap drag
  src/home.rs           Overview page
  src/settings.rs       Settings page
  src/dialogs.rs        Dialogs, preview, toasts
  src/theme.rs          Colors (WCAG-checked), fonts, egui styling
  assets/               Icons (Hugeicons), font (Plus Jakarta Sans), logo, app icons
  packaging/            macOS .app/.dmg script, Linux desktop entry
apps/mobile/            The Android app (Kotlin + Jetpack Compose, Liquid Glass UI); build the native part with scripts/build-android-core.ps1
```

Connection details are saved in `connections.json` in your user data folder, and secrets in the OS keychain.

## Roadmap

- Sign in with Dropbox (OAuth) instead of pasting tokens
- A "Move to…" dialog, in addition to drag and drop
- In-app video, audio and PDF preview
- Windows installer and notarized macOS builds
- More providers (Azure Blob, Google Cloud Storage, SFTP and WebDAV are already supported by OpenDAL)

Ideas and bug reports are welcome in the [issue tracker](https://github.com/zikrifikri21/ztorage/issues).

## Contributing

Contributions are welcome. Please read [CONTRIBUTING.md](CONTRIBUTING.md) and our [Code of Conduct](CODE_OF_CONDUCT.md) first.
To report a security problem, see [SECURITY.md](SECURITY.md).

## License

[MIT](LICENSE) © Ztorage contributors. Third-party components and their licenses are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
