// Windows programs on Windows itself (desktop app for Windows). No Wine here: programs run as they are.
// The commands for the page are the same as on the Mac (main.rs picks this module on Windows, wine.rs elsewhere),
// so the file screen, the program choice and the «Запускаю… → Запущено» button work the same way.
//
// Every library item still gets its own folder, Documents\Emulate Everything\Windows\w-<code> (Latin name on purpose:
// old programs stumble over Cyrillic paths):
//   files\<name>\   an unpacked archive with a program inside
//   prog\<name>.exe the item's own program or installer (a hard link to the library file — no second copy on disk)
//   ee-install-start  set when an installer starts: what appears in Program Files after it is "the installed program"
//   app\<name>\     where Inno Setup and NSIS installers are told to install (inside the library, deleted with the item)
//   disc\disc.iso    a disc image, plugged into Windows' own virtual drive (drive.txt: its letter). It stays in, like a real
//                    disc in a drive, until another item is started, the item is deleted or the app closes
//   installed.json   name and uninstaller of what the installer put in, from Windows' list of installed programs
// Deleting the item moves the folder to the Recycle Bin.
//
// What runs: the started process and everything it starts (a launcher handing over to the game, an installer's
// «Run now»). Windows has no list of "a program's children" after the parent ends, so the list is kept here:
// every half second, any process whose parent is (or was) ours becomes ours too. A helper that lives shorter than
// that can hide its children from the list — so any program started from the item's disc counts as ours as well.

use std::collections::HashSet;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

pub use crate::wine::{bottle_rel, Paths};
use crate::wine::{autorun_target, ext_of, helper_dir, is_cnc_ddraw, is_inno, looks_installer, safe_ascii, skip_exe, sort_cands, stretch_ini, uses_d3d7, uses_d3d8, uses_ddraw};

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
    fn GetACP() -> u32;
    fn QueryFullProcessImageNameW(h: Handle, flags: u32, name: *mut u16, size: *mut u32) -> i32;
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

struct Track { ours: HashSet<u32>, drive: Option<char>, checked: HashSet<u32> }
static TRACK: Mutex<Option<Track>> = Mutex::new(None);

/// The disc in the virtual drive now: its image and drive letter (one disc at a time)
static DISC: Mutex<Option<(PathBuf, char)>> = Mutex::new(None);

/// Where a running process's program lies, e.g. "E:\SETUP.EXE" (None when Windows won't say)
fn image_path(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(0x1000 /* PROCESS_QUERY_LIMITED_INFORMATION */, 0, pid);
        if h.is_null() { return None; }
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut n);
        CloseHandle(h);
        if ok == 0 { return None; }
        Some(String::from_utf16_lossy(&buf[..n as usize]))
    }
}

fn on_drive(path: &str, d: char) -> bool {
    let mut c = path.chars();
    matches!((c.next(), c.next()), (Some(x), Some(':')) if x.eq_ignore_ascii_case(&d))
}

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
    // a program started from the item's disc is ours, whoever started it (a helper that came and went between two
    // looks, or Windows itself): every new process is looked at once
    if let Some(d) = t.drive {
        t.checked.retain(|x| alive.contains(x));
        for (pid, _) in &all {
            if *pid == 0 || t.ours.contains(pid) || !t.checked.insert(*pid) { continue; }
            if image_path(*pid).map_or(false, |path| on_drive(&path, d)) { t.ours.insert(*pid); }
        }
    }
    loop {
        let before = t.ours.len();
        for (pid, parent) in &all { if t.ours.contains(parent) && *pid != 0 { t.ours.insert(*pid); } }
        if t.ours.len() == before { break; }
    }
    t.ours.iter().copied().filter(|p| alive.contains(p)).collect()
}

fn start_tracking(root: u32) {
    let drive = DISC.lock().unwrap().as_ref().map(|d| d.1);
    *TRACK.lock().unwrap() = Some(Track { ours: [root].into_iter().collect(), drive, checked: HashSet::new() });
}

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

