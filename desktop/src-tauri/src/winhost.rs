// Windows programs on Windows itself (desktop app for Windows). No Wine here: programs run as they are.
// The commands for the page are the same as on the Mac (main.rs picks this module on Windows, wine.rs elsewhere),
// so the file screen, the program choice and the «Запускаю… → Запущено» button work the same way.
//
// Every library item still gets its own folder, Documents\Emulate Everything\Windows\w-<code> (Latin name on purpose:
// old programs stumble over Cyrillic paths):
//   files\<name>\   an unpacked archive with a program inside
//   prog\<name>.exe the item's own program or installer (a hard link to the library file — no second copy on disk)
//   ee-install-start  set when an installer starts: what appears in Program Files after it is "the installed program"
// Deleting the item moves the folder to the Recycle Bin.
//
// What runs: the started process and everything it starts (a launcher handing over to the game, an installer's
// «Run now»). Windows has no list of "a program's children" after the parent ends, so the list is kept here:
// every half second, any process whose parent is (or was) ours becomes ours too.

use std::collections::HashSet;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

pub use crate::wine::{bottle_rel, Paths};
use crate::wine::{ext_of, helper_dir, is_cnc_ddraw, is_inno, looks_installer, safe_ascii, skip_exe, sort_cands, stretch_ini, uses_ddraw};

type Handle = *mut c_void;

#[repr(C)]
struct ProcessEntry {
    size: u32, usage: u32, pid: u32, heap: usize, module: u32, threads: u32, parent: u32, pri: i32, flags: u32,
    exe: [u16; 260],
}

#[repr(C)]
struct ShellExecInfo {
    size: u32, mask: u32, hwnd: Handle, verb: *const u16, file: *const u16, params: *const u16, dir: *const u16,
    show: i32, inst: Handle, idlist: *mut c_void, class: *const u16, hkey: Handle, hotkey: u32, icon: Handle, process: Handle,
}

#[cfg_attr(windows, link(name = "kernel32"))]
extern "system" {
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> Handle;
    fn Process32FirstW(snap: Handle, e: *mut ProcessEntry) -> i32;
    fn Process32NextW(snap: Handle, e: *mut ProcessEntry) -> i32;
    fn CloseHandle(h: Handle) -> i32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
    fn TerminateProcess(h: Handle, code: u32) -> i32;
    fn WaitForSingleObject(h: Handle, ms: u32) -> u32;
    fn GetExitCodeProcess(h: Handle, code: *mut u32) -> i32;
    fn GetProcessId(h: Handle) -> u32;
    fn GetLastError() -> u32;
}
#[cfg_attr(windows, link(name = "user32"))]
extern "system" {
    fn EnumWindows(f: extern "system" fn(Handle, isize) -> i32, l: isize) -> i32;
    fn GetWindowThreadProcessId(w: Handle, pid: *mut u32) -> u32;
    fn IsWindowVisible(w: Handle) -> i32;
    fn GetWindowLongPtrW(w: Handle, index: i32) -> isize;
    fn GetWindow(w: Handle, cmd: u32) -> Handle;
}
#[cfg_attr(windows, link(name = "shell32"))]
extern "system" {
    fn ShellExecuteExW(info: *mut ShellExecInfo) -> i32;
}

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() }

/// No black console window for our own helper commands (reg, innoextract)
fn quiet(c: &mut Command) -> &mut Command {
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; c.creation_flags(0x0800_0000); }
    c
}

// ---------- what runs ----------

struct Track { ours: HashSet<u32> }
static TRACK: Mutex<Option<Track>> = Mutex::new(None);

/// All processes now: (pid, parent)
fn snapshot() -> Vec<(u32, u32)> {
    let mut v = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(0x2 /* processes */, 0);
        if snap.is_null() || snap as isize == -1 { return v; }
        let mut e: ProcessEntry = std::mem::zeroed();
        e.size = std::mem::size_of::<ProcessEntry>() as u32;
        let mut ok = Process32FirstW(snap, &mut e);
        while ok != 0 { v.push((e.pid, e.parent)); ok = Process32NextW(snap, &mut e); }
        CloseHandle(snap);
    }
    v
}

