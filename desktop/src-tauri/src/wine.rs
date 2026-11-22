// Windows programs through Wine (desktop app, Mac).
// Every library item gets its own "bottle" — a small separate Windows (Wine prefix) in
// Documents/Emulate Everything/Windows/w-<code>. Deleting the item moves the bottle to the Trash too.
// The folder name is Latin on purpose: old Windows programs stumble over Cyrillic paths.
//
// Inside a bottle:
//   drive_c/…        C: — what installers put there, and unpacked archives (C:\Games\<name>)
//   disc/            a disc image unpacked as is, seen by Windows as the CD drive D:
//   dosdevices/s:    link to the folder with the original file (S:), so it starts from a short path
//   ee.json          what we learned about the item (kind, candidates)

use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone)]
pub struct Paths { pub wine: PathBuf, pub tools: PathBuf, pub lib_root: PathBuf }

/// Folder name of an item's bottle (stable: the same item always gets the same bottle)
pub fn bottle_rel(id: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in id.as_bytes() { h ^= *b as u64; h = h.wrapping_mul(0x100000001b3); }
    format!("Windows/w-{:012x}", h & 0xffff_ffff_ffff)
}

fn cmd(p: &Paths, prefix: &Path, prog: &str) -> Command {
    let mut c = Command::new(p.wine.join("bin").join(prog));
    c.env("PATH", format!("{}:/usr/bin:/bin:/usr/sbin:/sbin", p.wine.join("bin").display()));
    c.env("DYLD_FALLBACK_LIBRARY_PATH", format!("{}:/usr/lib", p.wine.join("lib").display()));
    c.env("WINEPREFIX", prefix);
    c.env("WINEDEBUG", "err+all,fixme-all");
    // Vulkan path (MoltenVK): Wine doesn't recover from a lost GPU device by itself
    c.env("MVK_CONFIG_RESUME_LOST_DEVICE", "1");
    // MoltenVK prints ~150 lines of info on every start; keep only its errors in the log
    c.env("MVK_CONFIG_LOG_LEVEL", "1");
    c
}

/// Apple Silicon Macs run Wine through Rosetta 2; without it nothing starts
pub fn rosetta_ok() -> bool {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    { return Command::new("/usr/bin/arch").args(["-x86_64", "/usr/bin/true"]).status().map(|s| s.success()).unwrap_or(false); }
    #[allow(unreachable_code)]
    true
}

fn ext_of(p: &Path) -> String { p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default() }

/// An installer rather than the program itself: by name, or by the installer maker's mark inside the file
pub fn looks_installer(path: &Path) -> bool {
    let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    if ext_of(path) == "msi" { return true; }
    if name.starts_with("setup") || name.starts_with("install") || name.contains("_setup") || name.contains("installer") { return true; }
    use std::io::Read;
    let mut buf = Vec::new();
    if let Ok(f) = std::fs::File::open(path) { let _ = f.take(3 << 20).read_to_end(&mut buf); }
    [&b"Inno Setup"[..], b"Nullsoft", b"InstallShield", b"Smart Install Maker", b"WiseMain", b"7zS.sfx"].iter()
        .any(|m| buf.windows(m.len()).any(|w| w == *m))
}

/// An Inno Setup installer (the only kind innoextract can unpack without running it)
pub fn is_inno(path: &Path) -> bool {
    use std::io::Read;
    let mut buf = Vec::new();
    if let Ok(f) = std::fs::File::open(path) { let _ = f.take(3 << 20).read_to_end(&mut buf); }
    buf.windows(10).any(|w| w == b"Inno Setup")
}

/// Program files that are surely not "the game" (helpers, uninstallers, redistributables)
fn skip_exe(name: &str) -> bool {
    let n = name.to_lowercase();
    ["unins", "uninst", "setup", "install", "vcredist", "vc_redist", "dxsetup", "dxwebsetup", "dotnet", "directx",
     "crashreport", "crashhandler", "updater", "update.exe", "launcherpatcher", "physx", "oalinst", "regsvr", "gfwlivesetup"]
        .iter().any(|w| n.starts_with(w) || n.contains(w))
}

