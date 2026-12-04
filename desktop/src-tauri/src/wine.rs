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
pub fn bottle_rel(id: &str) -> String { format!("Windows/w-{:012x}", id_hash(id)) }

/// Stable short number for an item (its folders keep the same name between runs)
pub fn id_hash(id: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in id.as_bytes() { h ^= *b as u64; h = h.wrapping_mul(0x100000001b3); }
    h & 0xffff_ffff_ffff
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

pub(crate) fn ext_of(p: &Path) -> String { p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default() }

/// A whole installer in one file (it carries everything it installs): MSI, Inno Setup, NSIS (Nullsoft).
/// Unlike a plain setup.exe of a game folder, which needs the files next to it.
pub fn standalone_installer(path: &Path) -> bool {
    if ext_of(path) == "msi" { return true; }
    if ext_of(path) != "exe" { return false; }
    use std::io::Read;
    let mut buf = Vec::new();
    if let Ok(f) = std::fs::File::open(path) { let _ = f.take(3 << 20).read_to_end(&mut buf); }
    [&b"Inno Setup"[..], b"Nullsoft"].iter().any(|m| buf.windows(m.len()).any(|w| w == *m))
}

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
pub(crate) fn skip_exe(name: &str) -> bool {
    let n = name.to_lowercase();
    ["unins", "uninst", "setup", "install", "vcredist", "vc_redist", "dxsetup", "dxwebsetup", "dotnet", "directx",
     "crashreport", "crashhandler", "crashpad", "bugreport", "updater", "update.exe", "autoupdate", "launcherpatcher", "physx",
     "oalinst", "regsvr", "gfwlivesetup", "redist", "elevate", "repair",
     // old uninstallers (Wise), driver installers, checksum tools, crack / no-CD helpers
     "unwise", "dpinst", "quicksfv", "nocd", "no-cd"]
        .iter().any(|w| n.starts_with(w) || n.contains(w))
        // short updater names by the common free updater kits (e.g. GUP — Generic Updater, WinSparkle helpers)
        || ["gup.exe", "wyupdate.exe", "autoupdater.exe", "remove.exe", "crack.exe"].contains(&n.as_str())
        // a crack helper by its own name only (not every name that contains the word — e.g. «Crackdown.exe» is a game)
        || n.starts_with("crack_") || n.starts_with("crack-")
}

/// A folder that only holds helpers (updaters, redistributables, crash reporters, uninstallers): nothing inside is "the program"
pub(crate) fn helper_dir(rel_dir: &str) -> bool {
    rel_dir.to_lowercase().split('/').any(|d| ["updater", "update", "updates", "autoupdate", "redist", "redists", "_commonredist",
        "commonredist", "redistributable", "redistributables", "vcredist", "directx", "dotnet", "crashreporter", "crashpad",
        "uninstall", "uninstaller", "installer", "__installer",
        // more helper folders: redistributables, installer leftovers, GOG releases, crack / no-CD, anti-cheat kits
        "_redist", "__redist", "__support", "installshield", "install", "installers", "adobe air", "no-cd", "nocd", "crack",
        "easyanticheat", "battleye"].contains(&d))
}

/// Part of Wine itself, not of the program: a Mac "wrapper" (.app with its own Wine inside, like Wineskin, Porting Kit,
/// CrossOver or a self-made one) brings hundreds of Wine's own .exe (debugger, notepad, regedit …) and its own Windows
/// folder. None of them is ever "the program". General rule by folder layout, no names of particular wrappers' games.
fn wine_internal(rel_dir: &str) -> bool {
    let r = format!("/{}/", rel_dir.to_lowercase().replace('\\', "/"));
    r.contains("/lib/wine/") || r.contains("/lib64/wine/") || r.contains("/drive_c/windows/")
        || r.contains("/wswine.bundle/") || r.contains("/wineskin.app/") || r.contains("/wine.bundle/")
        || r.split('/').any(|d| d.ends_with("-windows") || d.ends_with("-unix"))
}

/// What a Mac wrapper itself starts: its launch script and settings name the program (Wineskin keeps it as
/// "Program Name and Path", a self-made wrapper in its start script). Returns the lower-case .exe names mentioned.
fn wrapper_mentions(dir: &Path) -> std::collections::HashSet<String> {
    let mut apps = Vec::new();
    fn find_apps(d: &Path, depth: u32, out: &mut Vec<PathBuf>) {
        if depth > 4 { return; }
        let Ok(rd) = std::fs::read_dir(d) else { return };
        for e in rd.flatten() {
            let p = e.path();
            let Ok(m) = std::fs::symlink_metadata(&p) else { continue };
            if !m.is_dir() || e.file_name() == "__MACOSX" { continue; }
            if ext_of(&p) == "app" { if p.join("Contents").is_dir() { out.push(p); } } else { find_apps(&p, depth + 1, out); }
        }
    }
    find_apps(dir, 0, &mut apps);
    let mut files = Vec::new();
    for a in &apps {
        let c = a.join("Contents");
        for sub in [c.join("MacOS"), c.clone(), c.join("Resources")] {
            let Ok(rd) = std::fs::read_dir(&sub) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                let ok = std::fs::symlink_metadata(&p).map(|m| m.is_file() && m.len() <= 4 << 20).unwrap_or(false);
                if ok && (sub.ends_with("MacOS") || ext_of(&p) == "plist") { files.push(p); }
            }
        }
    }
    let mut out = std::collections::HashSet::new();
    for f in files {
        let Ok(b) = std::fs::read(&f) else { continue };
        let s = String::from_utf8_lossy(&b).to_lowercase();
        for (i, _) in s.match_indices(".exe") {
            // the name before ".exe": once up to a space, once with spaces (names like «Моя игра.exe»)
            for stop_at_space in [true, false] {
                let name: String = s[..i].chars().rev()
                    .take_while(|c| !matches!(*c, '\\' | '/' | '"' | '\'' | '=' | '<' | '>' | '\n' | '\r' | '\t' | '\0') && !(stop_at_space && *c == ' '))
                    .collect::<Vec<_>>().into_iter().rev().collect();
                let name = name.trim();
                if !name.is_empty() && name.chars().count() <= 80 { out.insert(format!("{name}.exe")); }
            }
        }
    }
    out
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
            let rel_dir = p.parent().and_then(|d| d.strip_prefix(base).ok()).map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
            // Wine's own programs inside a wrapper: never offered first, never taken for an installer (and not read — there are hundreds)
            let system = wine_internal(&rel_dir);
            out.push(serde_json::json!({ "path": to_win(drive, base, &p), "name": name, "size": m.len(),
                "installer": !system && looks_installer(&p), "inno": !system && is_inno(&p),
                "helper": system || skip_exe(&name) || helper_dir(&rel_dir), "system": system }));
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

pub(crate) fn sort_cands(v: &mut Vec<serde_json::Value>) {
    // real programs first, then by size (the game is usually the biggest .exe)
    let script = |x: &serde_json::Value| x["name"].as_str().map(|n| { let n = n.to_lowercase(); n.ends_with(".bat") || n.ends_with(".cmd") }).unwrap_or(false);
    let b = |x: &serde_json::Value, k: &str| x[k].as_bool().unwrap_or(false);
    v.sort_by_key(|x| (b(x, "system"), b(x, "helper"), !b(x, "wrapper"), !script(x), std::cmp::Reverse(x["size"].as_u64().unwrap_or(0))));
    v.truncate(40);
}

fn first_run(p: &Paths, bottle: &Path) -> Result<(), String> {
    if bottle.join("system.reg").exists() { return Ok(()); }
    std::fs::create_dir_all(bottle).map_err(|e| e.to_string())?;
    let st = cmd(p, bottle, "wine").args(["wineboot", "-i"]).status().map_err(|e| format!("Wine не запустился: {e}"))?;
    let _ = cmd(p, bottle, "wineserver").arg("-w").status();
    if !st.success() || !bottle.join("system.reg").exists() { return Err("Wine не смог подготовить Windows для этого файла (подробности в журнале)".into()); }
    isolate_home(bottle);
    Ok(())
}

/// Wine links the Windows user's Desktop, Documents, Downloads, Music, Pictures and Videos to the real Mac folders.
/// Then an installer putting a shortcut on "the desktop" writes to the Mac Desktop (and macOS asks for access).
/// Every item keeps its own Windows, so these become ordinary folders inside the bottle: shortcuts and saves stay
/// there and go to the Trash together with the item. Run before every start: Wine may restore the links on update.
pub fn isolate_home(bottle: &Path) {
    let Ok(users) = std::fs::read_dir(bottle.join("drive_c").join("users")) else { return };
    for u in users.flatten() {
        let Ok(rd) = std::fs::read_dir(u.path()) else { continue };
        for e in rd.flatten() {
            let at = e.path();
            let Ok(m) = std::fs::symlink_metadata(&at) else { continue };
            if !m.file_type().is_symlink() { continue; }
            let inside = std::fs::read_link(&at).map(|t| { let t = if t.is_absolute() { t } else { u.path().join(t) }; t.starts_with(bottle) }).unwrap_or(false);
            if inside { continue; }
            if std::fs::remove_file(&at).is_ok() { let _ = std::fs::create_dir_all(&at); }
        }
    }
}

pub(crate) fn safe_ascii(s: &str) -> String {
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
        // an installer lying right in the archive (not inside the program's own folders) is what the archive is for,
        // even when its name says «setup» / «installer»: it is offered, not folded away with the helpers
        let top = to_win('C', &c, &dest);
        for x in cands.iter_mut() {
            let at_top = x["path"].as_str().and_then(|p| p.rsplit_once('\\')).map(|(d, _)| d == top).unwrap_or(false);
            if at_top && x["installer"].as_bool().unwrap_or(false) { x["helper"] = serde_json::json!(false); }
        }
        // a Mac wrapper around a Windows program: the program the wrapper itself starts is the one
        let named = wrapper_mentions(&dest);
        if !named.is_empty() {
            for x in cands.iter_mut() {
                let hit = !x["system"].as_bool().unwrap_or(false) && x["name"].as_str().map(|n| named.contains(&n.to_lowercase())).unwrap_or(false);
                if hit { x["wrapper"] = serde_json::json!(true); }
            }
        }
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

pub(crate) fn autorun_target(disc: &Path) -> Option<String> {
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
/// DirectX 10/11: DXMT (Metal) when the build put it into Wine (runtime/.dxmt-active, see pack-wine.sh),
/// otherwise Wine's own. Older DirectX is always Wine's own. DXMT copies left in older bottles are ignored.
/// `args` — launch parameters typed by the person (as in a Windows shortcut), passed to the program after its path.
/// `stretch` — old DirectDraw games are drawn through cnc-ddraw, stretched to the whole screen (see stretch_setup).
/// `lang` — which country's Windows the program sees (ru, ja, zh, ko, west); None = as the Mac is set up.
/// `_old3d` (DxWrapper for old 3D games) is for the Windows version only: on the Mac, Wine draws old Direct3D itself.
pub fn run(p: &Paths, id: &str, target: &str, desktop: Option<&str>, args: Option<&str>, stretch: bool, _old3d: bool, lang: Option<&str>) -> Result<std::process::Child, String> {
    let bottle = p.lib_root.join(bottle_rel(id));
    if !bottle.join("system.reg").exists() { return Err("Windows для этого файла ещё не подготовлен".into()); }
    isolate_home(&bottle);
    let file = to_unix(&bottle, target).ok_or("непонятный путь к программе")?;
    if !file.exists() { return Err(format!("файл не найден: {target}")); }
    let dir = file.parent().map(|d| d.to_path_buf()).unwrap_or(bottle.clone());
    let mut c = cmd(p, &bottle, "wine");
    let ours = stretch_setup(p, &bottle, &file, stretch);
    // Old programs keep their texts in their country's code page (Japanese Shift-JIS, Russian 1251 …).
    // Wine takes the code page from the locale: the program then reads its own texts correctly.
    if let Some(loc) = lang.and_then(locale_of) {
        c.env("LANG", loc).env("LC_ALL", loc);
        crate::retro::wine_note(&format!("язык Windows: {loc}"));
    }
    crate::retro::wine_note(if p.wine.join(".dxmt-active").exists() { "DirectX 10/11: DXMT (Metal)" } else { "DirectX 10/11: свой у Wine" });
    c.env("WINEDLLOVERRIDES", if ours { "d3d11,dxgi,d3d10core=b;ddraw=n,b" } else { "d3d11,dxgi,d3d10core=b" });
    if let Some(d) = desktop { c.arg("explorer").arg(format!("/desktop=EE,{d}")); }
    match ext_of(&file).as_str() {
        "msi" => { c.args(["msiexec", "/i"]); }
        // a start script: run it by the Windows command line, from its own folder
        "bat" | "cmd" => { c.args(["cmd", "/c"]); }
        _ => {}
    }
    // Old programs often can't read their own folder when its path has non-Latin letters (Cyrillic, spaces in
    // «Моя игра.app» …): they and their helpers (e.g. cnc-ddraw looking for its ddraw.ini) get a garbled path.
    // Then the program's folder is also shown as its own drive G: and the program starts from there — a short Latin path.
    let mut target = target.to_string();
    if let Some((folder, name)) = target.rsplit_once('\\') {
        if !folder.is_ascii() && (target.starts_with("C:") || target.starts_with("c:") || target.starts_with("D:") || target.starts_with("d:")) && link(&dir, &bottle.join("dosdevices").join("g:")).is_ok() {
            crate::retro::wine_note(&format!("путь к программе с не-латинскими буквами: запускаю её как G:\\{name}"));
            target = format!("G:\\{name}");
        }
    }
    c.arg(&target).args(split_args(args.unwrap_or(""))).current_dir(&dir);
    c.spawn().map_err(|e| format!("Wine не запустился: {e}"))
}

/// The program draws through DirectDraw (most 2D Windows games of 1995–2005): it names ddraw.dll inside —
/// in its import table or for loading it later. A general sign, no list of games.
pub fn uses_ddraw(file: &Path) -> bool {
    if mentions_ddraw(file) { return true; }
    // many games draw through their own library next to the .exe (gfx.dll …), which is the one asking for DirectDraw
    let Some(dir) = file.parent() else { return false };
    let Ok(rd) = std::fs::read_dir(dir) else { return false };
    // graphics libraries a helper may have put there (cnc-ddraw, DxWrapper) are not the game's own
    rd.flatten().map(|e| e.path()).filter(|p| ext_of(p) == "dll" && !p.file_name().map(|n| {
        let n = n.to_string_lossy().to_lowercase();
        ["ddraw.dll", "d3d8.dll", "d3d9.dll", "dxwrapper.dll"].contains(&n.as_str())
    }).unwrap_or(false)).take(60).any(|p| mentions_ddraw(&p))
}

fn mentions_ddraw(file: &Path) -> bool {
    use std::io::Read;
    let mut buf = Vec::new();
    if let Ok(f) = std::fs::File::open(file) { let _ = f.take(64 << 20).read_to_end(&mut buf); }
    let pat = b"ddraw.dll";
    buf.windows(pat.len()).any(|w| w.eq_ignore_ascii_case(pat))
}

/// The program itself or one of the libraries next to it (not the graphics libraries a helper may have put there)
fn program_or_near(file: &Path, test: impl Fn(&[u8]) -> bool) -> bool {
    use std::io::Read;
    let read = |f: &Path| { let mut b = Vec::new(); if let Ok(h) = std::fs::File::open(f) { let _ = h.take(64 << 20).read_to_end(&mut b); } b };
    if test(&read(file)) { return true; }
    let Some(dir) = file.parent() else { return false };
    let Ok(rd) = std::fs::read_dir(dir) else { return false };
    rd.flatten().map(|e| e.path()).filter(|p| ext_of(p) == "dll" && !p.file_name().map(|n| {
        let n = n.to_string_lossy().to_lowercase();
        ["ddraw.dll", "d3d8.dll", "d3d9.dll", "dxwrapper.dll"].contains(&n.as_str())
    }).unwrap_or(false)).take(60).any(|p| test(&read(&p)))
}

/// A 3D game of the DirectX 1–7 years: DirectDraw is only the door to Direct3D, which the program asks for by
/// its interface number (IID_IDirect3D … IID_IDirect3D7, kept inside the program as 16 bytes). A 2D game never has them.
/// cnc-ddraw does not support such games (only DirectDraw's software drawing); on Windows they get DxWrapper instead.
pub fn uses_d3d7(file: &Path) -> bool {
    const IIDS: [[u8; 16]; 4] = [
        [0x80, 0x00, 0xBA, 0x3B, 0x21, 0x24, 0xCF, 0x11, 0xA3, 0x1A, 0x00, 0xAA, 0x00, 0xB9, 0x33, 0x56],   // IDirect3D
        [0xC1, 0x1E, 0xAE, 0x6A, 0x2A, 0x66, 0xD0, 0x11, 0x88, 0x9D, 0x00, 0xAA, 0x00, 0xBB, 0xB7, 0x6A],   // IDirect3D2
        [0x40, 0x32, 0x22, 0xBB, 0x2B, 0xE7, 0xD0, 0x11, 0xA9, 0xB4, 0x00, 0xAA, 0x00, 0xC0, 0x99, 0x3E],   // IDirect3D3
        [0x77, 0x9E, 0x04, 0xF5, 0x61, 0x48, 0xD2, 0x11, 0xA4, 0x07, 0x00, 0xA0, 0xC9, 0x06, 0x29, 0xA8],   // IDirect3D7
    ];
    program_or_near(file, |b| b.windows(16).any(|w| IIDS.iter().any(|g| w == g)))
}

/// A Direct3D 8 game (2000–2003): asks for d3d8.dll
pub fn uses_d3d8(file: &Path) -> bool {
    program_or_near(file, |b| b.windows(8).any(|w| w.eq_ignore_ascii_case(b"d3d8.dll")))
}

/// 16, 32 or 64: what kind of Windows program this is (None: not a Windows program)
pub fn exe_bits(file: &Path) -> Option<u8> {
    use std::io::Read;
    let mut b = Vec::new();
    if let Ok(f) = std::fs::File::open(file) { let _ = f.take(4096).read_to_end(&mut b); }
    if b.len() < 0x40 || &b[..2] != b"MZ" { return None; }
    let off = u32::from_le_bytes([b[0x3c], b[0x3d], b[0x3e], b[0x3f]]) as usize;
    match b.get(off..off + 6)? {
        [b'N', b'E', ..] => Some(16),
        [b'P', b'E', 0, 0, lo, hi] => Some(if u16::from_le_bytes([*lo, *hi]) == 0x14c { 32 } else { 64 }),
        _ => None,
    }
}

/// Old games ask for 640×480 and similar modes; Macs with Apple chips no longer have them, so the picture stays
/// small in a corner. cnc-ddraw (MIT, github.com/FunkyFr3sh/cnc-ddraw) replaces DirectDraw: the game keeps its own
/// resolution, the picture is stretched to the whole screen keeping proportions, and the Mac's screen never switches.
/// Put next to the game's .exe (Windows loads a ddraw.dll from there first) — only inside the item's own Windows,
/// never into the person's folders, and never over a ddraw.dll the game brought itself.
/// Switched off: our copy is taken away again. Returns whether our ddraw.dll is in place for this start.
fn stretch_setup(p: &Paths, bottle: &Path, file: &Path, on: bool) -> bool {
    let src = p.tools.join("cnc-ddraw");
    let Some(dir) = file.parent() else { return false };
    if !dir.starts_with(bottle) { return false; }
    let dll = dir.join("ddraw.dll");
    let mark = dir.join("ddraw.ee-stretch");          // our sign: this ddraw.dll was put here by the app
    let ours_here = mark.exists();
    let ini_mark = dir.join("ddraw.ee-ini");          // our sign: only the settings are ours, the ddraw.dll is the program's
    if !on || !uses_ddraw(file) || !src.join("ddraw.dll").exists() {
        if ours_here {
            let _ = std::fs::remove_file(&dll);
            let _ = std::fs::remove_file(&mark);
            crate::retro::wine_note("растягивание выключено: убрал cnc-ddraw, DirectDraw свой у Wine");
        }
        if ini_mark.exists() { let _ = std::fs::remove_file(dir.join("ddraw.ini")); let _ = std::fs::remove_file(&ini_mark); }
        return false;
    }
    if dll.exists() && !ours_here {
        // The program brought its own cnc-ddraw (Mac wrappers do: they pass its settings in from outside, so there is
        // no ddraw.ini next to it). Wine would ignore that ddraw.dll and use its own DirectDraw — the picture then gets
        // a tiny window. So: the program's ddraw.dll is used, with our settings if it has none.
        if !is_cnc_ddraw(&dll) {
            crate::retro::wine_note("у программы свой ddraw.dll — растягивание не трогаю");
            return false;
        }
        let ini = dir.join("ddraw.ini");
        if !ini.exists() || ini_mark.exists() {   // none, or ours from an earlier start: (re)write it
            let t = std::fs::read_to_string(src.join("ddraw.ini")).unwrap_or_default();
            // its build is unknown (often an older or patched one): the plainest, most compatible way of drawing
            if std::fs::write(&ini, stretch_ini(&t, &[("renderer", "gdi")])).is_ok() { let _ = std::fs::write(&ini_mark, "ddraw.ini here was put by Emulate Everything\n"); }
        }
        crate::retro::wine_note("у программы свой cnc-ddraw: включаю его, растягиваю на весь экран");
        return true;
    }
    let mut ok = std::fs::copy(src.join("ddraw.dll"), &dll).is_ok();
    // settings: the game's own file stays if it is there; otherwise ours (only the main section is changed)
    let ini = dir.join("ddraw.ini");
    if ok && !ini.exists() {
        let t = std::fs::read_to_string(src.join("ddraw.ini")).unwrap_or_default();
        ok = std::fs::write(&ini, stretch_ini(&t, &[])).is_ok();
    }
    if ok && src.join("Shaders").is_dir() && !dir.join("Shaders").exists() {
        let _ = Command::new("cp").arg("-R").arg(src.join("Shaders")).arg(dir).status();
    }
    if ok { let _ = std::fs::write(&mark, "ddraw.dll and ddraw.ini here were put by Emulate Everything (cnc-ddraw)\n"); }
    crate::retro::wine_note(if ok { "старая игра (DirectDraw): растягиваю на весь экран через cnc-ddraw" } else { "cnc-ddraw не удалось положить рядом с программой" });
    ok
}

/// A ddraw.dll that is cnc-ddraw (its own name is written inside)
pub(crate) fn is_cnc_ddraw(dll: &Path) -> bool {
    let b = std::fs::read(dll).unwrap_or_default();
    b.windows(9).any(|w| w.eq_ignore_ascii_case(b"cnc-ddraw"))
}

/// cnc-ddraw settings for the Mac: a borderless window over the whole screen (no display mode switch), proportions kept.
/// Only the main [ddraw] section changes; the per-game sections of the original file stay as they are.
pub(crate) fn stretch_ini(t: &str, extra: &[(&str, &str)]) -> String {
    let mut set = vec![("windowed", "true"), ("fullscreen", "true"), ("maintas", "true"), ("boxing", "false")];
    set.extend_from_slice(extra);
    let mut main = true;
    t.lines().map(|l| {
        let s = l.trim();
        if s.starts_with('[') { main = s.eq_ignore_ascii_case("[ddraw]"); }
        if main {
            if let Some((k, _)) = s.split_once('=') {
                if let Some((_, v)) = set.iter().find(|(n, _)| k.trim().eq_ignore_ascii_case(n)) { return format!("{}={}", k.trim(), v); }
            }
        }
        l.to_string()
    }).collect::<Vec<_>>().join("\r\n") + "\r\n"
}

fn locale_of(lang: &str) -> Option<&'static str> {
    Some(match lang { "ru" => "ru_RU.UTF-8", "ja" => "ja_JP.UTF-8", "zh" => "zh_CN.UTF-8", "tw" => "zh_TW.UTF-8",
        "ko" => "ko_KR.UTF-8", "west" => "en_US.UTF-8", _ => return None })
}

/// Which country's Windows a program was made for — general signs only, no list of programs:
/// 1) the language marks on its resources (dialogs, menus, texts, version info): most programs carry them;
/// 2) no marks: Japanese text in the file itself (runs of Shift-JIS kana — they don't occur by chance).
/// None = can't tell (then Wine stays as it is; the person can choose on the file's screen).
pub fn guess_lang(file: &Path) -> Option<&'static str> {
    use std::io::Read;
    let mut b = Vec::new();
    if let Ok(f) = std::fs::File::open(file) { let _ = f.take(64 << 20).read_to_end(&mut b); }
    if let Some(l) = resource_lang(&b) { return Some(l); }
    if sjis_text(&b) { return Some("ja"); }
    // 3) many old programs keep their texts in files next to them (settings, scripts, dialogs): Russian text there
    if file.parent().map(cp1251_text_near).unwrap_or(false) { return Some("ru"); }
    None
}

/// Russian words in Windows-1251 in the small text files of the program's folder (not in the .exe: in program code
/// such byte runs occur by chance). A word = 3+ Cyrillic letters standing alone; three words are enough.
fn cp1251_text_near(dir: &Path) -> bool {
    let Ok(rd) = std::fs::read_dir(dir) else { return false };
    let mut words = 0;
    for e in rd.flatten().take(300) {
        let p = e.path();
        if ["exe", "dll", "drv", "ocx"].contains(&ext_of(&p).as_str()) { continue; }
        let Ok(m) = std::fs::symlink_metadata(&p) else { continue };
        if !m.is_file() || m.len() > 1 << 20 { continue; }
        let Ok(b) = std::fs::read(&p) else { continue };
        // a text file: hardly any control bytes
        let ctrl = b.iter().filter(|&&c| c < 9 || (13 < c && c < 32)).count();
        if b.is_empty() || ctrl * 50 > b.len() { continue; }
        words += cp1251_words(&b);
        if words >= 3 { return true; }
    }
    false
}

fn cp1251_words(b: &[u8]) -> usize {
    let cyr = |c: u8| c >= 0xC0 || c == 0xA8 || c == 0xB8;
    let (mut n, mut i) = (0, 0);
    while i < b.len() {
        if !cyr(b[i]) { i += 1; continue; }
        let start = i;
        while i < b.len() && cyr(b[i]) { i += 1; }
        let w = &b[start..i];
        let bounded = (start == 0 || !b[start - 1].is_ascii_alphanumeric()) && (i == b.len() || !b[i].is_ascii_alphanumeric());
        if w.len() >= 3 && bounded && w.iter().any(|&c| c != w[0]) { n += 1; }
    }
    n
}

fn resource_lang(b: &[u8]) -> Option<&'static str> {
    let u16_at = |o: usize| b.get(o..o + 2).map(|x| u16::from_le_bytes([x[0], x[1]]) as usize);
    let u32_at = |o: usize| b.get(o..o + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]) as usize);
    if b.get(0..2)? != b"MZ" { return None; }
    let pe = u32_at(0x3C)?;
    if b.get(pe..pe + 4)? != b"PE\0\0" { return None; }
    let nsec = u16_at(pe + 6)?; let opt = pe + 24; let optsz = u16_at(pe + 20)?;
    let dd = opt + match u16_at(opt)? { 0x20b => 112, _ => 96 };   // data directories (PE32+ / PE32)
    let rsrc_rva = u32_at(dd + 2 * 8)?;
    if rsrc_rva == 0 { return None; }
    let secs = opt + optsz;
    let off = (0..nsec).find_map(|i| {
        let s = secs + i * 40;
        let (va, vs, raw) = (u32_at(s + 12)?, u32_at(s + 8)?.max(u32_at(s + 16)?), u32_at(s + 20)?);
        (rsrc_rva >= va && rsrc_rva < va + vs).then(|| raw + (rsrc_rva - va))
    })?;
    // resource tree: type → name → language; count the languages of every entry
    let entries = |dir: usize| -> Vec<(usize, usize)> {
        let n = u16_at(dir + 12).unwrap_or(0) + u16_at(dir + 14).unwrap_or(0);
        (0..n.min(4096)).filter_map(|i| Some((u32_at(dir + 16 + i * 8)?, u32_at(dir + 20 + i * 8)?))).collect()
    };
    let mut count = std::collections::HashMap::new();
    for (_, t) in entries(off) {
        if t & 0x8000_0000 == 0 { continue; }
        for (_, n) in entries(off + (t & 0x7fff_ffff)) {
            if n & 0x8000_0000 == 0 { continue; }
            for (lang, _) in entries(off + (n & 0x7fff_ffff)) { *count.entry(lang & 0xffff).or_insert(0u32) += 1; }
        }
    }
    let lang_of = |id: usize| -> Option<&'static str> {
        Some(match id & 0x3ff { 0x11 => "ja", 0x12 => "ko", 0x19 | 0x22 | 0x23 | 0x02 | 0x1a2 => "ru",
            0x04 => if id == 0x404 || id == 0xc04 || id == 0x1404 { "tw" } else { "zh" }, _ => return None })
    };
    // a language that needs its own code page wins over neutral / English marks
    count.into_iter().filter_map(|(id, n)| lang_of(id).map(|l| (l, n))).max_by_key(|x| x.1).map(|x| x.0)
}