/// Brings the list of our processes up to date; returns those still running
fn refresh() -> HashSet<u32> {
    let mut g = TRACK.lock().unwrap();
    let Some(t) = g.as_mut() else { return HashSet::new() };
    let all = snapshot();
    let alive: HashSet<u32> = all.iter().map(|x| x.0).collect();
    loop {
        let before = t.ours.len();
        for (pid, parent) in &all { if t.ours.contains(parent) && *pid != 0 { t.ours.insert(*pid); } }
        if t.ours.len() == before { break; }
    }
    t.ours.iter().copied().filter(|p| alive.contains(p)).collect()
}

fn start_tracking(root: u32) { *TRACK.lock().unwrap() = Some(Track { ours: [root].into_iter().collect() }); }

extern "system" fn collect_window(w: Handle, l: isize) -> i32 {
    unsafe {
        let out = &mut *(l as *mut Vec<u32>);
        // ordinary visible top-level windows only: no hidden helper windows, no tool palettes, no owned dialogs' owners twice
        if IsWindowVisible(w) == 0 { return 1; }
        if GetWindowLongPtrW(w, -20 /* GWL_EXSTYLE */) & 0x80 /* WS_EX_TOOLWINDOW */ != 0 { return 1; }
        if !GetWindow(w, 4 /* GW_OWNER */).is_null() { return 1; }
        let mut pid = 0u32;
        GetWindowThreadProcessId(w, &mut pid);
        out.push(pid);
    }
    1
}

/// Has a program of ours put a window on screen?
pub fn window_shown(_p: &Paths) -> bool {
    let ours = refresh();
    if ours.is_empty() { return false; }
    let mut pids: Vec<u32> = Vec::new();
    unsafe { EnumWindows(collect_window, &mut pids as *mut Vec<u32> as isize); }
    pids.iter().any(|p| ours.contains(p))
}

/// Our processes running right now
pub fn wine_pids(_p: &Paths) -> Vec<i32> { refresh().into_iter().map(|x| x as i32).collect() }

/// After the program closed: wait until everything it started has ended too
pub fn wait_all(_p: &Paths, _id: &str) {
    while !refresh().is_empty() { std::thread::sleep(std::time::Duration::from_millis(500)); }
}

/// "Close by force": ends every process of ours
pub fn kill(_p: &Paths, _id: &str) {
    for pid in refresh() {
        unsafe {
            let h = OpenProcess(0x0001 /* PROCESS_TERMINATE */, 0, pid);
            if !h.is_null() { TerminateProcess(h, 1); CloseHandle(h); }
        }
    }
}

/// The started process: an ordinary child, or one started with administrator rights (asked by Windows itself)
pub enum Proc { Child(std::process::Child), Raw(isize) }

pub fn wait_code(p: &mut Proc) -> Option<i32> {
    match p {
        Proc::Child(c) => c.wait().ok().and_then(|s| s.code()),
        Proc::Raw(h) => unsafe {
            let h = *h as Handle;
            WaitForSingleObject(h, 0xFFFF_FFFF);
            let mut code = 0u32;
            let ok = GetExitCodeProcess(h, &mut code);
            CloseHandle(h);
            if ok != 0 { Some(code as i32) } else { None }
        },
    }
}

// ---------- preparing an item ----------

/// The item's file as a Windows path — on Windows a path is already real
pub fn to_unix(_bottle: &Path, win: &str) -> Option<PathBuf> { Some(PathBuf::from(win)) }