/// Windows path (C:\…, D:\…, S:\…) → real file on the Mac
pub fn to_unix(bottle: &Path, win: &str) -> Option<PathBuf> {
    let (drive, rest) = win.split_once(":\\").or_else(|| win.split_once(":/"))?;
    let rest = rest.replace('\\', "/");
    let base = match drive.to_ascii_lowercase().as_str() {
        "c" => bottle.join("drive_c"),
        "d" => bottle.join("disc"),
        d => std::fs::read_link(bottle.join("dosdevices").join(format!("{d}:"))).ok()?,
    };
    Some(base.join(rest))
}

fn to_win(drive: char, base: &Path, file: &Path) -> String {
    let rel = file.strip_prefix(base).unwrap_or(file).to_string_lossy().replace('/', "\\");
    format!("{}:\\{}", drive.to_ascii_uppercase(), rel)
}

/// All .exe/.msi below `dir` (without following links), as Windows paths with sizes
fn find_exes(dir: &Path, drive: char, base: &Path, skip_dirs: &[&str], out: &mut Vec<serde_json::Value>, depth: u32) {
    if depth > 8 { return; }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let Ok(m) = std::fs::symlink_metadata(&p) else { continue };
        if m.file_type().is_symlink() { continue; }
        let name = e.file_name().to_string_lossy().into_owned();
        if m.is_dir() {
            let rel = p.strip_prefix(base).unwrap_or(&p).to_string_lossy().to_lowercase();
            if skip_dirs.iter().any(|s| rel == *s || rel.starts_with(&format!("{s}/"))) { continue; }
            find_exes(&p, drive, base, skip_dirs, out, depth + 1);
        } else if ["exe", "msi", "bat", "cmd"].contains(&ext_of(&p).as_str()) {
            out.push(serde_json::json!({ "path": to_win(drive, base, &p), "name": name, "size": m.len(),
                "installer": looks_installer(&p), "inno": is_inno(&p), "helper": skip_exe(&name) }));
        }
    }
}

/// Size of a folder on disk, links not followed (a bottle links Z: to the whole disk)
pub fn dir_size(dir: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
    rd.flatten().map(|e| match std::fs::symlink_metadata(e.path()) {
        Ok(m) if m.file_type().is_symlink() => 0,
        Ok(m) if m.is_dir() => dir_size(&e.path()),
        Ok(m) => m.len(),
        _ => 0,
    }).sum()
}

/// Programs to choose from after setup: everything new in C:, minus Windows itself and helpers; biggest first
pub fn installed_exes(bottle: &Path) -> Vec<serde_json::Value> {
    let c = bottle.join("drive_c");
    let skip = ["windows", "programdata", "users", "program files/common files", "program files (x86)/common files",
        "program files/internet explorer", "program files (x86)/internet explorer", "program files/windows media player",
        "program files (x86)/windows media player", "program files/windows nt", "program files (x86)/windows nt"];
    let mut out = Vec::new();
    find_exes(&c, 'C', &c, &skip, &mut out, 0);
    sort_cands(&mut out);
    out
}

fn sort_cands(v: &mut Vec<serde_json::Value>) {
    // real programs first, then by size (the game is usually the biggest .exe)
    let script = |x: &serde_json::Value| x["name"].as_str().map(|n| { let n = n.to_lowercase(); n.ends_with(".bat") || n.ends_with(".cmd") }).unwrap_or(false);
    v.sort_by_key(|x| (x["helper"].as_bool().unwrap_or(false), !script(x), std::cmp::Reverse(x["size"].as_u64().unwrap_or(0))));
    v.truncate(40);
}

fn first_run(p: &Paths, bottle: &Path) -> Result<(), String> {
    if bottle.join("system.reg").exists() { return Ok(()); }
    std::fs::create_dir_all(bottle).map_err(|e| e.to_string())?;
    let st = cmd(p, bottle, "wine").args(["wineboot", "-i"]).status().map_err(|e| format!("Wine не запустился: {e}"))?;
    let _ = cmd(p, bottle, "wineserver").arg("-w").status();
    if !st.success() || !bottle.join("system.reg").exists() { return Err("Wine не смог подготовить Windows для этого файла (подробности в журнале)".into()); }
    Ok(())
}