/// After the program closed: wait until everything it started has ended too.
/// The disc stays in the drive: an installer may still be at work in a way we can't see (Windows Installer,
/// a second setup started by the first one) and would lose its files. It comes out when another item starts,
/// when the item is deleted, or when the app closes.
pub fn wait_all(_p: &Paths, _id: &str) {
    while !refresh().is_empty() { std::thread::sleep(std::time::Duration::from_millis(250)); }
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
pub fn to_unix(bottle: &Path, win: &str) -> Option<PathBuf> { Some(PathBuf::from(disc_path(bottle, win))) }

// ---------- disc images: Windows' own virtual drive ----------
// The image is plugged in with Windows' own Mount-DiskImage (Windows 8 and later; no administrator rights for an ISO).
// Programs then see a real CD/DVD drive — what old installers and disc checks look for. The image stays in the item's
// folder as disc\disc.iso: a hard link to the library file (no second copy), or a converted copy of a raw CD image
// (.bin/.img/.mdf with 2352- or 2448-byte sectors). disc\drive.txt keeps the letter the paths were written with,
// so the item still works when Windows gives the disc another letter next time.

fn ps(script: &str) -> Result<String, String> {
    let out = quiet(Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script]))
        .output().map_err(|e| format!("PowerShell не запустился: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !out.status.success() { return Err(String::from_utf8_lossy(&out.stderr).lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("ошибка PowerShell").to_string()); }
    Ok(text)
}
fn ps_quote(p: &Path) -> String { format!("'{}'", p.to_string_lossy().replace('\'', "''")) }

fn disc_file(bottle: &Path) -> PathBuf { bottle.join("disc").join("disc.iso") }

/// Plugs the item's disc in (or finds it already plugged in) and returns its drive letter
fn mount(iso: &Path) -> Result<char, String> {
    // one disc at a time, as in a real drive: another item's disc comes out first
    let cur = DISC.lock().unwrap().clone();
    if let Some((other, _)) = cur { if other != iso { dismount(&other); } }
    let s = format!("$i={}; $d=Get-DiskImage -ImagePath $i; if(-not $d.Attached){{$d=Mount-DiskImage -ImagePath $i -Access ReadOnly -PassThru}}; \
        $l=$null; for($k=0; $k -lt 40 -and -not $l; $k++){{ $l=($d | Get-Volume -ErrorAction SilentlyContinue).DriveLetter; if(-not $l){{ Start-Sleep -Milliseconds 250; $d=Get-DiskImage -ImagePath $i }} }}; $l", ps_quote(iso));
    let out = ps(&s)?;
    let l = out.chars().rev().find(|c| c.is_ascii_alphabetic()).map(|c| c.to_ascii_uppercase())
        .ok_or_else(|| "Windows подключила образ, но не дала ему букву диска".to_string())?;
    *DISC.lock().unwrap() = Some((iso.to_path_buf(), l));
    Ok(l)
}

fn dismount(iso: &Path) {
    let _ = ps(&format!("Dismount-DiskImage -ImagePath {} | Out-Null", ps_quote(iso)));
    let mut g = DISC.lock().unwrap();
    if g.as_ref().map_or(false, |d| d.0 == iso) { *g = None; }
}

/// Takes the item's disc out of the virtual drive (before deleting the item)
fn unmount(bottle: &Path) {
    let iso = disc_file(bottle);
    if iso.exists() { dismount(&iso); }
}

/// Takes out whatever disc is in the drive (another item starts, or the app closes)
pub fn eject_disc() {
    let cur = DISC.lock().unwrap().clone();
    if let Some((iso, _)) = cur { crate::retro::wine_note("вынимаю диск из виртуального привода"); dismount(&iso); }
}

/// A path on the item's disc as it is now: the disc plugged in, its letter put in place of the remembered one
fn disc_path(bottle: &Path, win: &str) -> String {
    let iso = disc_file(bottle);
    if !iso.exists() { return win.to_string(); }
    let Ok(now) = mount(&iso) else { return win.to_string() };
    let was = std::fs::read_to_string(bottle.join("disc").join("drive.txt")).ok().and_then(|t| t.trim().chars().next()).unwrap_or(now);
    let mut c = win.chars();
    match (c.next(), c.next()) {
        (Some(d), Some(':')) if d.eq_ignore_ascii_case(&was) && !d.eq_ignore_ascii_case(&now) => format!("{now}:{}", &win[2..]),
        _ => win.to_string(),
    }
}

/// Raw CD image: sector size and where the 2048 data bytes sit in each sector; None — an ordinary 2048-byte image
fn raw_layout(f: &Path) -> Option<(u64, u64)> {
    const SYNC: [u8; 12] = [0, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0];
    let b = head(f, 2448 * 2 + 16);
    if b.len() < 2448 + 16 || b[..12] != SYNC { return None; }
    let size = if b[2352..2364] == SYNC { 2352 } else if b[2448..2460] == SYNC { 2448 } else { return None };
    Some((size, if b[15] == 2 { 24 } else { 16 }))   // mode 2 (XA): 8 more header bytes before the data
}

/// An image Windows can plug in: ISO 9660 or UDF in 2048-byte sectors
fn plain_image(f: &Path) -> bool {
    let b = head(f, 0x8010);
    b.len() > 0x8006 && (&b[0x8001..0x8006] == b"CD001" || &b[0x8001..0x8006] == b"BEA01")
}

/// disc\disc.iso for the item: linked when the image is already plain, otherwise rebuilt from the raw sectors (once)
fn disc_iso(bottle: &Path, source: &Path) -> Result<PathBuf, String> {
    let iso = disc_file(bottle);
    if iso.exists() { return Ok(iso); }
    std::fs::create_dir_all(iso.parent().unwrap()).map_err(|e| e.to_string())?;
    if plain_image(source) {
        if std::fs::hard_link(source, &iso).is_err() { std::fs::copy(source, &iso).map_err(|e| format!("не получилось подготовить образ: {e}"))?; }
        return Ok(iso);
    }
    let Some((size, off)) = raw_layout(source) else {
        return Err("Этот образ диска Windows подключить не может: формат не похож на обычный CD или DVD. Если у вас есть тот же диск в .iso — добавьте его.".into());
    };
    crate::retro::wine_note("перевожу образ диска в обычный .iso (один раз)…");
    use std::io::{Read, Write};
    let tmp = iso.with_extension("part");
    let res = (|| -> std::io::Result<()> {
        let mut r = std::io::BufReader::with_capacity(1 << 20, std::fs::File::open(source)?);
        let mut w = std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(&tmp)?);
        let mut sec = vec![0u8; size as usize];
        loop {
            match r.read_exact(&mut sec) { Ok(()) => {}, Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break, Err(e) => return Err(e) }
            w.write_all(&sec[off as usize..off as usize + 2048])?;
        }
        w.flush()
    })();
    if let Err(e) = res { let _ = std::fs::remove_file(&tmp); return Err(format!("образ диска не прочитался: {e}")); }
    std::fs::rename(&tmp, &iso).map_err(|e| e.to_string())?;
    Ok(iso)
}