fn cand(p: &Path, root: &Path) -> serde_json::Value {
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let rel_dir = p.parent().and_then(|d| d.strip_prefix(root).ok()).map(|d| d.to_string_lossy().replace('\\', "/")).unwrap_or_default();
    let size = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    let installer = looks_installer(p);
    // an installer right at the top of an archive is what the archive is for, even when its name says «setup»
    let helper = (skip_exe(&name) || helper_dir(&rel_dir)) && !(installer && rel_dir.is_empty());
    serde_json::json!({ "path": p.to_string_lossy(), "name": name, "size": size,
        "installer": installer, "inno": is_inno(p), "helper": helper, "system": false })
}

/// All .exe/.msi/.bat below `dir` (without following links)
fn find_exes(dir: &Path, root: &Path, out: &mut Vec<serde_json::Value>, depth: u32) {
    if depth > 8 { return; }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let Ok(m) = std::fs::symlink_metadata(&p) else { continue };
        if m.file_type().is_symlink() { continue; }
        if m.is_dir() { find_exes(&p, root, out, depth + 1); }
        else if ["exe", "msi", "bat", "cmd"].contains(&ext_of(&p).as_str()) { out.push(cand(&p, root)); }
    }
}

/// Makes the item's folder ready and says what to run.
/// kind: "exe" — a single program or installer; "files" — unpacked archive. Disc images come in the next step.
pub fn prepare(p: &Paths, id: &str, source: &Path) -> Result<serde_json::Value, String> {
    let brel = bottle_rel(id);
    let bottle = p.lib_root.join(&brel);
    std::fs::create_dir_all(&bottle).map_err(|e| e.to_string())?;
    let ext = ext_of(source);
    let stem = source.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut cands = Vec::new();
    let kind;
    if ["zip", "rar", "7z", "tar", "gz", "tgz", "xz", "txz", "bz2"].contains(&ext.as_str()) {
        kind = "files";
        let dest = bottle.join("files").join(safe_ascii(&stem));
        if !dest.exists() {
            std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
            crate::retro::wine_note("распаковываю архив с программой…");
            if let Err(e) = crate::unpack_archive(source, &dest) { let _ = std::fs::remove_dir_all(&dest); return Err(format!("архив не распаковался: {e}")); }
        }
        find_exes(&dest, &dest, &mut cands, 0);
    } else if ["iso", "img", "bin", "mdf", "cue", "nrg", "ccd"].contains(&ext.as_str()) {
        return Err("Образы дисков с программами для Windows в версии для Windows запустятся в следующем шаге. На Mac они уже работают.".into());
    } else {
        kind = "exe";
        // the program gets a short Latin name in its own folder: old programs can't read paths like …\Файлы\Моя игра.exe
        let dir = bottle.join("prog");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let dst = dir.join(format!("{}.{}", safe_ascii(&stem), if ext.is_empty() { "exe".into() } else { ext.clone() }));
        if !dst.exists() && std::fs::hard_link(source, &dst).is_err() {
            std::fs::copy(source, &dst).map_err(|e| format!("не получилось подготовить программу: {e}"))?;
        }
        cands.push(cand(&dst, &dir));
    }
    sort_cands(&mut cands);
    Ok(serde_json::json!({ "bottle": brel, "kind": kind, "exes": cands }))
}

/// Folders where installers put programs
fn program_roots() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = Vec::new();
    for k in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
        if let Some(d) = std::env::var_os(k) { let d = PathBuf::from(d); if !v.contains(&d) { v.push(d); } }
    }
    if let Some(d) = std::env::var_os("LOCALAPPDATA") { v.push(PathBuf::from(d).join("Programs")); }
    v
}

/// Program folders that appeared or changed since the installer started
fn new_program_dirs(bottle: &Path) -> Vec<PathBuf> {
    let Ok(t0) = std::fs::metadata(bottle.join("ee-install-start")).and_then(|m| m.modified()) else { return Vec::new() };
    let t0 = t0 - std::time::Duration::from_secs(5);
    let mut out = Vec::new();
    for base in program_roots() {
        let Ok(rd) = std::fs::read_dir(&base) else { continue };
        for e in rd.flatten() {
            let Ok(m) = e.metadata() else { continue };
            if !m.is_dir() { continue; }
            let name = e.file_name().to_string_lossy().to_lowercase();
            if ["common files", "windowsapps", "windows defender", "windows nt", "internet explorer", "windows media player", "microsoft"].iter().any(|s| name.starts_with(s)) { continue; }
            let newer = |t: std::io::Result<std::time::SystemTime>| t.map(|t| t >= t0).unwrap_or(false);
            if newer(m.created()) || newer(m.modified()) { out.push(e.path()); }
        }
    }
    out
}

