fn main() {
    tauri_build::build();
    // small C helper that turns the engine's printf-style log messages into text (src/log_shim.c)
    cc::Build::new().file("src/log_shim.c").compile("ee_log_shim");
}
