// Emulate Everything — desktop shell.
// Shows the same interface as the website; in addition it keeps the library as
// ordinary files in Documents/Emulate Everything (Файлы, Обложки, Сохранения).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod retro;
mod wine;
// Windows programs: through Wine on the Mac (wine.rs), as they are on Windows itself (winhost.rs) — same commands for the page
#[cfg(windows)]
mod winhost;
#[cfg(windows)]
use winhost as winplat;
#[cfg(not(windows))]
use wine as winplat;

use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{Emitter, Manager};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Shortcut, ShortcutState};

// Files opened from Finder / dropped on the Dock icon wait here until the page picks them up
#[derive(Default)]
struct Opened { pending: Mutex<Vec<String>>, allowed: Mutex<Vec<String>> }

const SUBDIRS: [&str; 3] = ["Файлы", "Обложки", "Сохранения"];
static MIGRATE: std::sync::Once = std::sync::Once::new();

// 26-11-21: the folder «Игры» became «Файлы» (the app runs any files, not only games).
// An older library is moved over once: the folder, the paths in library.json and the S: drive links of Windows bottles.
fn migrate_files_dir(r: &std::path::Path) {
    let old = r.join("Игры");
    let new = r.join("Файлы");
    if !old.is_dir() { return; }
    if !new.exists() {
        if std::fs::rename(&old, &new).is_err() { return; }
    } else {
        // both exist: move the old items over one by one, never overwriting anything
        if let Ok(rd) = std::fs::read_dir(&old) { for e in rd.flatten() {
            let to = new.join(e.file_name());
            if !to.exists() { let _ = std::fs::rename(e.path(), to); }
        } }
        let _ = std::fs::remove_dir(&old); // only succeeds if it is empty now
    }
    let lj = r.join("library.json");
    if let Ok(t) = std::fs::read_to_string(&lj) {
        if t.contains("\"Игры/") {
            let tmp = lj.with_extension("tmp");
            if std::fs::write(&tmp, t.replace("\"Игры/", "\"Файлы/")).is_ok() { let _ = std::fs::rename(&tmp, &lj); }
        }
    }
    if let Ok(rd) = std::fs::read_dir(r.join("Windows")) { for e in rd.flatten() {
        let s = e.path().join("dosdevices").join("s:");
        if let Ok(t) = std::fs::read_link(&s) {
            if let Ok(rest) = t.strip_prefix(&old) {
                let _ = std::fs::remove_file(&s);
                #[cfg(unix)] { let _ = std::os::unix::fs::symlink(new.join(rest), &s); }
            }
        }
    } }
}