/// Programs to choose from after setup: unpacked into the item's folder, or new in Program Files since the installer started
pub fn installed_exes(bottle: &Path) -> Vec<serde_json::Value> {
    let mut out = Vec::new();
    let files = bottle.join("files");
    find_exes(&files, &files, &mut out, 0);
    for d in new_program_dirs(bottle) { find_exes(&d, &d, &mut out, 0); }
    sort_cands(&mut out);
    out
}

/// Written to the log when no program was found after setup
pub fn program_dirs(bottle: &Path) -> String {
    let v: Vec<String> = new_program_dirs(bottle).iter().map(|d| d.to_string_lossy().into_owned()).collect();
    if v.is_empty() { "новых папок нет".into() } else { v.join(", ") }
}

// ---------- what a program is ----------

fn head(file: &Path, n: usize) -> Vec<u8> {
    use std::io::Read;
    let mut b = Vec::new();
    if let Ok(f) = std::fs::File::open(file) { let _ = f.take(n as u64).read_to_end(&mut b); }
    b
}

/// The header of a Windows program: "NE" — 16-bit (Windows 3.x), "PE" — 32/64-bit, with the Windows version it was made for
fn exe_kind(file: &Path) -> Option<(&'static str, u16)> {
    let b = head(file, 4096);
    if b.len() < 0x40 || &b[..2] != b"MZ" { return None; }
    let off = u32::from_le_bytes([b[0x3c], b[0x3d], b[0x3e], b[0x3f]]) as usize;
    if off + 2 > b.len() { return None; }
    if &b[off..off + 2] == b"NE" { return Some(("NE", 3)); }
    if off + 24 + 50 > b.len() || &b[off..off + 4] != b"PE\0\0" { return None; }
    let o = off + 24 + 48;   // optional header: MajorSubsystemVersion
    Some(("PE", u16::from_le_bytes([b[o], b[o + 1]])))
}

/// Mentions one of these libraries inside (import table or loaded later): a sign of how the program draws
fn mentions_any(file: &Path, names: &[&[u8]]) -> bool {
    let b = head(file, 48 << 20);
    names.iter().any(|n| b.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n)))
}

/// Windows' own compatibility settings that help old programs, set once per program and only if none are set yet
/// (a person's own choice in the program's Properties stays). Made for Windows XP or older (version 5 and below):
/// colour handling for 8/16-bit colour games; an old game drawing with DirectDraw / Direct3D 8–9 also gets its
/// real pixels instead of a blurry enlarged picture.
fn compat_layers(file: &Path) {
    let Some(("PE", ver)) = exe_kind(file) else { return };
    if ver > 5 { return; }
    let key = r"HKCU\Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers";
    let path = file.to_string_lossy().into_owned();
    let has = quiet(Command::new("reg").args(["query", key, "/v", &path])).output().map(|o| o.status.success()).unwrap_or(false);
    if has { crate::retro::wine_note("у программы уже есть свои настройки совместимости — не трогаю"); return; }
    let game = mentions_any(file, &[b"ddraw.dll", b"d3d8.dll", b"d3d9.dll", b"d3dim.dll", b"dinput.dll", b"dinput8.dll"]);
    let flags = if game { "~ DWM8And16BitMitigation HIGHDPIAWARE" } else { "~ DWM8And16BitMitigation" };
    let ok = quiet(Command::new("reg").args(["add", key, "/v", &path, "/t", "REG_SZ", "/d", flags, "/f"])).output().map(|o| o.status.success()).unwrap_or(false);
    crate::retro::wine_note(&format!("старая программа (Windows {ver}.x): совместимость «{flags}»{}", if ok { "" } else { " — не получилось записать" }));
}

