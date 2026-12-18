# Data layer API (`app.ztorage.mobile.data`)

Paths are app paths inside one source: `/a/b`, root `/`. Nothing throws: failures come back as `OpResult` and also land in the
repository's `error` StateFlow (show it, then `clearError()`). Every mutation bumps `version` (reload on change).

## Sources
- `Repository.storage` – the phone (`LOCAL_ID = "local"`). `Repository.sources: StateFlow<List<Source>>` – phone + cloud connections.
- `Repository.cloud(id)` / `Repository.repo(sourceId)` – a `StorageRepository` (null if the connection is gone).
- **Call `ConnectionStore.init(context)` once in `MainActivity.onCreate`** (next to `Prefs.init`), otherwise no cloud connections load.

## StorageRepository (same API for phone and cloud)
`usage()`, `folders()`, `recent()`, `list(path)`, `detail(path)`, `search(path, query, extensions)` (engine scan, max 500 hits),
`createFolder(parent, name)`, `createFile(parent, name)` (empty file), `delete(paths)`, `rename(path, newName)`,
`copy(paths, destDir)`, `move(paths, destDir)`, `upload(localPaths, destDir)` (phone -> this source),
`download(paths, localDir)` (this source -> phone dir), `file(path)`, `materialize(path)` (readable local file; cloud = cached download),
`invalidate()`, `cancelTransfers()`.
Never overwrites: existing targets end up in `OpResult.skipped`; `OpResult.message()` is a one-line text or null.

## Transfers, clipboard, share
- `repo.transfer: StateFlow<TransferState>` (global, one transfer at a time): `active, label, current, bytesDone/bytesTotal, filesDone/filesTotal, failed`.
  Progress is per top-level item (the engine has no byte callbacks over FFI). `repo.cancelTransfers()` stops it.
- `Clipboard.state: StateFlow<ClipboardState?>`; `Clipboard.copy(source, paths)` / `cut(...)` / `clear()`.
  `Repository.paste(destRepo, destDir)` pastes it (same source: copy/move; across sources: download to cache + upload, cut deletes originals only if all arrived).
- `fileProviderUri(context, file)` and `repo.shareUri(context, path)` (suspend; cloud files are downloaded to the cache first).

## Cloud connections (`ConnectionStore`)
`Connection(name, kind: S3|DigitalOcean|CustomS3, endpoint, region, bucket)` + `Credentials(accessKey, secretKey)` (Keystore AES-GCM, SharedPreferences "connections").
`connections: StateFlow`, `suspend test(conn, creds): String?`, `suspend add(conn, creds): String?` (tests first, null = saved, else readable error), `remove(id)`.
DigitalOcean: endpoint derived from region (`https://<region>.digitaloceanspaces.com`); AWS: blank endpoint; custom (MinIO/R2): give endpoint.

## Usage
`usage()` -> `StorageUsage(used, total, slices)` with slices Documents, Photos, Videos, Musics, Archives, Other. Phone: used/total exact (StatFs);
slices are an ESTIMATE from a bounded java.io walk (≤250k files / 3.5 s, no hidden dirs or `Android/`), the rest is Other. Cloud: bounded engine scan
(≤3000 entries / 4 s), `total = 0` (unknown), `used` = scanned bytes.
`Category.Messages` is unused and never appears in slices; `Category.Archives` is new (HomeScreen's colour map needs it).