/// Before deleting the item: the disc out of the drive, so its folder can go to the Recycle Bin
pub fn release(p: &Paths, id: &str) { unmount(&p.lib_root.join(bottle_rel(id))); }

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
    } else if ["iso", "img", "bin", "mdf"].contains(&ext.as_str()) {
        kind = "disc";
        crate::retro::wine_note("подключаю образ диска…");
        let iso = disc_iso(&bottle, source)?;
        let l = mount(&iso).map_err(|e| format!("Windows не подключила образ диска: {e}"))?;
        let _ = std::fs::write(bottle.join("disc").join("drive.txt"), l.to_string());
        crate::retro::wine_note(&format!("диск подключён как {l}:"));
        let root = PathBuf::from(format!("{l}:\\"));
        // what the disc itself suggests to start (autorun.inf: open=…), then the other programs on it
        if let Some(auto) = autorun_target(&root) {
            cands.push(serde_json::json!({ "path": format!("{l}:\\{auto}"), "name": auto.rsplit('\\').next().unwrap_or(&auto), "size": 0,
                "installer": true, "helper": false, "system": false, "autorun": true }));
        }
        let mut found = Vec::new();
        find_exes(&root, &root, &mut found, 5);
        let auto = cands.first().and_then(|x| x["path"].as_str()).map(|s| s.to_lowercase());
        cands.extend(found.into_iter().filter(|x| x["path"].as_str().map(|s| Some(s.to_lowercase()) != auto).unwrap_or(true)));
    } else if ["cue", "nrg", "ccd"].contains(&ext.as_str()) {
        return Err("Такой образ диска Windows подключить не может. Нужен один файл образа: .iso (или .bin, .img, .mdf).".into());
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
    if kind != "disc" { sort_cands(&mut cands); }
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
    for sub in ["files", "app"] { let d = bottle.join(sub); find_exes(&d, &d, &mut out, 0); }
    for d in new_program_dirs(bottle) { find_exes(&d, &d, &mut out, 0); }
    sort_cands(&mut out);
    out
}

