#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use example_icons_demo::IconsApp;
use light_fw_icons as _; // linkme: регистрация <icon>

fn main() -> light_fw::Result<()> {
    light_fw::run(IconsApp::new())
}