fn root() -> Result<PathBuf, String> {
    let docs = dirs::document_dir().ok_or("no Documents folder")?;
    let r = docs.join("Emulate Everything");
    MIGRATE.call_once(|| migrate_files_dir(&r));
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
    // big files come in parts (so the page can show progress and doesn't hold the whole file in memory): append to what is there
    if request.headers().get("append").and_then(|v| v.to_str().ok()) == Some("1") {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new().append(true).open(&p).map_err(|e| e.to_string())?;
        return f.write_all(data).map_err(|e| e.to_string());
    }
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
fn launch_native(app: tauri::AppHandle, engine: String, rel: String, legend: String) -> Result<(), String> {
    let bin = engine_binary(&app, &engine)?;
    let game = inside(&rel)?;
    let mut cmd = std::process::Command::new(bin);
    cmd.arg(game);
    if engine == "ppsspp" {
        cmd.arg("--fullscreen"); // Esc = PPSSPP pause menu; ⌘Q closes the game (no accidental exit)
        // borderless window over the whole screen instead of a separate macOS fullscreen Space,
        // so our hint can be shown on top (known issue: top of the pause menu goes under the notch,
        // bottom under the Dock — to be solved by embedding the engine, "path B")
        cmd.env("SDL_VIDEO_MAC_FULLSCREEN_SPACES", "0");
        // don't let the engine put its window above everything — otherwise our hint can't be on top
        cmd.env("SDL_ALLOW_TOPMOST", "0");
        ppsspp_stick_on_arrows();
    }
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    // show the hint a moment later, when the game window is already up, so it lands on top
    { let app2 = app.clone(); let legend = legend.clone();
      std::thread::spawn(move || {
          std::thread::sleep(std::time::Duration::from_millis(1800));
          // windows on macOS may only be created on the main thread — creating it here crashed the app
          let app3 = app2.clone();
          let _ = app2.run_on_main_thread(move || show_overlay(&app3, &legend));
      }); }
    let _ = app.global_shortcut().register(Shortcut::new(None, Code::F1));
    std::thread::spawn(move || {
        let _ = child.wait();
        let _ = app.global_shortcut().unregister(Shortcut::new(None, Code::F1));
        let app4 = app.clone();
        let _ = app.run_on_main_thread(move || { if let Some(w) = app4.get_webview_window("overlay") { let _ = w.close(); } });
        let _ = app.emit("engine-closed", ());
    });
    Ok(())
}

// Small see-through strip with the controls at the bottom of the screen; clicks and keys pass through it
// PPSSPP keys: arrows drive only the analog stick (walking), the D-pad moves to I/J/K/L.
// Arrows on both at once broke games like Hellboy, where D-pad up opens the item menu while walking.
// Edits PPSSPP's own controls.ini where it already exists; other keys stay as the user set them.
fn ppsspp_stick_on_arrows() {
    let home = match dirs::home_dir() { Some(h) => h, None => return };
    let candidates = [
        home.join("Library/Application Support/PPSSPP/PSP/SYSTEM"),
        home.join(".config/ppsspp/PSP/SYSTEM"),
        home.join("Documents/PPSSPP/PSP/SYSTEM"),
    ];
    // keyboard codes: 19-22 = arrows up/down/left/right, 37 I, 38 J, 39 K, 40 L
    let arrows = ["1-19", "1-20", "1-21", "1-22"];
    let ijkl = ["1-37", "1-38", "1-39", "1-40"];
    let want = [
        ("An.Up", "1-19"), ("An.Down", "1-20"), ("An.Left", "1-21"), ("An.Right", "1-22"),
        ("Up", "1-37"), ("Down", "1-39"), ("Left", "1-38"), ("Right", "1-40"),
    ];
    for dir in candidates.iter() {
        if !dir.join("ppsspp.ini").exists() && !dir.join("controls.ini").exists() { continue; }
        let path = dir.join("controls.ini");
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let mut lines: Vec<String> = text.lines().map(|l| l.to_string()).collect();
        if !lines.iter().any(|l| l.trim() == "[ControlMapping]") { lines.push("[ControlMapping]".into()); }
        for (key, code) in want {
            // the stick gives up I/J/K/L, the D-pad gives up the arrows
            let drop: &[&str] = if key.starts_with("An.") { &ijkl } else { &arrows };
            match lines.iter().position(|l| l.split('=').next().map(|k| k.trim() == key).unwrap_or(false)) {
                Some(i) => {
                    let val = lines[i].splitn(2, '=').nth(1).unwrap_or("").trim().to_string();
                    let mut codes: Vec<String> = val.split(',').map(|v| v.trim().to_string())
                        .filter(|v| !v.is_empty() && !drop.contains(&v.as_str())).collect();
                    if !codes.iter().any(|v| v == code) { codes.push(code.to_string()); }
                    lines[i] = format!("{} = {}", key, codes.join(","));
                }
                None => {
                    let at = lines.iter().position(|l| l.trim() == "[ControlMapping]").unwrap() + 1;
                    lines.insert(at, format!("{} = {}", key, code));
                }
            }
        }
        let _ = std::fs::write(&path, lines.join("\n") + "\n");
    }
}

fn show_overlay(app: &tauri::AppHandle, legend: &str) {
    if let Some(w) = app.get_webview_window("overlay") { let _ = w.close(); }
    let (sw, sh, scale) = app.primary_monitor().ok().flatten()
        .map(|m| (m.size().width as f64, m.size().height as f64, m.scale_factor()))
        .unwrap_or((1440.0, 900.0, 1.0));
    let (w, h) = ((sw / scale - 80.0).min(1400.0), 64.0);
    let url = format!("overlay.html?l={}", urlencoding::encode(legend));
    if let Ok(win) = tauri::WebviewWindowBuilder::new(app, "overlay", tauri::WebviewUrl::App(url.into()))
        .title("controls").decorations(false).transparent(true).shadow(false)
        .always_on_top(true).visible_on_all_workspaces(true).skip_taskbar(true)
        .resizable(false).focused(false)
        .inner_size(w, h)
        .position((sw / scale - w) / 2.0, sh / scale - h - 110.0)
        .build()
    {
        let _ = win.set_ignore_cursor_events(true);
        let _ = win.set_always_on_top(true);
        #[cfg(target_os = "macos")]
        if let Ok(ns) = win.ns_window() {
            use objc::{msg_send, sel, sel_impl};
            let ns = ns as *mut objc::runtime::Object;
            // status-bar level + visible on every Space and over fullscreen windows
            unsafe {
                let _: () = msg_send![ns, setLevel: 25i64];
                let _: () = msg_send![ns, setCollectionBehavior: (1u64 | 16u64 | 256u64)];
            }
        }
    }
}

// Unpacks an archive from the library (zip / 7z / rar) with unpack_archive (bundled 7-Zip, else the system's
// `tar`), keeps the biggest disc image, trashes the archive.
#[tauri::command]
fn extract_game(rel: String, only_ps2: Option<bool>, disc: Option<bool>) -> Result<serde_json::Value, String> {
    let only_ps2 = only_ps2.unwrap_or(false);
    // disc: an archive that may hold a CD/DVD game of any system — unpacked once, kept as a ready disc;
    // if there is no disc image inside, everything is undone and the archive stays as it was
    let disc = disc.unwrap_or(false);
    let arc = inside(&rel)?;
    let stem = arc.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "game".into());
    let dest_rel = format!("Файлы/{}", stem);
    let dest = inside(&dest_rel)?;
    std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
    if let Err(e) = unpack_archive(&arc, &dest) { let _ = std::fs::remove_dir_all(&dest); return Err(e); }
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
    let (game, size) = match best {
        Some(b) => b,
        None => {
            if only_ps2 || disc { let _ = std::fs::remove_dir_all(&dest); }
            if disc { return Ok(serde_json::json!({ "none": true })); }
            return Err("в архиве нет образа диска".into());
        }
    };
    // PSP discs carry "PSP GAME" in the volume header at 0x8000
    let mut sys = serde_json::Value::Null;
    let ext = game.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
    if ext == "cso" || ext == "zso" || ext == "pbp" { sys = "PSP".into(); }
    else if let Ok(mut f) = std::fs::File::open(&game) {
        use std::io::{Read, Seek, SeekFrom};
        let mut buf = [0u8; 256];
        if f.seek(SeekFrom::Start(0x8000)).is_ok() && f.read_exact(&mut buf).is_ok() && buf.windows(8).any(|w| w == b"PSP GAME") { sys = "PSP".into(); }
    }
    if sys.is_null() { if let Some(s) = disc_system(&game) { sys = s.into(); } }
    // only checking whether it is a PS2 CD: if not, undo the unpacking and leave the archive alone
    if only_ps2 && sys != "PS2" {
        let _ = std::fs::remove_dir_all(&dest);
        return Ok(serde_json::json!({ "sys": sys }));
    }
    // a CD game (PS1, Sega CD …): which file the engine gets
    let (mut game, mut size) = (game, size);
    if disc && sys != "PSP" && sys != "PS2" && has_programs(&dest) {
        // programs next to the image (a DOS or Windows game with its CD): not a console disc — left as it was
        let _ = std::fs::remove_dir_all(&dest);
        return Ok(serde_json::json!({ "none": true }));
    }
    if disc && sys != "PSP" && sys != "PS2" {
        if sys == "PS1" { sys = "PlayStation".into(); }
        if sys.is_null() && is_sega_cd(&game) { sys = "Sega CD".into(); }
        if let Some((cue, files, tracks)) = find_cue(&dest, &game) {
            if files.len() == 1 && tracks <= 1 {
                // one data track: the .bin alone is the whole disc
                game = files[0].clone(); size = std::fs::metadata(&game).map(|m| m.len()).unwrap_or(size);
            } else {
                // several tracks (music on the disc): the .cue and its .bin files go together into one plain zip
                let zpath = free_name(&inside("Файлы")?, &format!("{stem} (диск)"), "zip");
                pack_stored(&cue, &files, &zpath)?;
                let _ = std::fs::remove_dir_all(&dest);
                size = std::fs::metadata(&zpath).map(|m| m.len()).unwrap_or(0);
                game = zpath;
            }
        }
    }
    let root = root()?;
    let game_rel = game.strip_prefix(&root).map_err(|e| e.to_string())?.to_string_lossy().replace('\\', "/");
    let _ = trash(rel);
    Ok(serde_json::json!({ "rel": game_rel, "size": size, "sys": sys }))
}

