// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// Точка входа: вся логика Tauri в `lib.rs` (трей, команды, плагины).
fn main() {
    volume_toggle_lib::run()
}