fn sjis_text(b: &[u8]) -> bool {
    // a run of ≥3 hiragana/katakana characters in Shift-JIS; ten such runs mean Japanese text
    let kana = |a: u8, c: u8| (a == 0x82 && (0x9F..=0xF1).contains(&c)) || (a == 0x83 && (0x40..=0x96).contains(&c));
    let (mut runs, mut i) = (0, 0);
    while i + 6 <= b.len() {
        if kana(b[i], b[i + 1]) && kana(b[i + 2], b[i + 3]) && kana(b[i + 4], b[i + 5]) {
            runs += 1; if runs >= 10 { return true; }
            i += 6; while i + 2 <= b.len() && kana(b[i], b[i + 1]) { i += 2; }
        } else { i += 1; }
    }
    false
}

/// Splits a parameters line into words like Windows does: spaces separate, "double quotes" keep spaces inside.
pub fn split_args(line: &str) -> Vec<String> {
    let (mut out, mut cur, mut quoted, mut any) = (Vec::new(), String::new(), false, false);
    for ch in line.chars() {
        match ch {
            '"' => { quoted = !quoted; any = true; }
            c if c.is_whitespace() && !quoted => { if any { out.push(std::mem::take(&mut cur)); any = false; } }
            c => { cur.push(c); any = true; }
        }
    }
    if any { out.push(cur); }
    out
}