// A Windows archive that is only a bundle of installers (two or more, each a whole installer by itself — Inno Setup,
// NSIS, MSI — and no other program files): every installer becomes its own library file, the archive goes to the Trash.
// Anything else (a game folder, even with a setup.exe in it) is left as one item: {"none": true}.
#[tauri::command]
fn split_installers(rel: String) -> Result<serde_json::Value, String> {
    let arc = inside(&rel)?;
    let files = inside("Файлы")?;
    let tmp = free_name(&files, ".split", "tmp");
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    if let Err(e) = unpack_archive(&arc, &tmp) { let _ = std::fs::remove_dir_all(&tmp); return Err(e); }
    // every program-like file inside (a stray __MACOSX folder doesn't count)
    fn walk(dir: &std::path::Path, out: &mut Vec<PathBuf>, depth: u32) {
        if depth > 6 { return; }
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if p.file_name().map(|n| n == "__MACOSX").unwrap_or(false) { continue; }
            if p.is_dir() { walk(&p, out, depth + 1); continue; }
            let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
            if ["exe", "msi", "dll", "bat", "cmd", "com"].contains(&ext.as_str()) { out.push(p); }
        }
    }
    let mut progs = Vec::new(); walk(&tmp, &mut progs, 0);
    let all_installers = progs.len() >= 2 && progs.iter().all(|p| wine::standalone_installer(p));
    if !all_installers {
        let _ = std::fs::remove_dir_all(&tmp);
        return Ok(serde_json::json!({ "none": true }));
    }
    let mut out = Vec::new();
    for p in &progs {
        let stem = p.file_stem().map(|x| x.to_string_lossy().into_owned()).unwrap_or_else(|| "setup".into());
        let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
        let to = free_name(&files, &stem, &ext);
        if std::fs::rename(p, &to).is_err() { std::fs::copy(p, &to).map_err(|e| e.to_string())?; }
        let size = std::fs::metadata(&to).map(|m| m.len()).unwrap_or(0);
        let name = to.file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
        out.push(serde_json::json!({ "rel": format!("Файлы/{name}"), "name": name, "size": size }));
    }
    let _ = std::fs::remove_dir_all(&tmp);
    let _ = trash(rel);
    retro::page_note(&format!("архив с установщиками разобран на файлы: {}", out.len()));
    Ok(serde_json::json!({ "items": out }))
}

// 7-Zip bundled with the app (7z.exe + 7z.dll on Windows, 7zz on Mac), or while developing the copy in desktop/.
// It opens every kind of RAR (solid ones and ones with filters) that the system's own `tar` can't.
fn seven_zip() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?.to_path_buf();
    #[cfg(windows)]
    let cands = [dir.join("engines").join("tools").join("7zip").join("7z.exe"),
                 PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../engines-wine/tools/7zip/7z.exe"))];
    #[cfg(not(windows))]
    let cands = [dir.join("../Resources/engines/7zip/7zz"),
                 PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../engines-native/7zip/7zz"))];
    cands.into_iter().find(|p| p.is_file())
}

// Unpacks an archive (zip / 7z / rar / tar …) into a folder. First with the bundled 7-Zip; if it is missing
// or fails, the old way: the system's own `tar` (on Windows 7z archives by our own code, its `tar` can't open them).
fn unpack_archive(arc: &std::path::Path, dest: &std::path::Path) -> Result<(), String> {
    let mut sz_err: Option<String> = None;
    if let Some(sz) = seven_zip() {
        let mut cmd = std::process::Command::new(&sz);
        // -p_ : a protected archive fails at once instead of waiting for a password nobody can type
        cmd.arg("x").arg("-y").arg("-bso0").arg("-bsp0").arg("-p_").arg(format!("-o{}", dest.display()))
           .arg("--").arg(arc).stdin(std::process::Stdio::null());
        #[cfg(windows)]
        { use std::os::windows::process::CommandExt; cmd.creation_flags(0x0800_0000); }
        match cmd.output() {
            Ok(o) if o.status.success() => return Ok(()),
            Ok(o) => {
                let t = String::from_utf8_lossy(&o.stderr).trim().to_string();
                sz_err = Some(if t.is_empty() { format!("7-Zip: код {}", o.status.code().unwrap_or(-1)) } else { t });
            }
            Err(e) => sz_err = Some(e.to_string()),
        }
    }
    match unpack_archive_old(arc, dest) {
        Ok(()) => Ok(()),
        Err(e) => Err(sz_err.unwrap_or(e)),
    }
}

fn unpack_archive_old(arc: &std::path::Path, dest: &std::path::Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::io::Read;
        let mut head = [0u8; 6];
        if let Ok(mut f) = std::fs::File::open(arc) { let _ = f.read(&mut head); }
        if head == [0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C] {
            return sevenz_rust2::decompress_file(arc, dest).map_err(|e| format!("7z: {e}"));
        }
    }
    let mut cmd = std::process::Command::new("tar");
    cmd.arg("-xf").arg(arc).arg("-C").arg(dest);
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; cmd.creation_flags(0x0800_0000); } // no black console window
    let out = cmd.output().map_err(|e| e.to_string())?;
    if !out.status.success() { return Err(String::from_utf8_lossy(&out.stderr).trim().to_string()); }
    Ok(())
}

// Any DOS / Windows program in the unpacked folder?
fn has_programs(dir: &std::path::Path) -> bool {
    std::fs::read_dir(dir).map(|rd| rd.flatten().any(|e| {
        let p = e.path();
        if p.is_dir() { return has_programs(&p); }
        p.extension().map(|x| matches!(x.to_string_lossy().to_lowercase().as_str(), "exe" | "com" | "bat" | "msi")).unwrap_or(false)
    })).unwrap_or(false)
}

// Sega CD discs start with "SEGADISCSYSTEM" (plain image) or have it after the 16-byte sector header (raw .bin)
fn is_sega_cd(path: &std::path::Path) -> bool {
    use std::io::Read;
    let mut b = [0u8; 48];
    std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut b)).is_ok()
        && (b[0..14] == *b"SEGADISCSYSTEM" || b[16..30] == *b"SEGADISCSYSTEM")
}

