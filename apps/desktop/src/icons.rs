//! Hugeicons (free set), exported once to assets/icons/*.svg with white strokes so egui can tint them.
use egui::{Color32, Image, Vec2};

macro_rules! icons {
    ($($name:literal),* $(,)?) => {
        fn bytes(name: &str) -> &'static [u8] {
            match name {
                $($name => include_bytes!(concat!("../assets/icons/", $name, ".svg")),)*
                _ => include_bytes!("../assets/icons/file.svg"),
            }
        }
    };
}

icons!(
    "x",
    "search",
    "chevron-down",
    "chevron-up",
    "chevron-left",
    "chevron-right",
    "check",
    "circle-check",
    "circle-alert",
    "triangle-alert",
    "info",
    "panel-left",
    "moon",
    "sun",
    "calendar",
    "folder",
    "folder-plus",
    "folder-up",
    "upload",
    "download",
    "trash-2",
    "plus",
    "pencil",
    "file",
    "file-zip",
    "image",
    "video",
    "audio",
    "refresh",
    "cloud",
    "hard-drive",
    "dashboard",
    "cloud-server",
    "eye",
    "sliders",
    "columns",
    "layout-grid",
    "list",
    "grip",
    "smartphone",
);

pub fn icon(name: &str, size: f32, color: Color32) -> Image<'static> {
    Image::from_bytes(format!("bytes://icon/{name}.svg"), bytes(name)).fit_to_exact_size(Vec2::splat(size)).tint(color)
}
