// Hide the console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;

fn main() -> eframe::Result {
    // `kartamd <folder>` opens that folder as the vault.
    let vault = std::env::args_os().nth(1).map(PathBuf::from);
    // KARTAMD_CONFIG_DIR (or SCRAP_CONFIG_DIR) keeps settings somewhere other than the
    // per-user default (a portable install, or a separate profile for testing).
    let persistence_path = std::env::var_os("KARTAMD_CONFIG_DIR")
        .or_else(|| std::env::var_os("SCRAP_CONFIG_DIR"))
        .map(|d| PathBuf::from(d).join("app.ron"));
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("KartaMD")
        // Matches the .desktop file name so Linux desktops show the right icon.
        .with_app_id("io.github.nayosx.KartaMD")
        .with_inner_size([1180.0, 760.0])
        .with_min_inner_size([480.0, 320.0]);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../packaging/icons/kartamd.png")) {
        viewport = viewport.with_icon(icon);
    }
    // Screenshot runs (see dev.rs) stay out of the way: off screen and unfocused.
    if std::env::var_os("KARTAMD_SCREENSHOT").is_some() || std::env::var_os("SCRAP_SCREENSHOT").is_some() {
        let size = std::env::var("KARTAMD_SIZE")
            .or_else(|_| std::env::var("SCRAP_SIZE"))
            .ok()
            .and_then(|s| {
                let (w, h) = s.split_once('x')?;
                Some([w.parse().ok()?, h.parse().ok()?])
            });
        viewport = viewport.with_position([-6000.0, 0.0]).with_active(false).with_inner_size(size.unwrap_or([1180.0, 760.0]));
    }
    let options = eframe::NativeOptions {
        viewport,
        persistence_path,
        ..Default::default()
    };
    eframe::run_native(
        "KartaMD",
        options,
        Box::new(move |cc| Ok(Box::new(kartamd::App::new(cc, vault)))),
    )
}
