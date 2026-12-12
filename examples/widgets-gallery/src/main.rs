#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use example_widgets_gallery::WidgetsGallery;
use light_fw_icons as _; // linkme-регистрация <icon>
use light_fw_ui as _; // linkme-регистрация <tooltip>/<dialog>/<progress>/<toast-container>

fn main() -> light_fw::Result<()> {
    light_fw::run_with_config("light.config.json", WidgetsGallery::new())
}