/// Exit code of the started program, once it has ended (same call on every system; see winhost.rs for Windows)
pub fn wait_code(c: &mut std::process::Child) -> Option<i32> { c.wait().ok().and_then(|s| s.code()) }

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
            // ordinary windows are layer 0, but a game that took the whole screen (display mode change, captured
            // display) sits on a high "shielding" layer — that is still the program's window. Skip only the
            // desktop (negative layers) and the menu-bar / Dock / status-icon layers (a tray icon is not a window).
            match num(d, k_layer) { Some(l) if l >= 0 && !matches!(l, 20 | 24 | 25) => {}, _ => continue }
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

/// Processes running from our Wine folder right now (each Windows program is one of them, wineserver too).
/// Used to notice that a new program has started after the windows went away (an installer's «Run now»).
/// Mac only; elsewhere: empty.
pub fn wine_pids(p: &Paths) -> Vec<i32> {
    #[cfg(target_os = "macos")]
    unsafe {
        use std::ffi::c_void;
        let wine_dir = std::fs::canonicalize(&p.wine).unwrap_or(p.wine.clone());
        let mut pids = vec![0i32; 8192];
        let n = libc::proc_listallpids(pids.as_mut_ptr() as *mut c_void, (pids.len() * 4) as i32);
        if n <= 0 { return Vec::new(); }
        pids.truncate(n as usize);
        return pids.into_iter().filter(|&pid| {
            if pid <= 0 { return false; }
            let mut buf = [0u8; 4096];
            let k = libc::proc_pidpath(pid, buf.as_mut_ptr() as *mut c_void, buf.len() as u32);
            if k <= 0 { return false; }
            let path = PathBuf::from(String::from_utf8_lossy(&buf[..k as usize]).into_owned());
            path.starts_with(&wine_dir) || path.starts_with(&p.wine)
        }).collect();
    }
    #[allow(unreachable_code)]
    { let _ = p; Vec::new() }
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

// On the Mac a program installs into the item's own Windows (its bottle), so deleting the item removes it completely:
// no list of installed programs to read, no uninstaller to run, no disc to take out of a drive (the disc is a folder, D:).
pub fn installed_info(_bottle: &Path) -> serde_json::Value { serde_json::Value::Null }
pub fn uninstall(_p: &Paths, _id: &str) -> Result<(), String> { Err("на Mac программа удаляется вместе со своей Windows".into()) }
pub fn release(_p: &Paths, _id: &str) {}
pub fn eject_disc() {}