fn copy_dir(from: &Path, to: &Path) {
    let _ = std::fs::create_dir_all(to);
    let Ok(rd) = std::fs::read_dir(from) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() { copy_dir(&p, &to.join(e.file_name())); } else { let _ = std::fs::copy(&p, to.join(e.file_name())); }
    }
}

/// Old DirectDraw games: cnc-ddraw next to the program, stretched to the whole screen with proportions kept.
/// Only inside the item's own folder (never in Program Files). Same signs and marks as on the Mac (wine.rs).
fn stretch_setup(p: &Paths, bottle: &Path, file: &Path, on: bool) {
    let src = p.tools.join("cnc-ddraw");
    let Some(dir) = file.parent() else { return };
    if !dir.starts_with(bottle) { return; }
    let dll = dir.join("ddraw.dll");
    let mark = dir.join("ddraw.ee-stretch");
    let ini_mark = dir.join("ddraw.ee-ini");
    if !on || !uses_ddraw(file) || !src.join("ddraw.dll").exists() {
        if mark.exists() { let _ = std::fs::remove_file(&dll); let _ = std::fs::remove_file(&mark); crate::retro::wine_note("растягивание выключено: убрал cnc-ddraw"); }
        if ini_mark.exists() { let _ = std::fs::remove_file(dir.join("ddraw.ini")); let _ = std::fs::remove_file(&ini_mark); }
        return;
    }
    let ini = dir.join("ddraw.ini");
    if dll.exists() && !mark.exists() {
        // the program brought its own ddraw.dll: a cnc-ddraw gets our settings if it has none; anything else is left alone
        if !is_cnc_ddraw(&dll) { crate::retro::wine_note("у программы свой ddraw.dll — растягивание не трогаю"); return; }
        if !ini.exists() || ini_mark.exists() {
            let t = std::fs::read_to_string(src.join("ddraw.ini")).unwrap_or_default();
            if std::fs::write(&ini, stretch_ini(&t, &[])).is_ok() { let _ = std::fs::write(&ini_mark, "ddraw.ini here was put by Emulate Everything\r\n"); }
        }
        crate::retro::wine_note("у программы свой cnc-ddraw: растягиваю на весь экран");
        return;
    }
    let mut ok = std::fs::copy(src.join("ddraw.dll"), &dll).is_ok();
    if ok && !ini.exists() {
        let t = std::fs::read_to_string(src.join("ddraw.ini")).unwrap_or_default();
        ok = std::fs::write(&ini, stretch_ini(&t, &[])).is_ok();
    }
    if ok && src.join("Shaders").is_dir() && !dir.join("Shaders").exists() { copy_dir(&src.join("Shaders"), &dir.join("Shaders")); }
    if ok { let _ = std::fs::write(&mark, "ddraw.dll and ddraw.ini here were put by Emulate Everything (cnc-ddraw)\r\n"); }
    crate::retro::wine_note(if ok { "старая игра (DirectDraw): растягиваю на весь экран через cnc-ddraw" } else { "cnc-ddraw не удалось положить рядом с программой" });
}

// ---------- starting ----------