// The .cue next to the disc: which files it names (in its own folder) and how many tracks it has.
// Prefers the .cue that names the biggest image; any readable .cue otherwise.
fn find_cue(dir: &std::path::Path, image: &std::path::Path) -> Option<(PathBuf, Vec<PathBuf>, usize)> {
    fn cues(d: &std::path::Path, out: &mut Vec<PathBuf>) {
        if let Ok(rd) = std::fs::read_dir(d) { for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() { cues(&p, out); }
            else if p.extension().map(|x| x.to_string_lossy().eq_ignore_ascii_case("cue")).unwrap_or(false) { out.push(p); }
        } }
    }
    let mut list = Vec::new(); cues(dir, &mut list);
    let mut found: Vec<(PathBuf, Vec<PathBuf>, usize)> = Vec::new();
    for cue in list {
        let Ok(bytes) = std::fs::read(&cue) else { continue };
        let text = String::from_utf8_lossy(&bytes);
        let base = cue.parent().unwrap_or(dir).to_path_buf();
        let (mut files, mut tracks) = (Vec::new(), 0usize);
        for line in text.lines() {
            let l = line.trim();
            if l.len() >= 5 && l[..5].eq_ignore_ascii_case("TRACK") { tracks += 1; }
            if l.len() >= 4 && l[..4].eq_ignore_ascii_case("FILE") {
                let rest = l[4..].trim();
                let name = if let Some(r) = rest.strip_prefix('"') { r.split('"').next().unwrap_or("") } else { rest.split_whitespace().next().unwrap_or("") };
                if name.is_empty() { continue; }
                let mut p = base.join(name.replace('\\', "/"));
                // names in a .cue are often in another letter case than the files themselves
                if !p.is_file() {
                    let want = std::path::Path::new(name).file_name().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
                    if let Some(hit) = std::fs::read_dir(&base).ok().and_then(|rd| rd.flatten().map(|e| e.path())
                        .find(|q| q.file_name().map(|x| x.to_string_lossy().to_lowercase() == want).unwrap_or(false))) { p = hit; }
                }
                if p.is_file() && !files.contains(&p) { files.push(p); }
            }
        }
        if !files.is_empty() { found.push((cue, files, tracks)); }
    }
    let i = found.iter().position(|(_, f, _)| f.iter().any(|p| p == image)).unwrap_or(0);
    if found.is_empty() { None } else { Some(found.swap_remove(i)) }
}

// A free file name in a folder: "name.ext", or "name 2.ext", "name 3.ext" …
fn free_name(dir: &std::path::Path, name: &str, ext: &str) -> PathBuf {
    let mut p = dir.join(format!("{name}.{ext}"));
    let mut n = 2;
    while p.exists() { p = dir.join(format!("{name} {n}.{ext}")); n += 1; }
    p
}

// The .cue and its tracks into one zip without compression (quick to write, quick for the engine to read)
fn pack_stored(cue: &std::path::Path, files: &[PathBuf], to: &std::path::Path) -> Result<(), String> {
    let base = cue.parent().unwrap_or(std::path::Path::new("")).to_path_buf();
    let name_of = |p: &std::path::Path| p.strip_prefix(&base).map(|r| r.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| p.file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default());
    let out = std::fs::File::create(to).map_err(|e| e.to_string())?;
    let mut zw = zip::ZipWriter::new(std::io::BufWriter::new(out));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let res = (|| -> Result<(), String> {
        for p in std::iter::once(&cue.to_path_buf()).chain(files.iter()) {
            zw.start_file(name_of(p), opts).map_err(|e| e.to_string())?;
            let mut src = std::fs::File::open(p).map_err(|e| e.to_string())?;
            std::io::copy(&mut src, &mut zw).map_err(|e| e.to_string())?;
        }
        zw.finish().map_err(|e| e.to_string())?;
        Ok(())
    })();
    if res.is_err() { let _ = std::fs::remove_file(to); }
    res
}

// ---------- Windows: library files reach the window over a small local web server ----------
// The window's own way of reading files from disk (the asset protocol) is very slow on Windows for big
// files: a 600 MB CD took minutes behind a grey screen. A tiny server on this computer only (127.0.0.1),
// on a random port and behind a random key in every address, gives them at full speed.
#[cfg(windows)]
mod libhttp {
    use std::sync::OnceLock;
    static BASE: OnceLock<String> = OnceLock::new();
    pub fn base() -> Option<String> { BASE.get().cloned() }
    pub fn start(root: std::path::PathBuf) {
        let Ok(server) = tiny_http::Server::http("127.0.0.1:0") else { return };
        let Some(port) = server.server_addr().to_ip().map(|a| a.port()) else { return };
        let key = {
            use std::hash::{BuildHasher, Hasher};
            let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
            let mut out = String::new();
            for i in 0..2u8 { let mut h = std::collections::hash_map::RandomState::new().build_hasher(); h.write_u128(t); h.write_u8(i); h.write_u32(std::process::id()); out.push_str(&format!("{:016x}", h.finish())); }
            out
        };
        let _ = BASE.set(format!("http://127.0.0.1:{port}/{key}/"));
        std::thread::spawn(move || {
            for req in server.incoming_requests() {
                let (root, key) = (root.clone(), key.clone());
                std::thread::spawn(move || serve(req, &root, &key));
            }
        });
    }
    fn serve(req: tiny_http::Request, root: &std::path::Path, key: &str) {
        let h = |k: &str, v: &str| tiny_http::Header::from_bytes(k.as_bytes(), v.as_bytes()).unwrap();
        let cors = h("Access-Control-Allow-Origin", "*");
        if *req.method() == tiny_http::Method::Options {
            let _ = req.respond(tiny_http::Response::empty(204).with_header(cors).with_header(h("Access-Control-Allow-Headers", "*"))
                .with_header(h("Access-Control-Allow-Private-Network", "true")));
            return;
        }
        let path = req.url().split('?').next().unwrap_or("").to_string();
        let rel = path.strip_prefix(&format!("/{key}/")).map(|r| r.split('/')
            .map(|s| urlencoding::decode(s).map(|c| c.into_owned()).unwrap_or_default()).collect::<Vec<_>>());
        let file = rel.filter(|parts| !parts.is_empty() && parts.iter().all(|s| !s.is_empty() && s != ".." && s != "." && !s.contains('\\') && !s.contains(':')))
            .map(|parts| parts.iter().fold(root.to_path_buf(), |p, s| p.join(s)))
            .and_then(|p| std::fs::File::open(p).ok());
        match file {
            // the size goes in the header (not in chunks), so the window can show how much has arrived
            Some(f) => { let _ = req.respond(tiny_http::Response::from_file(f).with_chunked_threshold(usize::MAX)
                .with_header(cors).with_header(h("Content-Type", "application/octet-stream"))); }
            None => { let _ = req.respond(tiny_http::Response::empty(404).with_header(cors)); }
        }
    }
}

// Where the window gets library files fast: the local server's address on Windows, nothing elsewhere
#[tauri::command]
fn lib_http() -> Option<String> {
    #[cfg(windows)]
    { if libhttp::base().is_none() { if let Ok(r) = root() { libhttp::start(r); } } return libhttp::base(); }
    #[allow(unreachable_code)]
    None
}