/// Written to the log when no program was found after setup
pub fn program_dirs(bottle: &Path) -> String {
    let v: Vec<String> = new_program_dirs(bottle).iter().map(|d| d.to_string_lossy().into_owned()).collect();
    if v.is_empty() { "новых папок нет".into() } else { v.join(", ") }
}

// ---------- what the installer put in: Windows' list of installed programs ----------

/// The installed program's name and uninstaller, from Windows' own list («Programs and Features»): the entry whose
/// folder is the item's app\ folder or one that appeared in Program Files with this installer. Kept in installed.json.
pub fn installed_info(bottle: &Path) -> serde_json::Value {
    let mut dirs: Vec<(String, bool)> = vec![(bottle.join("app").to_string_lossy().to_lowercase(), false)];
    for d in new_program_dirs(bottle) { dirs.push((d.to_string_lossy().to_lowercase(), true)); }
    let script = "$k='HKLM:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\*','HKLM:\\Software\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\*','HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\*'; \
        @(Get-ItemProperty $k -ErrorAction SilentlyContinue | Where-Object { $_.DisplayName -and $_.UninstallString } | ForEach-Object { [pscustomobject]@{ n=[string]$_.DisplayName; u=[string]$_.UninstallString; l=[string]$_.InstallLocation } }) | ConvertTo-Json -Compress";
    let list: Vec<serde_json::Value> = match ps(script).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) {
        Some(serde_json::Value::Array(a)) => a, Some(v @ serde_json::Value::Object(_)) => vec![v], _ => Vec::new(),
    };
    let norm = |s: &str| s.trim().trim_matches('"').trim_end_matches('\\').to_lowercase();
    for e in &list {
        let (n, u, l) = (e["n"].as_str().unwrap_or(""), e["u"].as_str().unwrap_or(""), norm(e["l"].as_str().unwrap_or("")));
        let uexe = norm(u.trim_start_matches('"').split('"').next().unwrap_or(""));
        for (d, external) in &dirs {
            let inside = |x: &str| !x.is_empty() && (x == d || x.starts_with(&format!("{d}\\")));
            if inside(&l) || inside(&uexe) {
                let v = serde_json::json!({ "name": n, "uninstall": u, "external": external });
                let _ = std::fs::write(bottle.join("installed.json"), v.to_string());
                return v;
            }
        }
    }
    std::fs::read_to_string(bottle.join("installed.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(serde_json::Value::Null)
}

/// Runs the installed program's own uninstaller and waits for it (Windows asks for administrator rights itself)
pub fn uninstall(p: &Paths, id: &str) -> Result<(), String> {
    let bottle = p.lib_root.join(bottle_rel(id));
    let info: serde_json::Value = std::fs::read_to_string(bottle.join("installed.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).ok_or("деинсталлятор не найден")?;
    let line = info["uninstall"].as_str().filter(|s| !s.trim().is_empty()).ok_or("деинсталлятор не найден")?.to_string();
    crate::retro::wine_note(&format!("деинсталлятор: {line}"));
    // «start /wait» goes through the Windows shell: an uninstaller that needs administrator rights gets Windows' own prompt
    let mut c = Command::new("cmd");
    #[cfg(windows)] { use std::os::windows::process::CommandExt; c.raw_arg(format!("/C start \"\" /wait {line}")); }
    #[cfg(not(windows))] { c.arg("/C").arg(&line); }
    let st = quiet(&mut c).status().map_err(|e| format!("деинсталлятор не запустился: {e}"))?;
    crate::retro::wine_note(&format!("деинсталлятор закрылся (код {:?})", st.code()));
    Ok(())
}

/// Installers that can be told where to install: Inno Setup (/DIR="…") and NSIS (/D=… — always last, never quoted)
fn is_nsis(file: &Path) -> bool { head(file, 3 << 20).windows(8).any(|w| w == b"Nullsoft") }
enum InstallDir { Inno(String), Nsis(String) }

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
    // cnc-ddraw is for 2D games only: a 3D game (Direct3D 1–7) gets DxWrapper instead (old3d_setup)
    if !on || !uses_ddraw(file) || uses_d3d7(file) || !src.join("ddraw.dll").exists() {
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


/// Old 3D games (Direct3D 1–7 through DirectDraw, and Direct3D 8): DxWrapper (zlib, github.com/elishacloud/dxwrapper)
/// next to the program turns their drawing into Direct3D 9, which today's graphics drivers handle well (old Direct3D
/// often shows black screens, missing textures or crashes there). Same rules as cnc-ddraw: only inside the item's own
/// folder, never over a library the program brought itself, taken away again when switched off.
/// dxwrapper.ee-files lists what was put here, so only our own files are ever removed.
fn old3d_setup(p: &Paths, bottle: &Path, file: &Path, on: bool) {
    let src = p.tools.join("dxwrapper");
    let Some(dir) = file.parent() else { return };
    if !dir.starts_with(bottle) { return; }
    let list = dir.join("dxwrapper.ee-files");
    let ours: Vec<String> = std::fs::read_to_string(&list).unwrap_or_default().lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
    let remove_ours = |why: &str| {
        if ours.is_empty() { return; }
        for f in &ours { let _ = std::fs::remove_file(dir.join(f)); }
        let _ = std::fs::remove_file(&list);
        crate::retro::wine_note(why);
    };
    let d3d7 = uses_ddraw(file) && uses_d3d7(file);
    let d3d8 = uses_d3d8(file);
    if !on || !(d3d7 || d3d8) || !src.join("dxwrapper.dll").exists() {
        remove_ours(if on { "DxWrapper больше не нужен: убрал" } else { "совместимость старого 3D выключена: убрал DxWrapper" });
        return;
    }
    let mut stubs: Vec<&str> = Vec::new();
    for (need, stub) in [(d3d7, "ddraw.dll"), (d3d8, "d3d8.dll")] {
        if !need { continue; }
        let here = dir.join(stub);
        if here.exists() && !ours.iter().any(|f| f == stub) {
            crate::retro::wine_note(&format!("у игры свой {stub} — DxWrapper для него не ставлю"));
            continue;
        }
        stubs.push(stub);
    }
    if stubs.is_empty() { remove_ours("DxWrapper не нужен: у игры свои библиотеки"); return; }
    let mut put: Vec<String> = Vec::new();
    let mut ok = true;
    for stub in &stubs {
        ok &= std::fs::copy(src.join("Stub").join(stub), dir.join(stub)).is_ok();
        put.push(stub.to_string());
    }
    // dxwrapper.dll is 8 MB: a hard link when the library and the app are on the same disk, a copy otherwise
    let main = dir.join("dxwrapper.dll");
    if !main.exists() || ours.iter().any(|f| f == "dxwrapper.dll") {
        let _ = std::fs::remove_file(&main);
        ok &= std::fs::hard_link(src.join("dxwrapper.dll"), &main).is_ok() || std::fs::copy(src.join("dxwrapper.dll"), &main).is_ok();
        put.push("dxwrapper.dll".into());
    }
    // the settings: DxWrapper's own file with only the conversions this game needs switched on, and no log files
    let ini = dir.join("dxwrapper.ini");
    if !ini.exists() || ours.iter().any(|f| f == "dxwrapper.ini") {
        let t = std::fs::read_to_string(src.join("dxwrapper.ini")).unwrap_or_default();
        let t = t.lines().map(|l| {
            let key = l.split('=').next().unwrap_or("").trim();
            match key {
                "Dd7to9" => format!("Dd7to9                     = {}", if stubs.contains(&"ddraw.dll") { 1 } else { 0 }),
                "D3d8to9" => format!("D3d8to9                    = {}", if stubs.contains(&"d3d8.dll") { 1 } else { 0 }),
                "DisableLogging" => "DisableLogging             = 1".into(),
                _ => l.to_string(),
            }
        }).collect::<Vec<_>>().join("\r\n") + "\r\n";
        ok &= std::fs::write(&ini, t).is_ok();
        put.push("dxwrapper.ini".into());
    }
    // what was ours before stays ours (a later start may have found nothing new to put)
    for f in &ours { if !put.contains(f) && dir.join(f).exists() { put.push(f.clone()); } }
    let _ = std::fs::write(&list, put.join("\r\n") + "\r\n");
    let what = stubs.iter().map(|s| if *s == "ddraw.dll" { "Direct3D 1–7" } else { "Direct3D 8" }).collect::<Vec<_>>().join(" и ");
    crate::retro::wine_note(&if ok { format!("старая 3D-игра ({what}): DxWrapper переводит её на Direct3D 9") } else { "DxWrapper не удалось положить рядом с программой".to_string() });
}

// ---------- language (Locale Emulator) ----------

/// «Язык Windows» for one program, without changing Windows itself: Locale Emulator (LGPL-3.0,
/// github.com/xupefei/Locale-Emulator) starts the program so that it sees another country's Windows
/// (code page, locale, time zone). Works for 32-bit programs only.
/// The profiles are in engines\tools\le\LEConfig.xml (desktop/windows-tools/LEConfig.xml in the repository) —
/// the numbers here must match the Guid values there.
fn le_profile(lang: &str) -> Option<(&'static str, u32)> {
    Some(match lang {
        "ja" => ("ee0e0001-0000-4000-8000-000000000001", 932),
        "zh" => ("ee0e0001-0000-4000-8000-000000000002", 936),
        "tw" => ("ee0e0001-0000-4000-8000-000000000003", 950),
        "ko" => ("ee0e0001-0000-4000-8000-000000000004", 949),
        "ru" => ("ee0e0001-0000-4000-8000-000000000005", 1251),
        "west" => ("ee0e0001-0000-4000-8000-000000000006", 1252),
        _ => return None,
    })
}

// ---------- starting ----------

/// A folder name for what an installer installs: its file name without «setup», versions and platform words
fn prog_name(installer: &Path) -> String {
    let stem = installer.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let words: Vec<&str> = stem.split(|c: char| c == '_' || c == '-' || c == '.' || c == ' ')
        .filter(|w| !w.is_empty() && !w.chars().all(|c| c.is_ascii_digit()) && !w.eq_ignore_ascii_case("v")
            && !["setup", "install", "installer", "x64", "x86", "win", "win32", "win64", "amd64", "full", "final", "gog", "eng", "rus"].contains(&w.to_lowercase().as_str()))
        .collect();
    if words.is_empty() { "program".into() } else { words.join(" ") }
}

/// Starts a program as it is. `desktop` is Wine's setting and means nothing here.
/// Helpers, when the program needs them: otvdm for Windows 3.1 programs, Locale Emulator for another country's
/// Windows (`lang`), cnc-ddraw (`stretch`) for 2D and DxWrapper (`old3d`) for 3D games of the DirectX 1–8 years.
pub fn run(p: &Paths, id: &str, target: &str, _desktop: Option<&str>, args: Option<&str>, stretch: bool, old3d: bool, lang: Option<&str>) -> Result<Proc, String> {
    let bottle = p.lib_root.join(bottle_rel(id));
    // another item's disc comes out of the drive (an item with its own disc swaps it in mount())
    if !disc_file(&bottle).exists() { eject_disc(); }
    // the item's disc goes into the drive first: for a program on the disc, and for an installed game that checks its disc
    let file = PathBuf::from(disc_path(&bottle, target));
    if !file.exists() { return Err(format!("файл не найден: {}", file.display())); }
    let dir = file.parent().map(|d| d.to_path_buf()).unwrap_or(bottle.clone());
    let words = crate::wine::split_args(args.unwrap_or(""));
    // Windows 3.1 (16-bit): today's Windows has no place for them; otvdm (GPL-2.0, github.com/otya128/winevdm)
    // runs them as they are, nothing is installed into Windows
    if let Some(("NE", _)) = exe_kind(&file) {
        let vdm = [p.tools.join("otvdm").join("otvdmw.exe"), p.tools.join("otvdm").join("otvdm.exe")].into_iter().find(|f| f.exists())
            .ok_or("Это программа для Windows 3.1 (16-битная). Помощник otvdm не найден рядом с приложением (папка engines\\tools\\otvdm).")?;
        crate::retro::wine_note("программа для Windows 3.1 (16-битная): запускаю через otvdm");
        let mut c = Command::new(&vdm);
        c.arg(&file).args(&words).current_dir(&dir);
        quiet(&mut c);
        return match c.spawn() {
            Ok(child) => { start_tracking(child.id()); Ok(Proc::Child(child)) }
            Err(e) => Err(format!("otvdm не запустился: {e}")),
        };
    }
    let ext = ext_of(&file);
    let installer = ext == "msi" || looks_installer(&file);
    let mut into = None;
    if installer {
        // what appears in Program Files from now on was put there by this installer
        let _ = std::fs::write(bottle.join("ee-install-start"), "installer started\r\n");
        // Inno Setup and NSIS are told to install into the item's own folder in the library (deleted with the item);
        // other installers install as usual and their program is found in Program Files
        if ext == "exe" {
            let dir = bottle.join("app").join(safe_ascii(&prog_name(&file)));
            let d = dir.to_string_lossy().into_owned();
            if is_inno(&file) { into = Some(InstallDir::Inno(d)); } else if is_nsis(&file) { into = Some(InstallDir::Nsis(d)); }
            if into.is_some() { let _ = std::fs::create_dir_all(&dir); crate::retro::wine_note(&format!("установка в библиотеку: {}", dir.display())); }
        }
    } else if ext == "exe" {
        stretch_setup(p, &bottle, &file, stretch);
        old3d_setup(p, &bottle, &file, old3d);
        compat_layers(&file);
    }
    // another country's Windows for this program, when it differs from this computer's own
    let le = p.tools.join("le").join("LEProc.exe");
    let foreign = lang.and_then(le_profile).filter(|(_, acp)| *acp != unsafe { GetACP() });
    if let Some((guid, _)) = foreign {
        let bits = crate::wine::exe_bits(&file);
        if installer || ext != "exe" {
            crate::retro::wine_note("язык Windows: установщик и не-.exe запускаются как есть");
        } else if bits != Some(32) {
            crate::retro::wine_note("язык Windows: программа 64-битная — подменить язык для неё нельзя, запускаю как есть");
        } else if !le.exists() {
            crate::retro::wine_note("язык Windows: Locale Emulator не найден рядом с приложением (engines\\tools\\le) — запускаю как есть");
        } else {
            crate::retro::wine_note(&format!("язык Windows: {} — запускаю через Locale Emulator", lang.unwrap_or("")));
            let mut c = Command::new(&le);
            c.arg("-runas").arg(guid).arg(&file).args(&words).current_dir(&dir);
            quiet(&mut c);
            return match c.spawn() {
                Ok(child) => { start_tracking(child.id()); Ok(Proc::Child(child)) }
                Err(e) => Err(format!("Locale Emulator не запустился: {e}")),
            };
        }
    }
    let mut c = match ext.as_str() {
        "msi" => { let mut c = Command::new("msiexec"); c.arg("/i").arg(&file); c }
        "bat" | "cmd" => { let mut c = Command::new("cmd"); c.arg("/c").arg(&file); c }
        _ => Command::new(&file),
    };
    c.args(&words).current_dir(&dir);
    match &into {
        Some(InstallDir::Inno(d)) => { c.arg(format!("/DIR={d}")); }
        #[cfg(windows)]
        Some(InstallDir::Nsis(d)) => { use std::os::windows::process::CommandExt; c.raw_arg(format!("/D={d}")); }
        #[cfg(not(windows))]
        Some(InstallDir::Nsis(d)) => { c.arg(format!("/D={d}")); }
        None => {}
    }
    match c.spawn() {
        Ok(child) => { start_tracking(child.id()); Ok(Proc::Child(child)) }
        // 740: the program asks for administrator rights (most installers) — Windows itself asks the person
        Err(e) if e.raw_os_error() == Some(740) => {
            crate::retro::wine_note("программа просит права администратора — Windows спросит разрешение");
            run_as_admin(&file, &words, into.as_ref(), &dir)
        }
        Err(e) => Err(format!("Windows не запустила программу: {e}")),
    }
}

fn run_as_admin(file: &Path, words: &[String], into: Option<&InstallDir>, dir: &Path) -> Result<Proc, String> {
    let quote = |w: &String| if w.is_empty() || w.contains(' ') || w.contains('\t') { format!("\"{w}\"") } else { w.clone() };
    let mut params: String = words.iter().map(quote).collect::<Vec<_>>().join(" ");
    match into {
        Some(InstallDir::Inno(d)) => { params.push_str(&format!(" /DIR=\"{d}\"")); }
        Some(InstallDir::Nsis(d)) => { params.push_str(&format!(" /D={d}")); }
        None => {}
    }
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