/// Starts a program as it is. `desktop` and `lang` are Wine's settings and mean nothing here.
pub fn run(p: &Paths, id: &str, target: &str, _desktop: Option<&str>, args: Option<&str>, stretch: bool, lang: Option<&str>) -> Result<Proc, String> {
    let bottle = p.lib_root.join(bottle_rel(id));
    let file = PathBuf::from(target);
    if !file.exists() { return Err(format!("файл не найден: {target}")); }
    if let Some(("NE", _)) = exe_kind(&file) {
        return Err("Это программа для Windows 3.1 (16-битная): современная Windows такие не запускает. Поддержка появится в следующем шаге.".into());
    }
    let dir = file.parent().map(|d| d.to_path_buf()).unwrap_or(bottle.clone());
    if lang.map(|l| l != "auto").unwrap_or(false) { crate::retro::wine_note("язык Windows в версии для Windows пока не меняется"); }
    let ext = ext_of(&file);
    let installer = ext == "msi" || looks_installer(&file);
    if installer {
        // what appears in Program Files from now on was put there by this installer
        let _ = std::fs::write(bottle.join("ee-install-start"), "installer started\r\n");
    } else if ext == "exe" {
        stretch_setup(p, &bottle, &file, stretch);
        compat_layers(&file);
    }
    let words = crate::wine::split_args(args.unwrap_or(""));
    let mut c = match ext.as_str() {
        "msi" => { let mut c = Command::new("msiexec"); c.arg("/i").arg(&file); c }
        "bat" | "cmd" => { let mut c = Command::new("cmd"); c.arg("/c").arg(&file); c }
        _ => Command::new(&file),
    };
    c.args(&words).current_dir(&dir);
    match c.spawn() {
        Ok(child) => { start_tracking(child.id()); Ok(Proc::Child(child)) }
        // 740: the program asks for administrator rights (most installers) — Windows itself asks the person
        Err(e) if e.raw_os_error() == Some(740) => {
            crate::retro::wine_note("программа просит права администратора — Windows спросит разрешение");
            run_as_admin(&file, &words, &dir)
        }
        Err(e) => Err(format!("Windows не запустила программу: {e}")),
    }
}

fn run_as_admin(file: &Path, words: &[String], dir: &Path) -> Result<Proc, String> {
    let quote = |w: &String| if w.is_empty() || w.contains(' ') || w.contains('\t') { format!("\"{w}\"") } else { w.clone() };
    let params: String = words.iter().map(quote).collect::<Vec<_>>().join(" ");
    let (verb, f, pa, d) = (wide("runas"), wide(&file.to_string_lossy()), wide(&params), wide(&dir.to_string_lossy()));
    unsafe {
        let mut info: ShellExecInfo = std::mem::zeroed();
        info.size = std::mem::size_of::<ShellExecInfo>() as u32;
        info.mask = 0x40 | 0x100;   // keep the process handle, wait until it has started
        info.verb = verb.as_ptr(); info.file = f.as_ptr(); info.params = pa.as_ptr(); info.dir = d.as_ptr();
        info.show = 1;
        if ShellExecuteExW(&mut info) == 0 || info.process.is_null() {
            let e = GetLastError();
            return Err(if e == 1223 { "Запуск отменён: Windows не получила разрешения на права администратора.".into() } else { format!("Windows не запустила программу (ошибка {e})") });
        }
        start_tracking(GetProcessId(info.process));
        Ok(Proc::Raw(info.process as isize))
    }
}

/// Unpacks an Inno Setup installer without running it (innoextract, a Windows program itself) into files\<name>
pub fn inno_unpack(p: &Paths, id: &str, installer: &str) -> Result<Vec<serde_json::Value>, String> {
    let tool = p.tools.join("innoextract.exe");
    if !tool.exists() { return Err("innoextract не найден рядом с приложением (папка engines\\tools)".into()); }
    let bottle = p.lib_root.join(bottle_rel(id));
    let src = PathBuf::from(installer);
    let stem = src.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let dest = bottle.join("files").join(safe_ascii(stem.trim_start_matches("setup_").trim_start_matches("setup")));
    std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
    let st = quiet(Command::new(&tool).args(["--extract", "--progress=0", "--color=0", "--silent"]).arg("--output-dir").arg(&dest).arg(&src))
        .status().map_err(|e| format!("innoextract не запустился: {e}"))?;
    let mut out = Vec::new();
    find_exes(&dest, &dest, &mut out, 0);
    if !st.success() && out.is_empty() {
        let _ = std::fs::remove_dir_all(&dest);
        return Err("этот установщик не получилось распаковать: похоже, он не Inno Setup".into());
    }
    sort_cands(&mut out);
    Ok(out)
}