// Which PlayStation a disc image is for: reads SYSTEM.CNF from the disc's file table.
// "BOOT2 = …" → PS2, "BOOT = …" → PS1. Works for plain .iso (2048-byte sectors) and raw CD .bin (2352).
fn disc_system(path: &std::path::Path) -> Option<&'static str> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    // (sector size, offset of the data inside a sector): iso, raw mode 1, raw mode 2
    for (ss, off) in [(2048u64, 0u64), (2352, 16), (2352, 24)] {
        let mut read = |lba: u64, len: usize| -> Option<Vec<u8>> {
            let mut out = Vec::with_capacity(len);
            let mut lba = lba;
            while out.len() < len {
                let mut buf = vec![0u8; 2048];
                f.seek(SeekFrom::Start(lba * ss + off)).ok()?;
                f.read_exact(&mut buf).ok()?;
                out.extend_from_slice(&buf); lba += 1;
            }
            out.truncate(len); Some(out)
        };
        let pvd = match read(16, 2048) { Some(p) => p, None => continue };
        if &pvd[1..6] != b"CD001" { continue; }
        let root_lba = u32::from_le_bytes(pvd[158..162].try_into().ok()?) as u64;
        let root_len = (u32::from_le_bytes(pvd[166..170].try_into().ok()?) as usize).min(64 * 2048);
        let dir = read(root_lba, root_len)?;
        let mut i = 0;
        while i < dir.len() {
            let n = dir[i] as usize;
            if n == 0 { i = (i / 2048 + 1) * 2048; continue; } // records don't cross sector borders
            if i + 33 > dir.len() { break; }
            let name_len = dir[i + 32] as usize;
            let name = String::from_utf8_lossy(&dir[i + 33..(i + 33 + name_len).min(dir.len())]).to_uppercase();
            if name.starts_with("SYSTEM.CNF") {
                let lba = u32::from_le_bytes(dir[i + 2..i + 6].try_into().ok()?) as u64;
                let len = (u32::from_le_bytes(dir[i + 10..i + 14].try_into().ok()?) as usize).min(4096);
                let cnf = String::from_utf8_lossy(&read(lba, len)?).to_uppercase();
                return if cnf.contains("BOOT2") { Some("PS2") } else if cnf.contains("BOOT") { Some("PS1") } else { None };
            }
            i += n;
        }
        return None;
    }
    None
}

// ---------- built-in engine ("path B"): the core draws inside our own window ----------
// Engine files live in the bundle: Resources/engines/<engine>-core/ (the core library + system/ folder)
fn core_files(app: &tauri::AppHandle, engine: &str) -> Result<(PathBuf, PathBuf), String> {
    let base = app.path().resource_dir().map_err(|e| e.to_string())?.join("engines").join(format!("{engine}-core"));
    let lib = std::fs::read_dir(&base).map_err(|_| format!("встроенный движок {engine} не найден (папка engines-native/{engine}-core)"))?
        .flatten().map(|e| e.path())
        .find(|p| p.extension().map(|x| x == "dylib" || x == "dll" || x == "so").unwrap_or(false))
        .ok_or(format!("в папке {engine}-core нет файла ядра"))?;
    Ok((lib, base.join("system")))
}

// A raw CD image (.bin) comes with a small table of contents (.cue). Engines like Play! can only read
// the disc through the .cue, so when one lies next to the image, the engine gets the .cue.
fn with_cue(game: PathBuf) -> PathBuf {
    let ext = game.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
    if ext != "bin" && ext != "img" { return game; }
    let same = game.with_extension("cue");
    if same.is_file() { return same; }
    let cues: Vec<PathBuf> = game.parent().and_then(|d| std::fs::read_dir(d).ok()).map(|rd| rd.flatten().map(|e| e.path())
        .filter(|p| p.extension().map(|x| x.to_string_lossy().eq_ignore_ascii_case("cue")).unwrap_or(false)).collect()).unwrap_or_default();
    if cues.len() == 1 { cues[0].clone() } else { game }
}

