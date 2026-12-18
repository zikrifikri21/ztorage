# Third-party notices

Ztorage is MIT licensed (see `LICENSE`). It bundles or depends on the following. Each keeps its own license.

| Component | Used for | License |
|---|---|---|
| [egui](https://github.com/emilk/egui) / eframe / egui_extras | Native user interface | MIT OR Apache-2.0 |
| [Apache OpenDAL](https://opendal.apache.org/) | One API for S3, Google Drive, Dropbox, local folders | Apache-2.0 |
| [Tokio](https://tokio.rs/) | Async runtime | MIT |
| [keyring](https://crates.io/crates/keyring) | Storing credentials in the OS keychain | MIT OR Apache-2.0 |
| [rfd](https://crates.io/crates/rfd) | Native file and folder pickers | MIT |
| [chrono](https://crates.io/crates/chrono), [open](https://crates.io/crates/open), [image](https://crates.io/crates/image), [dirs](https://crates.io/crates/dirs) | Dates, opening files, image decoding, data folder | MIT OR Apache-2.0 |
| [Hugeicons](https://hugeicons.com/) free icons (`apps/desktop/assets/icons`, exported from `@hugeicons/core-free-icons`) | Interface icons | MIT |
| [Plus Jakarta Sans](https://fonts.google.com/specimen/Plus+Jakarta+Sans) (`apps/desktop/assets/fonts`, Latin subset, static instances at weights 400 and 600) | Typeface | SIL OFL 1.1 (`apps/desktop/assets/fonts/OFL.txt`) |

Rust crate dependencies are listed in `Cargo.lock`; run `cargo license` for the full list.

- [Kyant0/AndroidLiquidGlass](https://github.com/Kyant0/AndroidLiquidGlass) (`io.github.kyant0:backdrop`, plus the catalog sample's LiquidBottomTabs/Toggle/Slider/Button, DampedDragAnimation and InteractiveHighlight ported into `apps/mobile/.../ui/components/liquid`) — Android liquid-glass effects and controls, Apache-2.0.
