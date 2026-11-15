// Emulate Everything — desktop shell.
// Shows the same interface as the website; in addition it keeps the library as
// ordinary files in Documents/Emulate Everything (Игры, Обложки, Сохранения).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{Emitter, Manager};

// Files opened from Finder / dropped on the Dock icon wait here until the page picks them up
#[derive(Default)]
struct Opened { pending: Mutex<Vec<String>>, allowed: Mutex<Vec<String>> }

const SUBDIRS: [&str; 3] = ["Игры", "Обложки", "Сохранения"];

fn root() -> Result<PathBuf, String> {
    let docs = dirs::document_dir().ok_or("no Documents folder")?;
    let r = docs.join("Emulate Everything");
    for d in SUBDIRS { std::fs::create_dir_all(r.join(d)).map_err(|e| e.to_string())?; }
    Ok(r)
}

// Resolve a path inside the library folder; refuse anything that tries to leave it
fn inside(rel: &str) -> Result<PathBuf, String> {
    if rel.split(['/', '\\']).any(|p| p == "..") { return Err("bad path".into()); }
    Ok(root()?.join(rel))
}

#[tauri::command]
fn lib_root() -> Result<String, String> { Ok(root()?.to_string_lossy().into_owned()) }

#[tauri::command]
fn read_text(rel: String) -> Result<String, String> { std::fs::read_to_string(inside(&rel)?).map_err(|e| e.to_string()) }

#[tauri::command]
fn write_text(rel: String, text: String) -> Result<(), String> {
    let p = inside(&rel)?; let tmp = p.with_extension("tmp");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &p).map_err(|e| e.to_string())
}

// Binary body comes raw (no JSON), the target path in the "rel" header
#[tauri::command]
fn write_bytes(request: tauri::ipc::Request) -> Result<(), String> {
    let rel = request.headers().get("rel").and_then(|v| v.to_str().ok()).ok_or("no rel header")?;
    let rel = urlencoding::decode(rel).map_err(|e| e.to_string())?.into_owned();
    let tauri::ipc::InvokeBody::Raw(data) = request.body() else { return Err("expected raw body".into()) };
    let p = inside(&rel)?;
    if let Some(parent) = p.parent() { std::fs::create_dir_all(parent).map_err(|e| e.to_string())?; }
    std::fs::write(p, data).map_err(|e| e.to_string())
}

// Deleting moves files to the Trash, so nothing is lost by accident
#[tauri::command]
fn trash(rel: String) -> Result<(), String> {
    let p = inside(&rel)?;
    if !p.exists() { return Ok(()); }
    #[allow(unused_mut)]
    let mut ctx = trash::TrashContext::default();
    #[cfg(target_os = "macos")]
    {
        use trash::macos::{DeleteMethod, TrashContextExtMacos};
        ctx.set_delete_method(DeleteMethod::NsFileManager);
    }
    ctx.delete(p).map_err(|e| e.to_string())
}

// Show a file (or the whole library folder) in Finder / Explorer
#[tauri::command]
fn reveal(rel: String) -> Result<(), String> {
    let p = if rel.is_empty() { root()? } else { inside(&rel)? };
    #[cfg(target_os = "macos")]
    let r = if rel.is_empty() { std::process::Command::new("open").arg(&p).spawn() } else { std::process::Command::new("open").arg("-R").arg(&p).spawn() };
    #[cfg(target_os = "windows")]
    let r = std::process::Command::new("explorer").arg(format!("/select,{}", p.display())).spawn();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let r = std::process::Command::new("xdg-open").arg(p.parent().unwrap_or(&p)).spawn();
    r.map(|_| ()).map_err(|e| e.to_string())
}

#[tauri::command]
fn take_opened(state: tauri::State<Opened>) -> Vec<String> {
    let list: Vec<String> = state.pending.lock().unwrap().drain(..).collect();
    state.allowed.lock().unwrap().extend(list.iter().cloned());
    list
}

// Reads a file the user opened with the app (only those, nothing else outside the library)
#[tauri::command]
fn read_external(path: String, state: tauri::State<Opened>) -> Result<tauri::ipc::Response, String> {
    if !state.allowed.lock().unwrap().contains(&path) { return Err("not allowed".into()); }
    std::fs::read(&path).map(tauri::ipc::Response::new).map_err(|e| e.to_string())
}

fn main() {
    let app = tauri::Builder::default()
        .manage(Opened::default())
        .invoke_handler(tauri::generate_handler![lib_root, read_text, write_text, write_bytes, trash, reveal, take_opened, read_external])
        .build(tauri::generate_context!())
        .expect("error while running Emulate Everything");
    #[allow(unused_variables)]
    app.run(|handle, event| {
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        if let tauri::RunEvent::Opened { urls } = event {
            let paths: Vec<String> = urls.iter().filter_map(|u| u.to_file_path().ok()).map(|p| p.to_string_lossy().into_owned()).collect();
            handle.state::<Opened>().pending.lock().unwrap().extend(paths);
            let _ = handle.emit("open-files", ());
        }
    });
}
