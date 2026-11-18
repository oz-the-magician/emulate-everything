fn main() {
    tauri_build::build();
    // small C helper that turns the engine's printf-style log messages into text (src/log_shim.c)
    cc::Build::new().file("src/log_shim.c").compile("ee_log_shim");
    // guard that catches an engine's own errors instead of letting them close the app (src/guard.cpp)
    cc::Build::new().cpp(true).flag_if_supported("-std=c++17").file("src/guard.cpp").compile("ee_guard");
    println!("cargo:rerun-if-changed=src/guard.cpp");
}
