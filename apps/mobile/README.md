# Ztorage mobile (Android)

Kotlin + Jetpack Compose. Liquid glass via [Kyant0/AndroidLiquidGlass](https://github.com/Kyant0/AndroidLiquidGlass)
(`io.github.kyant0:backdrop`), icons from Hugeicons (`app/src/main/res/drawable/ic_*.xml`, see `ICONS.md`).

## Build

Gradle needs JDK 17 (the default `java` on PATH may be older):

```
set JAVA_HOME=C:\laragon\bin\java\jdk-17.0.21.1+2
gradlew assembleDebug
```

APK: `app/build/outputs/apk/debug/app-debug.apk`. `local.properties` (`sdk.dir=...`) is machine-local and gitignored.
The Compose BOM and the backdrop library compile against Android API 37.2, so install `platforms;android-37.2`.

See `DATA_API.md` for the data layer API (file ops, cloud connections, transfers).

## Structure

- `data/` – plain models, `StorageRepository` interface, `CoreStorageRepository` (the app's repository: Rust engine via
  UniFFI over the phone's shared storage) and `FakeStorageRepository` (sample data, previews/tests). `Repository.storage` is the swap point.
- `ui/theme/` – colours, Plus Jakarta Sans, light/dark scheme.
- `ui/components/` – `glass` modifier, `GlassButton`, `springClick` + `Motion` springs (Glass.kt), glass menu/dialogs/field/toast (`GlassOverlays.kt`),
  `Segmented`, `FolderCard`, `components/liquid/` (LiquidBottomTabs/Button/Toggle/Slider ported from Kyant0).
- `ui/screens/` – Home, Folder, Search, Detail sheet (files/selection UI), Cloud (connections + add dialog), Settings.
- `ui/ShellActions.kt` – what screens may ask of the shell (toast, menu, dialogs, action bar, navigation).
- `ui/ZtorageApp.kt` – the shell: layerBackdrop content layer, four `LiquidBottomTabs` (Home, Files, Cloud, Settings; Files and Cloud keep
  their own back stacks of `F|source|path` / `S|source|path` entries), top glass buttons (back, search, ⋮), FAB (New Folder/New File/Upload),
  transfer pill with cancel, floating action bar, and every glass overlay as siblings above the content layer. System back closes overlays first.

Glass: blur needs Android 12+, the refraction shader Android 13+; below that a denser translucent fill is used.

## Rust engine

`app/src/main/java/uniffi/ztorage_ffi/` and `app/src/main/jniLibs/` are generated and gitignored; regenerate with
`powershell -File scripts/build-android-core.ps1` from the repo root (~6 min cold). Gradle adds JNA (`@aar`) and coroutines.
`CoreStorageRepository` opens `Storage("fs", root = Environment.getExternalStorageDirectory())`; app paths are `/Documents/x`,
the engine takes them without the leading slash and returns modified time in seconds.

- Home folders: the 2 most recently modified top-level folders, real child counts. Recent = bounded walk (depth 4, 3000 entries,
  4 s, skips hidden entries and `Android/`), newest 20 files. Folder detail uses the same bounded walk (large folders report a lower bound).
- Storage card: used/total are exact (`StatFs`); category slices are an **estimate** (extensions found by the bounded walk, the rest is "Other").
- Access: `MANAGE_EXTERNAL_STORAGE` on Android 11+ (READ/WRITE_EXTERNAL_STORAGE below), first-run screen in `ui/PermissionScreen.kt`, re-checked on resume.
  Engine errors surface as a snackbar.
- Working actions: open folders, New Folder, Upload File (system picker -> cache copy -> engine upload), tap a file to open it via FileProvider.