fn safe_ascii(s: &str) -> String {
    let t: String = s.chars().map(|c| if c.is_ascii_alphanumeric() || c == ' ' || c == '-' || c == '_' { c } else { '_' }).collect();
    let t = t.trim_matches(|c| c == '_' || c == ' ').to_string();
    if t.is_empty() { "Game".into() } else { t.chars().take(60).collect() }
}

fn link(target: &Path, at: &Path) -> Result<(), String> {
    let _ = std::fs::remove_file(at);
    #[cfg(unix)] { std::os::unix::fs::symlink(target, at).map_err(|e| e.to_string()) }
    #[cfg(not(unix))] { let _ = (target, at); Err("только для Mac".into()) }
}

/// Makes the bottle ready for an item and says what to run in it.
/// kind: "exe" — a single program or installer; "files" — unpacked archive; "disc" — CD/DVD image.
pub fn prepare(p: &Paths, id: &str, source: &Path) -> Result<serde_json::Value, String> {
    if !rosetta_ok() {
        return Err("Для программ Windows на этом Маке нужен Rosetta 2 — бесплатная часть macOS от Apple. Откройте Терминал, вставьте softwareupdate --install-rosetta --agree-to-license и нажмите Enter, затем попробуйте снова.".into());
    }
    if !p.wine.join("bin").join("wine").exists() { return Err("Wine не найден внутри приложения (папка engines-wine/runtime)".into()); }
    let brel = bottle_rel(id);
    let bottle = p.lib_root.join(&brel);
    first_run(p, &bottle)?;
    let ext = ext_of(source);
    let stem = source.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut cands = Vec::new();
    let kind;
    if ["zip", "rar", "7z", "tar", "gz", "tgz", "xz", "txz", "bz2"].contains(&ext.as_str()) {
        kind = "files";
        let games = bottle.join("drive_c").join("Games");
        let dest = games.join(safe_ascii(&stem));
        if !dest.exists() {
            std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
            let out = Command::new("tar").arg("-xf").arg(source).arg("-C").arg(&dest).output().map_err(|e| e.to_string())?;
            if !out.status.success() { let _ = std::fs::remove_dir_all(&dest); return Err(format!("архив не распаковался: {}", String::from_utf8_lossy(&out.stderr).trim())); }
        }
        let c = bottle.join("drive_c");
        find_exes(&dest, 'C', &c, &[], &mut cands, 0);
    } else if ["iso", "img", "bin", "mdf"].contains(&ext.as_str()) {
        kind = "disc";
        let disc = bottle.join("disc");
        if !disc.exists() {
            std::fs::create_dir_all(&disc).map_err(|e| e.to_string())?;
            let out = Command::new("tar").arg("-xf").arg(source).arg("-C").arg(&disc).output().map_err(|e| e.to_string())?;
            if !out.status.success() { let _ = std::fs::remove_dir_all(&disc); return Err(format!("образ диска не открылся: {}", String::from_utf8_lossy(&out.stderr).trim())); }
        }
        // D: is a CD drive for the programs: many old games look for their disc there
        link(&disc, &bottle.join("dosdevices").join("d:"))?;
        let reg = bottle.join("ee-drives.reg");
        std::fs::write(&reg, "REGEDIT4\n\n[HKEY_LOCAL_MACHINE\\Software\\Wine\\Drives]\n\"d:\"=\"cdrom\"\n").map_err(|e| e.to_string())?;
        let _ = cmd(p, &bottle, "wine").arg("regedit").arg("/S").arg(&reg).status();
        let _ = cmd(p, &bottle, "wineserver").arg("-w").status();
        // what the disc itself suggests to start (autorun.inf: open=…), then the other programs on it
        if let Some(auto) = autorun_target(&disc) { cands.push(serde_json::json!({ "path": format!("D:\\{auto}"), "name": auto.rsplit('\\').next().unwrap_or(&auto), "size": 0, "installer": true, "helper": false, "autorun": true })); }
        find_exes(&disc, 'D', &disc, &[], &mut cands, 6);
    } else {
        kind = "exe";
        let dir = source.parent().ok_or("нет папки у файла")?;
        link(dir, &bottle.join("dosdevices").join("s:"))?;
        let name = source.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let size = std::fs::metadata(source).map(|m| m.len()).unwrap_or(0);
        cands.push(serde_json::json!({ "path": format!("S:\\{name}"), "name": name, "size": size, "installer": looks_installer(source), "inno": is_inno(source), "helper": false }));
    }
    if kind != "disc" { sort_cands(&mut cands); }
    Ok(serde_json::json!({ "bottle": brel, "kind": kind, "exes": cands }))
}

