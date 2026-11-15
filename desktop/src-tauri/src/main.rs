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

// Native engines (PSP, later PS2) live inside the app bundle: Resources/engines/<name>/...
fn engine_binary(app: &tauri::AppHandle, engine: &str) -> Result<PathBuf, String> {
    let base = app.path().resource_dir().map_err(|e| e.to_string())?.join("engines").join(engine);
    #[cfg(target_os = "macos")]
    {
        // find the first *.app in the folder and run its main executable
        let entries = std::fs::read_dir(&base).map_err(|e| format!("движок {engine} не найден: {e}"))?;
        for e in entries.flatten() {
            let p = e.path();
            if p.extension().map(|x| x == "app").unwrap_or(false) {
                let macos = p.join("Contents").join("MacOS");
                if let Some(bin) = std::fs::read_dir(&macos).map_err(|e| e.to_string())?.flatten().map(|x| x.path()).find(|x| x.is_file()) {
                    return Ok(bin);
                }
            }
        }
        Err(format!("в папке движка {engine} нет программы"))
    }
    #[cfg(not(target_os = "macos"))]
    { Err("пока только для Mac".into()) }
}

// Opens a game from the library in a native engine window; tells the page when the window is closed
#[tauri::command]
fn launch_native(app: tauri::AppHandle, engine: String, rel: String) -> Result<(), String> {
    let bin = engine_binary(&app, &engine)?;
    let game = inside(&rel)?;
    let mut cmd = std::process::Command::new(bin);
    cmd.arg(game);
    if engine == "ppsspp" { cmd.arg("--escape-exit"); }
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    std::thread::spawn(move || { let _ = child.wait(); let _ = app.emit("engine-closed", ()); });
    Ok(())
}

// Unpacks an archive from the library (zip / 7z / rar) with the system's built-in `tar`
// (bsdtar on macOS and Windows reads all three), keeps the biggest disc image, trashes the archive.
#[tauri::command]
fn extract_game(rel: String) -> Result<serde_json::Value, String> {
    let arc = inside(&rel)?;
    let stem = arc.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "game".into());
    let dest_rel = format!("Игры/{}", stem);
    let dest = inside(&dest_rel)?;
    std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
    let out = std::process::Command::new("tar").arg("-xf").arg(&arc).arg("-C").arg(&dest).output().map_err(|e| e.to_string())?;
    if !out.status.success() { return Err(String::from_utf8_lossy(&out.stderr).trim().to_string()); }
    // find the biggest disc image inside
    fn walk(dir: &std::path::Path, best: &mut Option<(PathBuf, u64)>) {
        if let Ok(rd) = std::fs::read_dir(dir) { for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() { walk(&p, best); continue; }
            let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
            if ["iso", "cso", "zso", "pbp", "chd", "bin", "img"].contains(&ext.as_str()) {
                let sz = e.metadata().map(|m| m.len()).unwrap_or(0);
                if best.as_ref().map(|b| sz > b.1).unwrap_or(true) { *best = Some((p, sz)); }
            }
        } }
    }
    let mut best = None; walk(&dest, &mut best);
    let (game, size) = best.ok_or("в архиве нет образа диска")?;
    // PSP discs carry "PSP GAME" in the volume header at 0x8000
    let mut sys = serde_json::Value::Null;
    let ext = game.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
    if ext == "cso" || ext == "zso" || ext == "pbp" { sys = "PSP".into(); }
    else if let Ok(mut f) = std::fs::File::open(&game) {
        use std::io::{Read, Seek, SeekFrom};
        let mut buf = [0u8; 256];
        if f.seek(SeekFrom::Start(0x8000)).is_ok() && f.read_exact(&mut buf).is_ok() && buf.windows(8).any(|w| w == b"PSP GAME") { sys = "PSP".into(); }
    }
    let root = root()?;
    let game_rel = game.strip_prefix(&root).map_err(|e| e.to_string())?.to_string_lossy().replace('\\', "/");
    let _ = trash(rel);
    Ok(serde_json::json!({ "rel": game_rel, "size": size, "sys": sys }))
}

fn main() {
    let app = tauri::Builder::default()
        .manage(Opened::default())
        .invoke_handler(tauri::generate_handler![lib_root, read_text, write_text, write_bytes, trash, reveal, take_opened, read_external, launch_native, extract_game])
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
