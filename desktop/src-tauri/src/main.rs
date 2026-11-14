// Emulate Everything — desktop shell. For now it just shows the web version in a native window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("error while running Emulate Everything");
}