fn autorun_target(disc: &Path) -> Option<String> {
    let f = std::fs::read_dir(disc).ok()?.flatten().find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case("autorun.inf"))?;
    let text = String::from_utf8_lossy(&std::fs::read(f.path()).ok()?).into_owned();
    let line = text.lines().find(|l| l.trim().to_lowercase().starts_with("open="))?;
    let v = line.trim()[5..].trim().trim_matches('"');
    let end = v.to_lowercase().find(".exe")? + 4;
    let exe = v[..end].trim_start_matches(".\\").trim_start_matches('\\');
    if exe.len() <= 4 { None } else { Some(exe.to_string()) }
}

/// Starts a program in the item's bottle. `desktop` = "1280x960" keeps everything in one window of that size
/// (old games that switch the screen resolution). Returns the started process; the caller waits for it.
/// DirectX is Wine's own (OpenGL underneath); DXMT copies left in older bottles are ignored.
pub fn run(p: &Paths, id: &str, target: &str, desktop: Option<&str>) -> Result<std::process::Child, String> {
    let bottle = p.lib_root.join(bottle_rel(id));
    if !bottle.join("system.reg").exists() { return Err("Windows для этого файла ещё не подготовлен".into()); }
    let file = to_unix(&bottle, target).ok_or("непонятный путь к программе")?;
    if !file.exists() { return Err(format!("файл не найден: {target}")); }
    let dir = file.parent().map(|d| d.to_path_buf()).unwrap_or(bottle.clone());
    let mut c = cmd(p, &bottle, "wine");
    c.env("WINEDLLOVERRIDES", "d3d11,dxgi,d3d10core=b");
    if let Some(d) = desktop { c.arg("explorer").arg(format!("/desktop=EE,{d}")); }
    match ext_of(&file).as_str() {
        "msi" => { c.args(["msiexec", "/i"]); }
        // a start script: run it by the Windows command line, from its own folder
        "bat" | "cmd" => { c.args(["cmd", "/c"]); }
        _ => {}
    }
    c.arg(target).current_dir(&dir);
    c.spawn().map_err(|e| format!("Wine не запустился: {e}"))
}

/// After the program closed: wait until everything it started in the bottle has ended too (installers spawn helpers)
pub fn wait_all(p: &Paths, id: &str) {
    let bottle = p.lib_root.join(bottle_rel(id));
    let _ = cmd(p, &bottle, "wineserver").arg("-w").status();
}

/// "Close by force": ends every Windows program in this bottle
pub fn kill(p: &Paths, id: &str) {
    let bottle = p.lib_root.join(bottle_rel(id));
    let _ = cmd(p, &bottle, "wineserver").arg("-k").status();
}

/// Unpacks an Inno Setup installer (the most common kind; GOG uses it too) without running it — for
/// installers that crash under Wine. innoextract (zlib licence) is itself a Windows program and runs in
/// the same Wine, so nothing extra is needed on the Mac. Files land in C:\Games\<name>.
pub fn inno_unpack(p: &Paths, id: &str, installer: &str) -> Result<Vec<serde_json::Value>, String> {
    let tool = p.tools.join("innoextract.exe");
    if !tool.exists() { return Err("innoextract не найден внутри приложения (папка engines-wine/tools)".into()); }
    let bottle = p.lib_root.join(bottle_rel(id));
    let src = to_unix(&bottle, installer).ok_or("непонятный путь к установщику")?;
    let stem = src.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let name = safe_ascii(stem.trim_start_matches("setup_").trim_start_matches("setup"));
    let c = bottle.join("drive_c");
    let dest = c.join("Games").join(&name);
    std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
    let st = cmd(p, &bottle, "wine").arg(&tool)
        .args(["--extract", "--progress=0", "--color=0", "--silent"])
        .arg("--output-dir").arg(format!("C:\\Games\\{name}"))
        .arg(installer)
        .current_dir(src.parent().unwrap_or(&bottle))
        .status().map_err(|e| format!("innoextract не запустился: {e}"))?;
    let _ = cmd(p, &bottle, "wineserver").arg("-w").status();
    let mut out = Vec::new();
    find_exes(&dest, 'C', &c, &[], &mut out, 0);
    if !st.success() && out.is_empty() {
        let _ = std::fs::remove_dir_all(&dest);
        return Err("этот установщик не получилось распаковать: похоже, он не Inno Setup".into());
    }
    sort_cands(&mut out);
    Ok(out)
}