#[tauri::command]
async fn core_start(app: tauri::AppHandle, engine: String, rel: String) -> Result<serde_json::Value, String> {
    let (lib, system) = core_files(&app, &engine)?;
    let game = with_cue(inside(&rel)?);
    let saves = root()?.join("Сохранения").join(engine.to_uppercase());
    // engine log next to the library, started fresh for every game (after a crash: read its last lines)
    retro::log_open(&root()?.join("engine-log.txt"), &format!("движок {engine} · {}", game.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
    // settings per engine; the picture stays at the console's own size — light enough to pass to the page every frame
    let o = |k: &str, v: &str| (k.to_string(), v.to_string());
    let options = match engine.as_str() {
        "ppsspp" => vec![o("ppsspp_internal_resolution", "480x272")],
        // PCEE2 on Mac: no OpenGL, and its "software" mode still needs Vulkan to show the picture → try Metal
        "pcee2" => vec![o("pcsx2_renderer", "metal")],
        // PS2: engine defaults (native size); if the engine offers a choice of renderer, OpenGL is picked by itself
        _ => vec![],
    };
    // loading a game can take a few seconds: done off the async workers
    let name = engine.clone();
    tauri::async_runtime::spawn_blocking(move || retro::start(retro::Start { name, core: lib, system, saves, game, options }))
        .await.map_err(|e| e.to_string())??;
    if let Some(w) = app.get_webview_window("main") { let _ = w.set_fullscreen(true); }
    Ok(serde_json::json!({ "aspect": *retro::shared().aspect.lock().unwrap() }))
}

// Latest picture: 12-byte header (width, height, number) + RGBA pixels; empty if nothing new since `seq`
#[tauri::command]
async fn core_frame(seq: u32) -> tauri::ipc::Response {
    let f = retro::shared().frame.lock().unwrap();
    if f.w == 0 || f.seq == seq { return tauri::ipc::Response::new(Vec::new()); }
    let mut out = Vec::with_capacity(12 + f.rgba.len());
    out.extend_from_slice(&f.w.to_le_bytes()); out.extend_from_slice(&f.h.to_le_bytes()); out.extend_from_slice(&f.seq.to_le_bytes());
    out.extend_from_slice(&f.rgba);
    tauri::ipc::Response::new(out)
}

#[tauri::command]
async fn core_input(buttons: u32, ax: i32, ay: i32, rx: Option<i32>, ry: Option<i32>, fast: bool) {
    use std::sync::atomic::Ordering::Relaxed;
    let s = retro::shared();
    s.buttons.store(buttons, Relaxed); s.ax.store(ax.clamp(-32767, 32767), Relaxed); s.ay.store(ay.clamp(-32767, 32767), Relaxed);
    s.rx.store(rx.unwrap_or(0).clamp(-32767, 32767), Relaxed); s.ry.store(ry.unwrap_or(0).clamp(-32767, 32767), Relaxed); s.fast.store(fast, Relaxed);
}

// «На весь экран» on the browser-engine game page: the app window itself goes fullscreen / back
#[tauri::command]
async fn win_fullscreen(app: tauri::AppHandle, on: bool) {
    if let Some(w) = app.get_webview_window("main") { let _ = w.set_fullscreen(on); }
}

// «Сообщить о проблеме»: open the prepared GitHub issue page in the person's own browser (only pages of our repository)
#[tauri::command]
fn open_report(url: String) -> Result<(), String> {
    if !url.starts_with("https://github.com/oz-the-magician/emulate-everything/issues/new?") { return Err("bad url".into()); }
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg(&url).spawn();
    #[cfg(target_os = "windows")]
    let r = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", &url]).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let r = std::process::Command::new("xdg-open").arg(&url).spawn();
    r.map(|_| ()).map_err(|e| e.to_string())
}

// A note from the game page into the engine log
#[tauri::command]
async fn core_log(text: String) { if let Ok(r) = root() { retro::ensure_log(&r.join("engine-log.txt")); } retro::page_note(&text); }

#[tauri::command]
async fn core_pause(on: bool) { retro::shared().paused.store(on, std::sync::atomic::Ordering::SeqCst); }

#[tauri::command]
async fn core_stop(app: tauri::AppHandle) {
    let _ = tauri::async_runtime::spawn_blocking(retro::stop).await;
    if let Some(w) = app.get_webview_window("main") { let _ = w.set_fullscreen(false); }
}

#[tauri::command]
async fn core_status() -> serde_json::Value {
    let s = retro::shared();
    serde_json::json!({ "running": s.running.load(std::sync::atomic::Ordering::SeqCst), "error": s.error.lock().unwrap().clone() })
}

// ---------- Windows programs through Wine (Mac) ----------
// Wine lives in the bundle (Resources/engines/wine: runtime + dxmt), put there by pack-wine.sh after the build;
// while developing it is taken straight from desktop/engines-wine.
fn wine_paths(app: &tauri::AppHandle) -> Result<wine::Paths, String> {
    // Windows: no Wine; the helpers (cnc-ddraw, innoextract) lie next to the app in engines\tools
    // (the portable build puts them there), while developing — in desktop/engines-wine/tools
    #[cfg(windows)]
    {
        let _ = app;
        let exe_dir = std::env::current_exe().map_err(|e| e.to_string())?.parent().map(|d| d.to_path_buf()).ok_or("no app folder")?;
        let near = exe_dir.join("engines").join("tools");
        let tools = if near.exists() { near } else { PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../engines-wine/tools")) };
        return Ok(wine::Paths { wine: PathBuf::new(), tools, lib_root: root()? });
    }
    #[allow(unreachable_code)]
    let res = app.path().resource_dir().map_err(|e| e.to_string())?.join("engines").join("wine");
    let dev = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../engines-wine"));
    let base = if res.join("runtime").exists() { res } else { dev };
    Ok(wine::Paths { wine: base.join("runtime"), tools: base.join("tools"), lib_root: root()? })
}
static WIN_BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
// Number of the current Windows run: a watcher looks after its own run only and leaves as soon as a newer one
// has started (a program opened right after its installer must not be ended by the installer's watcher)
static WIN_RUN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

// Prepares the item's own Windows (first time ~1 minute) and lists what can be started
#[tauri::command]
async fn win_prepare(app: tauri::AppHandle, id: String, rel: String) -> Result<serde_json::Value, String> {
    let p = wine_paths(&app)?;
    let src = inside(&rel)?;
    retro::log_open(&root()?.join("engine-log.txt"), &format!("{} · подготовка · {}", if cfg!(windows) { "Windows" } else { "Wine" }, src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
    let r = tauri::async_runtime::spawn_blocking(move || winplat::prepare(&p, &id, &src)).await.map_err(|e| e.to_string())?;
    if let Err(e) = &r { retro::wine_note(&format!("не получилось: {e}")); }
    r
}

// What the chosen program is: an old DirectDraw game (can be stretched to the whole screen)? made for which country's Windows?
#[tauri::command]
async fn win_inspect(id: String, target: String) -> Result<serde_json::Value, String> {
    let b = root()?.join(wine::bottle_rel(&id));
    tauri::async_runtime::spawn_blocking(move || match winplat::to_unix(&b, &target) {
        // d3d: an old 3D game (DirectX 1–7), d3d8: Direct3D 8 — on Windows both get DxWrapper; bits: 16 / 32 / 64
        Some(f) => serde_json::json!({ "ddraw": wine::uses_ddraw(&f), "lang": wine::guess_lang(&f),
            "d3d": wine::uses_d3d7(&f), "d3d8": wine::uses_d3d8(&f), "bits": wine::exe_bits(&f) }),
        None => serde_json::json!({ "ddraw": false, "lang": null, "d3d": false, "d3d8": false, "bits": null }),
    }).await.map_err(|e| e.to_string())
}

// A program for Mac (an .app inside an archive): unpacked once into the library (Mac/m-…), then opened by macOS itself.
// Nothing is emulated — on a Mac it is a native program; the library only keeps it in one place with the rest.
fn find_app(dir: &std::path::Path) -> Option<PathBuf> {
    // the shallowest .app with Contents/Info.plist (an .app may hold other .app inside — the outer one is the program)
    let mut level = vec![dir.to_path_buf()];
    for _ in 0..5 {
        let mut next = Vec::new();
        for d in &level {
            let Ok(rd) = std::fs::read_dir(d) else { continue };
            let mut items: Vec<_> = rd.flatten().map(|e| e.path()).collect();
            items.sort();
            for p in items {
                let Ok(m) = std::fs::symlink_metadata(&p) else { continue };
                if !m.is_dir() || p.file_name().map(|n| n == "__MACOSX").unwrap_or(false) { continue; }
                if p.extension().map(|x| x.eq_ignore_ascii_case("app")).unwrap_or(false) && p.join("Contents").join("Info.plist").exists() { return Some(p); }
                next.push(p);
            }
        }
        level = next;
    }
    None
}

#[tauri::command]
async fn mac_open(id: String, rel: String) -> Result<serde_json::Value, String> {
    let r = root()?;
    let src = inside(&rel)?;
    retro::log_open(&r.join("engine-log.txt"), &format!("Mac · {}", src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
    let res = tauri::async_runtime::spawn_blocking(move || -> Result<serde_json::Value, String> {
        #[cfg(not(target_os = "macos"))]
        { let _ = (&r, &src, &id); return Err("Это программа для Mac: она запускается только на Mac.".into()); }
        #[cfg(target_os = "macos")]
        {
            let dir_rel = format!("Mac/m-{:012x}", wine::id_hash(&id));
            let dest = r.join(&dir_rel);
            if find_app(&dest).is_none() {
                let _ = std::fs::remove_dir_all(&dest);
                std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
                retro::page_note("распаковываю программу для Mac…");
                // ditto keeps what a Mac program needs (permissions, links, signatures); other archives — unpack_archive
                let zip = src.extension().map(|x| x.eq_ignore_ascii_case("zip")).unwrap_or(false);
                let res = if zip {
                    let out = std::process::Command::new("ditto").arg("-x").arg("-k").arg(&src).arg(&dest).output().map_err(|e| e.to_string())?;
                    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
                } else { unpack_archive(&src, &dest) };
                if let Err(e) = res {
                    let _ = std::fs::remove_dir_all(&dest);
                    return Err(format!("архив не распаковался: {e}"));
                }
            }
            let app = find_app(&dest).ok_or("В архиве не нашлось программы для Mac (.app).")?;
            let name = app.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            retro::page_note(&format!("открываю {}", app.strip_prefix(&r).unwrap_or(&app).display()));
            let st = std::process::Command::new("open").arg(&app).output().map_err(|e| e.to_string())?;
            if !st.status.success() {
                let why = String::from_utf8_lossy(&st.stderr).trim().to_string();
                retro::page_note(&format!("macOS не открыла программу: {why}"));
                return Err("macOS не открыла эту программу. Возможно, она сделана для другой версии macOS или повреждена (подробности в журнале).".into());
            }
            Ok(serde_json::json!({ "dir": dir_rel, "app": name, "size": wine::dir_size(&dest) }))
        }
    }).await.map_err(|e| e.to_string())?;
    if let Err(e) = &res { retro::page_note(&format!("не получилось: {e}")); }
    res
}

// Programs found in C: after an installer has run
#[tauri::command]
async fn win_exes(id: String) -> Result<serde_json::Value, String> {
    let r = root()?;
    retro::ensure_log(&r.join("engine-log.txt"));
    let b = r.join(wine::bottle_rel(&id));
    let list = tauri::async_runtime::spawn_blocking(move || {
        let l = winplat::installed_exes(&b);
        retro::wine_note(&format!("поиск программ: найдено {}; в Program Files: {}", l.len(), winplat::program_dirs(&b)));
        l
    }).await.map_err(|e| e.to_string())?;
    Ok(serde_json::Value::Array(list))
}

#[tauri::command]
async fn win_size(id: String) -> Result<u64, String> {
    let b = root()?.join(wine::bottle_rel(&id));
    tauri::async_runtime::spawn_blocking(move || wine::dir_size(&b)).await.map_err(|e| e.to_string())
}

// Starts a program in its bottle, in its own window; the page hears "win-closed" when everything in the bottle has ended
#[tauri::command]
fn win_run(app: tauri::AppHandle, id: String, target: String, desktop: Option<String>, args: Option<String>, stretch: Option<bool>, old3d: Option<bool>, lang: Option<String>, title: String) -> Result<(), String> {
    use std::sync::atomic::Ordering::SeqCst;
    if WIN_BUSY.swap(true, SeqCst) { return Err("уже открыта другая программа Windows — сначала закройте её".into()); }
    let p = match wine_paths(&app) { Ok(p) => p, Err(e) => { WIN_BUSY.store(false, SeqCst); return Err(e); } };
    retro::log_open(&root()?.join("engine-log.txt"), &format!("{} · {title} · {target}{}{}", if cfg!(windows) { "Windows" } else { "Wine" }, args.as_deref().filter(|a| !a.trim().is_empty()).map(|a| format!(" · параметры: {a}")).unwrap_or_default(), desktop.as_deref().map(|d| format!(" · окно {d}")).unwrap_or_default()));
    let mut child = match winplat::run(&p, &id, &target, desktop.as_deref(), args.as_deref(), stretch.unwrap_or(true), old3d.unwrap_or(true), lang.as_deref()) {
        Ok(c) => c,
        Err(e) => { WIN_BUSY.store(false, SeqCst); retro::wine_note(&format!("не запустилось: {e}")); return Err(e); }
    };
    // One watcher for the whole run:
    // · tells the page when program windows appear («Запущено»);
    // · when the started process has ended (an installer, a launcher, a program closed by its red button) and no
    //   window of ours is left for CLEANUP_S seconds, ends whatever is still running in the background of this Windows
    //   (updaters, tray helpers, services) — otherwise the run would never end and the button would spin forever.
    // A launcher (.bat with «start», a game launcher) ends at once and the real program is still starting up —
    // heavier games under Wine need several seconds before their first window. So while no window has appeared
    // yet in this run, wait longer (STARTUP_S); once windows have come and gone, CLEANUP_S is enough.
    // If everything in this Windows ends by itself, wait_all below returns earlier anyway.
    const CLEANUP_S: u64 = 15;
    const STARTUP_S: u64 = 60;
    let run_no = WIN_RUN.fetch_add(1, SeqCst) + 1;
    let shown = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let main_done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    {
        let (app, id, p, shown, main_done) = (app.clone(), id.clone(), p.clone(), shown.clone(), main_done.clone());
        std::thread::spawn(move || {
            let t0 = std::time::Instant::now();
            let mut prev = false;
            let mut quiet_since: Option<std::time::Instant> = None;
            // what runs in this Windows, to notice a program started after the windows went away
            // (an installer's «Run now», a launcher handing over): that one gets the long wait for its window
            let mut known: std::collections::HashSet<i32> = std::collections::HashSet::new();
            let mut limit = STARTUP_S;
            let mut tick: u64 = 0;
            while WIN_BUSY.load(SeqCst) && WIN_RUN.load(SeqCst) == run_no {
                let now = winplat::window_shown(&p);
                if now && !prev {
                    if !shown.swap(true, SeqCst) { retro::wine_note(&format!("окно программы появилось через {:.1} с", t0.elapsed().as_secs_f64())); }
                    let _ = app.emit("win-shown", serde_json::json!({ "id": id }));
                }
                // the windows are gone after the started process has ended: the page shows «Закрываю…»
                // (if a new window appears — a launcher handing over to the game — it becomes «Запущено» again)
                if prev && !now && main_done.load(SeqCst) { let _ = app.emit("win-hidden", serde_json::json!({ "id": id })); }
                prev = now;
                tick += 1;
                if now || !main_done.load(SeqCst) {
                    quiet_since = None;
                    limit = if shown.load(SeqCst) { CLEANUP_S } else { STARTUP_S };
                    // while the program runs, look at the process list only now and then (every 5 s) — enough
                    // to know what was there before the windows went away, and no load during play
                    if tick % 10 == 1 { known = winplat::wine_pids(&p).into_iter().collect(); }
                } else {
                    let pids: std::collections::HashSet<i32> = winplat::wine_pids(&p).into_iter().collect();
                    if !known.is_empty() && pids.iter().any(|x| !known.contains(x)) {
                        // a new program has just started in this Windows: give it time to open its window
                        if limit != STARTUP_S || quiet_since.is_some() { retro::wine_note("окон нет, но запустилась новая программа — жду её окно"); }
                        quiet_since = Some(std::time::Instant::now());
                        limit = STARTUP_S;
                    } else {
                        let q = *quiet_since.get_or_insert_with(std::time::Instant::now);
                        if q.elapsed().as_secs() >= limit {
                            retro::wine_note(&format!("окон нет {limit} с, а в фоне что-то осталось — завершаю фоновые процессы"));
                            winplat::kill(&p, &id);
                            return;
                        }
                    }
                    known = pids;
                }
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
        });
    }
    std::thread::spawn(move || {
        let code = winplat::wait_code(&mut child);
        main_done.store(true, SeqCst);
        retro::wine_note(&format!("программа закрылась (код {:?}), жду остальные процессы", code));
        // an installer often opens the installed program at the end: tell the page whether a window is still open
        std::thread::sleep(std::time::Duration::from_millis(1500));
        let open_now = winplat::window_shown(&p);
        let _ = app.emit("win-main-exited", serde_json::json!({ "id": id, "code": code, "open": open_now, "shown": shown.load(SeqCst) }));
        winplat::wait_all(&p, &id);
        retro::wine_note(if cfg!(windows) { "программа и всё, что она запустила, закрылись" } else { "Wine остановлен" });
        WIN_BUSY.store(false, SeqCst);
        let _ = app.emit("win-closed", serde_json::json!({ "id": id, "code": code, "shown": shown.load(SeqCst), "err": retro::last_err() }));
    });
    Ok(())
}

// An installer that crashes under Wine: unpack it without running (Inno Setup, via innoextract)
#[tauri::command]
async fn win_unpack(app: tauri::AppHandle, id: String, target: String) -> Result<serde_json::Value, String> {
    use std::sync::atomic::Ordering::SeqCst;
    if WIN_BUSY.swap(true, SeqCst) { return Err("сейчас открыта программа Windows — сначала закройте её".into()); }
    let p = match wine_paths(&app) { Ok(p) => p, Err(e) => { WIN_BUSY.store(false, SeqCst); return Err(e); } };
    if let Ok(r) = root() { retro::log_open(&r.join("engine-log.txt"), &format!("{} · распаковка установщика · {target}", if cfg!(windows) { "Windows" } else { "Wine" })); }
    let r = tauri::async_runtime::spawn_blocking(move || winplat::inno_unpack(&p, &id, &target)).await.map_err(|e| e.to_string());
    WIN_BUSY.store(false, SeqCst);
    let r = r?;
    match &r { Ok(v) => retro::wine_note(&format!("распаковано, программ найдено: {}", v.len())), Err(e) => retro::wine_note(&format!("не получилось: {e}")) }
    r.map(serde_json::Value::Array)
}

// What the installer put in: the program's name and uninstaller from Windows' list (Windows app; on the Mac nothing)
#[tauri::command]
async fn win_installed(id: String) -> Result<serde_json::Value, String> {
    let b = root()?.join(wine::bottle_rel(&id));
    tauri::async_runtime::spawn_blocking(move || winplat::installed_info(&b)).await.map_err(|e| e.to_string())
}

// Before deleting an item: its disc out of the virtual drive (Windows app)
#[tauri::command]
async fn win_release(app: tauri::AppHandle, id: String) -> Result<(), String> {
    let p = wine_paths(&app)?;
    tauri::async_runtime::spawn_blocking(move || winplat::release(&p, &id)).await.map_err(|e| e.to_string())
}

// Deleting an item whose program Windows has in its list of installed programs: its own uninstaller first
#[tauri::command]
async fn win_uninstall(app: tauri::AppHandle, id: String) -> Result<(), String> {
    let p = wine_paths(&app)?;
    if let Ok(r) = root() { retro::log_open(&r.join("engine-log.txt"), "Windows · удаление программы"); }
    tauri::async_runtime::spawn_blocking(move || winplat::uninstall(&p, &id)).await.map_err(|e| e.to_string())?
}

// "Close by force": ends everything running in this item's Windows
#[tauri::command]
async fn win_kill(app: tauri::AppHandle, id: String) -> Result<(), String> {
    let p = wine_paths(&app)?;
    retro::wine_note("закрыть принудительно");
    tauri::async_runtime::spawn_blocking(move || winplat::kill(&p, &id)).await.map_err(|e| e.to_string())
}

fn main() {
    let app = tauri::Builder::default()
        .manage(Opened::default())
        // F1 while a game is running: show / hide the controls strip
        .plugin(tauri_plugin_global_shortcut::Builder::new().with_handler(|app, _sc, ev| {
            if ev.state() == ShortcutState::Pressed {
                if let Some(w) = app.get_webview_window("overlay") { let _ = w.emit("toggle", ()); }
            }
        }).build())
        .invoke_handler(tauri::generate_handler![lib_root, read_text, write_text, write_bytes, trash, reveal, take_opened, read_external, launch_native, extract_game, split_installers, win_installed, win_release, win_uninstall,
            core_start, core_frame, core_input, core_pause, core_stop, core_status, core_log, win_fullscreen,
            win_prepare, win_exes, win_size, win_run, win_kill, win_unpack, win_inspect, mac_open, open_report, lib_http])
        .build(tauri::generate_context!())
        .expect("error while running Emulate Everything");
    #[allow(unused_variables)]
    app.run(|handle, event| {
        // a disc image left in Windows' virtual drive comes out when the app closes (Windows app; nothing on the Mac)
        if matches!(event, tauri::RunEvent::Exit) { winplat::eject_disc(); }
        // closing the app while an engine is stuck inside a game: leave at once, without the usual
        // tidy-up that would touch the still-running engine (that crashed: "quit unexpectedly")
        if matches!(event, tauri::RunEvent::Exit | tauri::RunEvent::ExitRequested { .. })
            && retro::shared().running.load(std::sync::atomic::Ordering::SeqCst) {
            retro::stop();
            if retro::shared().running.load(std::sync::atomic::Ordering::SeqCst) {
                #[cfg(unix)] unsafe { libc::_exit(0); }
                #[cfg(not(unix))] std::process::exit(0);
            }
        }
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        if let tauri::RunEvent::Opened { urls } = event {
            let paths: Vec<String> = urls.iter().filter_map(|u| u.to_file_path().ok()).map(|p| p.to_string_lossy().into_owned()).collect();
            handle.state::<Opened>().pending.lock().unwrap().extend(paths);
            let _ = handle.emit("open-files", ());
        }
    });
}
