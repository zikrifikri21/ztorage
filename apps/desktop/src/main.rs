#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod app;
mod cards;
mod core;
mod devices;
mod dialogs;
mod explorer;
mod files;
mod filters;
mod google;
mod home;
mod icons;
mod link_backend;
mod local;
mod settings;
mod split;
mod theme;
mod ui;
mod update;

fn main() -> eframe::Result {
    let icon = eframe::icon_data::from_png_bytes(&include_bytes!("../assets/icon.png")[..]).ok();
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1100.0, 720.0])
        .with_min_inner_size([640.0, 480.0])
        .with_title("Ztorage")
        .with_app_id("ztorage")
        .with_drag_and_drop(true);
    if let Some(i) = icon {
        viewport = viewport.with_icon(i);
    }
    eframe::run_native("Ztorage", eframe::NativeOptions { viewport, ..Default::default() }, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}