/// Has a Windows program of ours put a window on screen? Any normal on-screen window whose process runs
/// from our Wine folder counts (only one Windows program runs at a time). Mac only; elsewhere: "yes".
pub fn window_shown(p: &Paths) -> bool {
    #[cfg(target_os = "macos")]
    unsafe {
        use std::ffi::c_void;
        type Ref = *const c_void;
        #[link(name = "CoreGraphics", kind = "framework")]
        extern "C" { fn CGWindowListCopyWindowInfo(option: u32, rel: u32) -> Ref; }
        #[link(name = "CoreFoundation", kind = "framework")]
        extern "C" {
            fn CFArrayGetCount(a: Ref) -> isize;
            fn CFArrayGetValueAtIndex(a: Ref, i: isize) -> Ref;
            fn CFDictionaryGetValue(d: Ref, k: Ref) -> Ref;
            fn CFNumberGetValue(n: Ref, kind: isize, out: *mut c_void) -> bool;
            fn CFStringCreateWithCString(alloc: Ref, s: *const i8, enc: u32) -> Ref;
            fn CFRelease(r: Ref);
        }
        let key = |s: &str| { let c = std::ffi::CString::new(s).unwrap(); CFStringCreateWithCString(std::ptr::null(), c.as_ptr(), 0x0800_0100) };
        let num = |d: Ref, k: Ref| -> Option<i64> { let v = CFDictionaryGetValue(d, k); if v.is_null() { return None; }
            let mut out: i64 = 0; if CFNumberGetValue(v, 4 /* SInt64 */, &mut out as *mut i64 as *mut c_void) { Some(out) } else { None } };
        let wine_dir = std::fs::canonicalize(&p.wine).unwrap_or(p.wine.clone());
        // on-screen only (1), no desktop elements (16)
        let list = CGWindowListCopyWindowInfo(1 | 16, 0);
        if list.is_null() { return false; }
        let (k_pid, k_layer) = (key("kCGWindowOwnerPID"), key("kCGWindowLayer"));
        let mut found = false;
        for i in 0..CFArrayGetCount(list) {
            let d = CFArrayGetValueAtIndex(list, i);
            if num(d, k_layer) != Some(0) { continue; }
            let Some(pid) = num(d, k_pid) else { continue };
            let mut buf = [0u8; 4096];
            let n = libc::proc_pidpath(pid as i32, buf.as_mut_ptr() as *mut c_void, buf.len() as u32);
            if n <= 0 { continue; }
            let path = std::path::PathBuf::from(String::from_utf8_lossy(&buf[..n as usize]).into_owned());
            if path.starts_with(&wine_dir) || path.starts_with(&p.wine) { found = true; break; }
        }
        CFRelease(k_pid); CFRelease(k_layer); CFRelease(list);
        return found;
    }
    #[allow(unreachable_code)]
    { let _ = p; true }
}

/// What lies in C:\Program Files (both of them) — written to the log when no program was found after setup
pub fn program_dirs(bottle: &Path) -> String {
    let mut v = Vec::new();
    for pf in ["Program Files", "Program Files (x86)"] {
        if let Ok(rd) = std::fs::read_dir(bottle.join("drive_c").join(pf)) {
            for e in rd.flatten() { v.push(format!("{pf}/{}", e.file_name().to_string_lossy())); }
        }
    }
    v.sort(); v.join(", ")
}
