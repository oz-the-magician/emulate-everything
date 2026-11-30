//! Built-in engine host ("path B"): loads a libretro core (PPSSPP for PSP; Play! / PCEE2 for PS2) and runs it
//! inside our own window. The core draws into an offscreen OpenGL framebuffer; every frame is
//! read back and handed to the page, which paints it on a <canvas>. Sound goes straight to the
//! speakers, keys come from the page. Pause menu, hints etc. are ordinary HTML on top.
#![allow(dead_code)]

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::ffi::{c_char, c_void, CStr, CString};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

// ---------- libretro C types (libretro.h) ----------
#[repr(C)]
struct GameInfo { path: *const c_char, data: *const c_void, size: usize, meta: *const c_char }
#[repr(C)]
struct SystemInfo { library_name: *const c_char, library_version: *const c_char, valid_extensions: *const c_char, need_fullpath: bool, block_extract: bool }
#[repr(C)] #[derive(Default, Clone, Copy, Debug)]
struct Geometry { base_width: u32, base_height: u32, max_width: u32, max_height: u32, aspect_ratio: f32 }
#[repr(C)] #[derive(Default, Clone, Copy, Debug)]
struct Timing { fps: f64, sample_rate: f64 }
#[repr(C)] #[derive(Default, Clone, Copy, Debug)]
struct AvInfo { geometry: Geometry, timing: Timing }
#[repr(C)]
struct HwRender {
    context_type: u32,
    context_reset: Option<unsafe extern "C" fn()>,
    get_current_framebuffer: Option<unsafe extern "C" fn() -> usize>,
    get_proc_address: Option<unsafe extern "C" fn(*const c_char) -> *const c_void>,
    depth: bool, stencil: bool, bottom_left_origin: bool,
    version_major: u32, version_minor: u32,
    cache_context: bool,
    context_destroy: Option<unsafe extern "C" fn()>,
    debug_context: bool,
}
#[repr(C)]
struct Variable { key: *const c_char, value: *const c_char }

const HW_OPENGL: u32 = 1;
const HW_OPENGL_CORE: u32 = 3;
const EXP: u32 = 0x10000;
const FRAME_VALID: usize = usize::MAX; // RETRO_HW_FRAME_BUFFER_VALID == (void*)-1

// RetroPad button numbers (RETRO_DEVICE_ID_JOYPAD_*)
pub const DEV_JOYPAD: u32 = 1;
pub const DEV_ANALOG: u32 = 5;
/// The pad chosen from the engine's own list (SET_CONTROLLER_INFO); plain RetroPad if it offers none
static PAD_DEVICE: AtomicU32 = AtomicU32::new(1);
pub const ID_MASK: u32 = 256;
/// Which pad inputs the engine has asked for (each logged once per launch, for «не те кнопки» checks)
static SEEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
const PAD_NAMES: [&str; 16] = ["✕ (B)", "□ (Y)", "Select", "Start", "крестовина вверх", "крестовина вниз", "крестовина влево", "крестовина вправо",
                               "○ (A)", "△ (X)", "L1", "R1", "L2", "R2", "L3", "R3"];
fn seen_input(device: u32, index: u32, id: u32) {
    let (bit, what) = match (device & 0xff, index) {
        (DEV_JOYPAD, _) if id == ID_MASK => (62, "все кнопки разом (одним запросом)".to_string()),
        (DEV_JOYPAD, _) if id < 16 => (id, format!("кнопка {}", PAD_NAMES[id as usize])),
        (DEV_ANALOG, 0) if id < 2 => (16 + id, format!("левый стик, ось {}", if id == 0 { "X" } else { "Y" })),
        (DEV_ANALOG, 1) if id < 2 => (18 + id, format!("правый стик, ось {}", if id == 0 { "X" } else { "Y" })),
        (DEV_ANALOG, 2) if id < 16 => (20 + id, format!("сила нажатия кнопки {}", PAD_NAMES[id as usize])),
        _ => (63, format!("неизвестный вход (устройство {device}, {index}, {id})")),
    };
    let m = 1u64 << bit;
    if SEEN.fetch_or(m, Ordering::Relaxed) & m == 0 { note(&format!("игра опрашивает: {what}")); }
}

// ---------- state shared with the page (any thread) ----------
pub struct Frame { pub w: u32, pub h: u32, pub seq: u32, pub rgba: Vec<u8> }
pub struct Shared {
    pub frame: Mutex<Frame>,
    pub buttons: AtomicU32,   // bit n = RetroPad button n
    pub ax: AtomicI32, pub ay: AtomicI32, // left stick, -32767..32767, y down = positive
    pub rx: AtomicI32, pub ry: AtomicI32, // right stick (PS2)
    pub fast: AtomicBool, pub paused: AtomicBool, pub stop: AtomicBool, pub running: AtomicBool,
    pub error: Mutex<Option<String>>,
    pub aspect: Mutex<f32>,
}
pub fn shared() -> &'static Shared {
    static S: OnceLock<Shared> = OnceLock::new();
    S.get_or_init(|| Shared {
        frame: Mutex::new(Frame { w: 0, h: 0, seq: 0, rgba: Vec::new() }),
        buttons: AtomicU32::new(0), ax: AtomicI32::new(0), ay: AtomicI32::new(0), rx: AtomicI32::new(0), ry: AtomicI32::new(0),
        fast: AtomicBool::new(false), paused: AtomicBool::new(false), stop: AtomicBool::new(false),
        running: AtomicBool::new(false), error: Mutex::new(None), aspect: Mutex::new(0.0),
    })
}

// ---------- state that lives only on the engine thread ----------
struct Emu {
    vars: HashMap<String, CString>,
    overrides: HashMap<String, String>,
    sys_dir: CString, save_dir: CString,
    pixfmt: u32,
    av: AvInfo,
    hw: Option<Hw>,
    audio: Arc<Mutex<VecDeque<i16>>>,
    audio_cap: usize,
}
struct Hw {
    context_type: u32,
    reset: Option<unsafe extern "C" fn()>,
    destroy: Option<unsafe extern "C" fn()>,
    bottom_left: bool,
    gl: Option<gl::Ctx>,
    fbo: gl::Fbo,
}
thread_local! { static EMU: RefCell<Option<Emu>> = const { RefCell::new(None) }; }

fn with_emu<R>(f: impl FnOnce(&mut Emu) -> R) -> Option<R> {
    EMU.with(|e| e.borrow_mut().as_mut().map(f))
}

// ---------- the core's functions ----------
struct Core {
    run: unsafe extern "C" fn(),
    unload_game: unsafe extern "C" fn(),
    deinit: unsafe extern "C" fn(),
}

/// Everything needed to start a game.
pub struct Start {
    pub name: String,       // short engine name for the log: ppsspp, play, pcee2
    pub core: PathBuf,      // .../<engine>_libretro.dylib
    pub system: PathBuf,    // the engine's system folder (PPSSPP/ fonts, pcsx2/bios …)
    pub saves: PathBuf,     // where the game's own saves go
    pub game: PathBuf,
    pub options: Vec<(String, String)>, // core option overrides
}

/// Starts the engine thread; returns once the game is loaded (or failed to load).
pub fn start(s: Start) -> Result<(), String> {
    let sh = shared();
    if sh.running.load(Ordering::SeqCst) { return Err("Прошлый файл завис и всё ещё занимает движок. Закройте приложение (⌘Q) и откройте снова.".into()); }
    sh.stop.store(false, Ordering::SeqCst);
    sh.paused.store(false, Ordering::SeqCst);
    sh.buttons.store(0, Ordering::SeqCst);
    sh.ax.store(0, Ordering::SeqCst); sh.ay.store(0, Ordering::SeqCst);
    sh.rx.store(0, Ordering::SeqCst); sh.ry.store(0, Ordering::SeqCst);
    *ENGINE_TAG.lock().unwrap() = s.name.clone();
    *sh.error.lock().unwrap() = None;
    { let mut f = sh.frame.lock().unwrap(); f.w = 0; f.h = 0; f.rgba.clear(); }
    sh.running.store(true, Ordering::SeqCst);
    idle();
    start_watchdog();
    let (tx, rx) = std::sync::mpsc::channel::<Result<(), String>>();
    std::thread::Builder::new().name("engine".into()).stack_size(16 << 20).spawn(move || {
        let r = engine_thread(s, &tx);
        if let Err(e) = r {
            note(&format!("ошибка: {e}"));
            *shared().error.lock().unwrap() = Some(e.clone());
            let _ = tx.send(Err(e));
        }
        EMU.with(|e| *e.borrow_mut() = None);
        shared().running.store(false, Ordering::SeqCst);
    }).map_err(|e| e.to_string())?;
    match rx.recv_timeout(Duration::from_secs(60)) {
        Ok(r) => r,
        Err(_) => Err("движок не ответил за минуту".into()),
    }
}

pub fn stop() {
    shared().stop.store(true, Ordering::SeqCst);
    for _ in 0..300 { // wait up to 3 s for the thread to finish
        if !shared().running.load(Ordering::SeqCst) { return; }
        std::thread::sleep(Duration::from_millis(10));
    }
    // the engine doesn't come back: we stop waiting, the app stays usable (another game needs a restart)
    note("[сторож] движок не отпускает управление — выход без него; следующий файл можно запустить после перезапуска приложения");
}

/// Loads a core once and keeps it for the whole life of the app. Unloading it right after a game
/// crashed the app: the engine's own background threads were still finishing their work in code
/// that was already gone. Big emulators keep cores loaded for the same reason.
fn core_library(path: &std::path::Path) -> Result<&'static libloading::Library, String> {
    static LOADED: OnceLock<Mutex<HashMap<PathBuf, &'static libloading::Library>>> = OnceLock::new();
    let mut map = LOADED.get_or_init(|| Mutex::new(HashMap::new())).lock().unwrap();
    if let Some(l) = map.get(path) { return Ok(*l); }
    let lib = unsafe { libloading::Library::new(path) }.map_err(|e| format!("не удалось открыть ядро: {e}"))?;
    let lib: &'static libloading::Library = Box::leak(Box::new(lib));
    map.insert(path.to_path_buf(), lib);
    Ok(lib)
}

// ---------- engine log: Documents/Emulate Everything/engine-log.txt ----------
// Notes about what the engine is doing, the core's own warnings and the reason of a crash.
// Started fresh for every game, so after a crash the last lines show where it happened.
#[cfg(unix)]
static LOG_FD: AtomicI32 = AtomicI32::new(-1);

/// Opens the log for one more launch. The file keeps the history of earlier launches (about the
/// last 2 MB), each launch starts with a header line: time, engine, game.
pub fn log_open(path: &std::path::Path, header: &str) {
    LAST_ERR.lock().unwrap().clear();
    // keep the file small: when it grows past 2 MB, only its last 1.5 MB stay
    if let Ok(meta) = std::fs::metadata(path) {
        if meta.len() > 2 << 20 {
            if let Ok(all) = std::fs::read(path) {
                let mut cut = all.len() - (3 << 19);
                while cut < all.len() && all[cut] != b'\n' { cut += 1; }
                let _ = std::fs::write(path, &all[(cut + 1).min(all.len())..]);
            }
        }
    }
    if let Ok(f) = std::fs::OpenOptions::new().create(true).append(true).open(path) { log_set_file(f); }
    *LOG_T0.lock().unwrap() = Some(Instant::now());
    raw_line(&format!("\n===== {} · {header} =====\n", now_text()));
    capture_output();
    static HOOKS: std::sync::Once = std::sync::Once::new();
    HOOKS.call_once(|| {
        // an error inside our own code
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| { log_line(&format!("[сбой] ошибка в приложении: {info}")); prev(info); }));
        // a hard crash (also inside the engine): write which kind, then let macOS handle it as usual
        #[cfg(unix)]
        unsafe {
            for sig in [libc::SIGSEGV, libc::SIGBUS, libc::SIGABRT, libc::SIGILL, libc::SIGFPE, libc::SIGTRAP] {
                libc::signal(sig, on_crash as extern "C" fn(i32) as libc::sighandler_t);
            }
        }
    });
}

#[cfg(unix)]
extern "C" fn on_crash(sig: i32) {
    // only the simplest calls are allowed here
    let msg: &[u8] = match sig {
        libc::SIGSEGV => "[сбой] SIGSEGV: обращение к чужой памяти\n".as_bytes(),
        libc::SIGBUS => "[сбой] SIGBUS: обращение к чужой памяти\n".as_bytes(),
        libc::SIGABRT => "[сбой] SIGABRT: программа сама прервала работу\n".as_bytes(),
        libc::SIGILL => "[сбой] SIGILL: неверная команда процессора\n".as_bytes(),
        libc::SIGTRAP => "[сбой] SIGTRAP: сработала внутренняя проверка\n".as_bytes(),
        _ => "[сбой] SIGFPE: ошибка в вычислениях\n".as_bytes(),
    };
    let fd = LOG_FD.load(Ordering::SeqCst);
    unsafe {
        if fd >= 0 { libc::write(fd, msg.as_ptr() as *const c_void, msg.len()); }
        libc::signal(sig, libc::SIG_DFL);
        libc::raise(sig);
    }
}

static LOG_T0: Mutex<Option<Instant>> = Mutex::new(None);
#[cfg(unix)]
static ORIG_ERR: AtomicI32 = AtomicI32::new(-1); // the app's real error output (before capture_output)

// The log file itself. On Mac/Linux it is a raw file number, so even the crash handler (which may only
// make the simplest calls) can still write its last line. On Windows it is an ordinary file under a lock.
#[cfg(unix)]
fn log_set_file(f: std::fs::File) {
    use std::os::fd::IntoRawFd;
    let old = LOG_FD.swap(f.into_raw_fd(), Ordering::SeqCst);
    if old >= 0 { unsafe { libc::close(old); } }
}
#[cfg(unix)]
fn log_is_open() -> bool { LOG_FD.load(Ordering::SeqCst) >= 0 }
#[cfg(unix)]
fn raw_line(line: &str) {
    let fd = LOG_FD.load(Ordering::SeqCst);
    if fd >= 0 { unsafe { libc::write(fd, line.as_ptr() as *const c_void, line.len()); } }
}
/// The same line also goes to the app's real error output (seen when it is started from a terminal)
#[cfg(unix)]
fn echo_err(text: &str) {
    let e = ORIG_ERR.load(Ordering::SeqCst);
    let e = if e >= 0 { e } else { 2 };
    unsafe { libc::write(e, text.as_ptr() as *const c_void, text.len()); }
}

#[cfg(not(unix))]
static LOG_FILE: Mutex<Option<std::fs::File>> = Mutex::new(None);
#[cfg(not(unix))]
fn log_set_file(f: std::fs::File) { *LOG_FILE.lock().unwrap() = Some(f); }
#[cfg(not(unix))]
fn log_is_open() -> bool { LOG_FILE.lock().unwrap().is_some() }
#[cfg(not(unix))]
fn raw_line(line: &str) {
    use std::io::Write;
    if let Some(f) = LOG_FILE.lock().unwrap().as_mut() { let _ = f.write_all(line.as_bytes()); }
}
#[cfg(not(unix))]
fn echo_err(text: &str) { use std::io::Write; let _ = std::io::stderr().write_all(text.as_bytes()); }

/// One line of the log, with seconds since this launch started.
fn log_line(text: &str) {
    echo_err(&format!("{text}\n"));
    let t = LOG_T0.lock().unwrap().map(|t| t.elapsed().as_secs_f64()).unwrap_or(0.0);
    raw_line(&format!("{t:8.2}s {text}\n"));
}

/// Notes from the game page (start, first picture, pause, errors on the page …).
pub fn page_note(text: &str) { log_line(&format!("[экран] {text}")); }
/// A line from the Wine side into the engine log
/// Opens the engine log if nothing has opened it yet in this run (notes from the page come before any game)
pub fn ensure_log(path: &std::path::Path) { if !log_is_open() { log_open(path, "приложение"); } }
/// The last error-looking line programs printed since the last log_open (shown to the user when a program quits at once)
static LAST_ERR: Mutex<String> = Mutex::new(String::new());
pub fn last_err() -> String { LAST_ERR.lock().unwrap().clone() }
pub fn wine_note(text: &str) { log_line(&format!("[wine] {text}")); }

/// Local date and time for the launch header.
#[cfg(unix)]
fn now_text() -> String {
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec)
    }
}
#[cfg(windows)]
fn now_text() -> String {
    #[repr(C)]
    #[derive(Default)]
    struct SystemTime { year: u16, month: u16, weekday: u16, day: u16, hour: u16, minute: u16, second: u16, ms: u16 }
    #[link(name = "kernel32")]
    extern "system" { fn GetLocalTime(t: *mut SystemTime); }
    let mut t = SystemTime::default();
    unsafe { GetLocalTime(&mut t); }
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", t.year, t.month, t.day, t.hour, t.minute, t.second)
}

/// Everything engines print on their own (not through our log channel) also goes to the log:
/// the app's standard output and error output are redirected into a pipe that is read line by line.
#[cfg(not(unix))]
fn capture_output() {}
#[cfg(unix)]
fn capture_output() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe {
        let mut fds = [0i32; 2];
        if libc::pipe(fds.as_mut_ptr()) != 0 { return; }
        ORIG_ERR.store(libc::dup(2), Ordering::SeqCst);
        #[cfg(target_os = "macos")]
        { extern "C" { static __stdoutp: *mut libc::FILE; } libc::setvbuf(__stdoutp, std::ptr::null_mut(), libc::_IOLBF, 0); }
        libc::dup2(fds[1], 1);
        libc::dup2(fds[1], 2);
        libc::close(fds[1]);
        let rd = fds[0];
        let _ = std::thread::Builder::new().name("output-to-log".into()).spawn(move || {
            use std::io::BufRead;
            use std::os::fd::FromRawFd;
            let r = std::io::BufReader::new(std::fs::File::from_raw_fd(rd));
            // MoltenVK's info block ("[mvk-info] …" plus tab-indented lines) is noise: skipped
            let mut mvk = false;
            for line in r.split(b'\n').flatten() {
                let t = String::from_utf8_lossy(&line).trim_end().to_string();
                if t.starts_with("[mvk-info]") { mvk = true; continue; }
                if mvk && t.starts_with('\t') { continue; }
                mvk = false;
                if t.is_empty() { continue; }
                let low = t.to_lowercase();
                if (low.contains("err:") || low.contains("error") || low.contains("failed")) && !low.contains("fixme") {
                    *LAST_ERR.lock().unwrap() = t.trim().to_string();
                }
                log_line(&format!("[вывод] {t}"));
            }
        });
    });
}

// ---------- watchdog: which step the engine is busy with, and for how long ----------
static BUSY: Mutex<Option<(&'static str, Instant)>> = Mutex::new(None);
fn busy(stage: &'static str) { *BUSY.lock().unwrap() = Some((stage, Instant::now())); }
fn idle() { *BUSY.lock().unwrap() = None; }

/// While a game runs: if the engine hasn't come back from a step for more than 3 s, say so in the
/// log every 5 s — a frozen engine then shows where it is stuck.
fn start_watchdog() {
    let _ = std::thread::Builder::new().name("watchdog".into()).spawn(|| {
        let mut last_said: Option<Instant> = None;
        std::thread::sleep(Duration::from_millis(500));
        while shared().running.load(Ordering::SeqCst) {
            let b = *BUSY.lock().unwrap();
            if let Some((stage, since)) = b {
                let s = since.elapsed().as_secs_f64();
                if s > 3.0 && last_said.map(|t| t.elapsed() >= Duration::from_secs(5)).unwrap_or(true) {
                    note(&format!("[сторож] движок не отвечает: шаг «{stage}» идёт уже {s:.0} с"));
                    last_said = Some(Instant::now());
                }
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    });
}

/// Short notes about what the engine is doing.
fn note(text: &str) { flush_repeats(); log_line(&format!("[engine] {text}")); }

fn cstr(p: &std::path::Path) -> CString { CString::new(p.to_string_lossy().as_bytes()).unwrap_or_default() }

unsafe fn sym<T: Copy>(lib: &libloading::Library, name: &str) -> Result<T, String> {
    let s: libloading::Symbol<T> = lib.get(name.as_bytes()).map_err(|e| format!("в ядре нет {name}: {e}"))?;
    Ok(*s)
}

fn engine_thread(s: Start, tx: &std::sync::mpsc::Sender<Result<(), String>>) -> Result<(), String> {
    std::fs::create_dir_all(&s.saves).ok();
    let audio = Arc::new(Mutex::new(VecDeque::<i16>::with_capacity(44100)));
    EMU.with(|e| *e.borrow_mut() = Some(Emu {
        vars: HashMap::new(),
        overrides: s.options.iter().cloned().collect(),
        sys_dir: cstr(&s.system), save_dir: cstr(&s.saves),
        pixfmt: 0, av: AvInfo::default(), hw: None,
        audio: audio.clone(), audio_cap: 44100 / 5,
    }));

    unsafe {
        let lib = core_library(&s.core)?;
        let set_env: unsafe extern "C" fn(unsafe extern "C" fn(u32, *mut c_void) -> bool) = sym(&lib, "retro_set_environment")?;
        let set_video: unsafe extern "C" fn(unsafe extern "C" fn(*const c_void, u32, u32, usize)) = sym(&lib, "retro_set_video_refresh")?;
        let set_sample: unsafe extern "C" fn(unsafe extern "C" fn(i16, i16)) = sym(&lib, "retro_set_audio_sample")?;
        let set_batch: unsafe extern "C" fn(unsafe extern "C" fn(*const i16, usize) -> usize) = sym(&lib, "retro_set_audio_sample_batch")?;
        let set_poll: unsafe extern "C" fn(unsafe extern "C" fn()) = sym(&lib, "retro_set_input_poll")?;
        let set_state: unsafe extern "C" fn(unsafe extern "C" fn(u32, u32, u32, u32) -> i16) = sym(&lib, "retro_set_input_state")?;
        let init: unsafe extern "C" fn() = sym(&lib, "retro_init")?;
        let sys_info: unsafe extern "C" fn(*mut SystemInfo) = sym(&lib, "retro_get_system_info")?;
        let av_info: unsafe extern "C" fn(*mut AvInfo) = sym(&lib, "retro_get_system_av_info")?;
        let load: unsafe extern "C" fn(*const GameInfo) -> bool = sym(&lib, "retro_load_game")?;
        let port_dev: unsafe extern "C" fn(u32, u32) = sym(&lib, "retro_set_controller_port_device")?;
        let core = Core {
            run: sym(&lib, "retro_run")?,
            unload_game: sym(&lib, "retro_unload_game")?,
            deinit: sym(&lib, "retro_deinit")?,
        };

        set_env(cb_env);
        busy("запуск ядра");
        guarded(init).map_err(|e| engine_error("запуск ядра", e))?;
        idle();
        set_video(cb_video); set_sample(cb_sample); set_batch(cb_batch);
        set_poll(cb_poll); set_state(cb_state);

        let mut si: SystemInfo = std::mem::zeroed();
        sys_info(&mut si);
        let game_path = cstr(&s.game);
        let data; // keeps the file alive while loading when the core wants bytes, not a path
        let mut gi = GameInfo { path: game_path.as_ptr(), data: std::ptr::null(), size: 0, meta: std::ptr::null() };
        if !si.need_fullpath {
            data = std::fs::read(&s.game).map_err(|e| e.to_string())?;
            gi.data = data.as_ptr() as *const c_void; gi.size = data.len();
        }
        if !si.library_name.is_null() {
            let v = if si.library_version.is_null() { String::new() } else { CStr::from_ptr(si.library_version).to_string_lossy().into_owned() };
            note(&format!("ядро: {} {v}", CStr::from_ptr(si.library_name).to_string_lossy()));
        }
        note(&format!("открываю игру {}", s.game.display()));
        busy("открытие игры");
        let loaded = guarded_load(load, &gi);
        idle();
        match loaded {
            Ok(true) => {}
            Ok(false) => { let _ = guarded(core.deinit); return Err("Движок не смог открыть этот файл.".into()); }
            Err(e) => return Err(engine_error("открытие игры", e)),
        }
        SEEN.store(0, Ordering::Relaxed);
        let pad_dev = PAD_DEVICE.swap(DEV_JOYPAD, Ordering::SeqCst);
        note(&format!("джойстик для игрока 1: {}", if pad_dev == DEV_JOYPAD { "обычный".to_string() } else { format!("со стиками ({pad_dev})") }));
        port_dev(0, pad_dev);
        let mut av = AvInfo::default();
        av_info(&mut av);
        if av.timing.fps <= 1.0 { av.timing.fps = 60.0; }
        if av.timing.sample_rate <= 1.0 { av.timing.sample_rate = 44100.0; }
        let aspect = if av.geometry.aspect_ratio > 0.0 { av.geometry.aspect_ratio }
                     else { av.geometry.base_width as f32 / av.geometry.base_height.max(1) as f32 };
        *shared().aspect.lock().unwrap() = aspect;
        let hw_ready = with_emu(|e| {
            e.av = av;
            e.audio_cap = (av.timing.sample_rate as usize) * 2 / 5; // 0.2 s of stereo
            e.hw.as_mut().map(|hw| {
                hw.fbo = gl::Fbo::create(av.geometry.max_width.max(av.geometry.base_width), av.geometry.max_height.max(av.geometry.base_height));
                hw.reset
            })
        }).flatten();
        if let Some(Some(reset)) = hw_ready { busy("подготовка графики"); guarded(reset).map_err(|e| engine_error("подготовка графики", e))?; idle(); }

        // sound: opened here and kept alive by this thread
        let _stream = audio_out::open(audio.clone(), av.timing.sample_rate);

        note(&format!("игра загружена: {}x{}, {:.2} кадр/с, звук {} Гц, видеокарта: {}", av.geometry.base_width, av.geometry.base_height,
            av.timing.fps, av.timing.sample_rate, if hw_ready.is_some() { "да" } else { "нет" }));
        let _ = tx.send(Ok(()));

        // main loop, paced by the game's own frame rate
        let sh = shared();
        let frame = Duration::from_secs_f64(1.0 / av.timing.fps);
        let mut next = Instant::now();
        let mut was_paused = false;
        let mut frames: u64 = 0;
        while !sh.stop.load(Ordering::SeqCst) {
            let p = sh.paused.load(Ordering::SeqCst);
            if p != was_paused { note(if p { "пауза" } else { "продолжаю: следующий кадр…" }); was_paused = p; if !p { frames = 0; } }
            if p {
                std::thread::sleep(Duration::from_millis(16));
                next = Instant::now();
                continue;
            }
            busy(if frames == 0 { "первый кадр игры" } else { "кадр игры" });
            let r = guarded(core.run);
            idle();
            if let Err(e) = r {
                // the engine is in an unknown state now: don't ask it to clean up, just stop
                return Err(engine_error("игра", e));
            }
            frames += 1;
            if frames == 1 || frames == 60 { note(&format!("кадр {frames} готов")); }
            let now = Instant::now();
            if sh.fast.load(Ordering::Relaxed) { next = now; continue; }
            next += frame;
            if next > now { std::thread::sleep(next - now); }
            else if now - next > Duration::from_millis(250) { next = now; } // fell behind: don't try to catch up
        }

        // order as in RetroArch: graphics clean-up first, then the game is unloaded.
        // The other way round the engine tidied up graphics it had already freed → crash on exit.
        // It is called without holding our own state, because the engine may call us back meanwhile.
        let destroy = with_emu(|e| e.hw.as_ref().and_then(|h| h.destroy)).flatten();
        if let Some(d) = destroy { note("выход: ядро убирает графику"); let _ = guarded(d).map_err(|e| engine_error("выход", e)); }
        busy("выход");
        note("выход: выгружаю игру");
        let _ = guarded(core.unload_game).map_err(|e| engine_error("выход", e));
        note("выход: останавливаю ядро");
        let _ = guarded(core.deinit).map_err(|e| engine_error("выход", e));
        idle();
        note("выход: готово");
        // the library itself stays loaded (see core_library)
    }
    Ok(())
}

// ---------- callbacks the core calls ----------
unsafe extern "C" fn cb_env(cmd: u32, data: *mut c_void) -> bool {
    let cmd_base = cmd & !EXP;
    if EMU.with(|e| e.try_borrow().map(|b| b.is_none()).unwrap_or(false)) {
        note(&format!("ядро спрашивает {cmd_base} не из своего потока"));
    }
    match (cmd_base, cmd & EXP != 0) {
        (3, _) => { if !data.is_null() { *(data as *mut bool) = true; } true } // GET_CAN_DUPE
        (6, _) => true, // SET_MESSAGE
        (7, _) => { shared().stop.store(true, Ordering::SeqCst); true } // SHUTDOWN
        (8, _) => true, // SET_PERFORMANCE_LEVEL
        (9, _) => with_emu(|e| { *(data as *mut *const c_char) = e.sys_dir.as_ptr(); true }).unwrap_or(false), // GET_SYSTEM_DIRECTORY
        (31, _) => with_emu(|e| { *(data as *mut *const c_char) = e.save_dir.as_ptr(); true }).unwrap_or(false), // GET_SAVE_DIRECTORY
        (10, _) => { // SET_PIXEL_FORMAT
            let f = *(data as *const u32);
            if f > 2 { return false; }
            with_emu(|e| e.pixfmt = f); true
        }
        (11, _) | (13, _) => true, // input descriptors, disk control: noted, not used yet
        (35, _) => { // SET_CONTROLLER_INFO: which pads the engine offers on port 1 — pick the one with sticks (DualShock)
            #[repr(C)] struct Desc { desc: *const std::os::raw::c_char, id: u32 }
            #[repr(C)] struct Info { types: *const Desc, num: u32 }
            if !data.is_null() {
                let info = &*(data as *const Info);
                if !info.types.is_null() {
                    let mut names = Vec::new(); let mut pick = None;
                    for i in 0..info.num as usize {
                        let d = &*info.types.add(i);
                        let name = if d.desc.is_null() { String::new() } else { std::ffi::CStr::from_ptr(d.desc).to_string_lossy().into_owned() };
                        let low = name.to_lowercase();
                        if pick.is_none() && (low.contains("dualshock") || low.contains("analog")) { pick = Some(d.id); }
                        names.push(format!("{name} ({})", d.id));
                    }
                    note(&format!("джойстики, что предлагает движок: {}", names.join(", ")));
                    if let Some(id) = pick { PAD_DEVICE.store(id, Ordering::SeqCst); }
                }
            }
            true
        }
        (14, _) => set_hw_render(data as *mut HwRender), // SET_HW_RENDER
        (15, _) => { // GET_VARIABLE
            let v = &mut *(data as *mut Variable);
            if v.key.is_null() { return false; }
            let key = CStr::from_ptr(v.key).to_string_lossy().into_owned();
            with_emu(|e| match e.vars.get(&key) { Some(c) => { v.value = c.as_ptr(); true } None => { v.value = std::ptr::null(); false } }).unwrap_or(false)
        }
        (16, _) => { // SET_VARIABLES: { key, "Description; default|other|…" } … { NULL, NULL }
            let mut p = data as *const Variable;
            with_emu(|e| {
                while !(*p).key.is_null() {
                    let key = CStr::from_ptr((*p).key).to_string_lossy().into_owned();
                    let desc = if (*p).value.is_null() { String::new() } else { CStr::from_ptr((*p).value).to_string_lossy().into_owned() };
                    let opts: Vec<String> = desc.split_once("; ").map(|(_, o)| o.split('|').map(|x| x.to_string()).collect()).unwrap_or_default();
                    let def = opts.first().cloned().unwrap_or_default();
                    // we can only draw with OpenGL: if the core lets us pick its renderer, pick OpenGL
                    // (no OpenGL on offer, e.g. PCEE2 on Mac: Vulkan / Metal / software → software, the picture comes ready-made)
                    let gl_pick = if key.contains("renderer") {
                        opts.iter().find(|o| o.eq_ignore_ascii_case("opengl"))
                            .or_else(|| opts.iter().find(|o| o.eq_ignore_ascii_case("software"))).cloned()
                    } else { None };
                    let val = e.overrides.get(&key).cloned().or(gl_pick).unwrap_or(def);
                    // the log lists every option of the engine: chosen value and what else is possible
                    log_line(&format!("[настройка] {key} = {val}   (варианты: {})", opts.join(" | ")));
                    e.vars.insert(key, CString::new(val).unwrap_or_default());
                    p = p.add(1);
                }
            });
            true
        }
        (17, _) => { if !data.is_null() { *(data as *mut bool) = false; } true } // GET_VARIABLE_UPDATE
        (70, _) => { // SET_VARIABLE (core changes one of its own options)
            if data.is_null() { return true; }
            let v = &*(data as *const Variable);
            if v.key.is_null() || v.value.is_null() { return false; }
            let key = CStr::from_ptr(v.key).to_string_lossy().into_owned();
            let val = CStr::from_ptr(v.value).to_owned();
            with_emu(|e| { e.vars.insert(key, val); }); true
        }
        (32, _) | (37, _) => { // SET_SYSTEM_AV_INFO / SET_GEOMETRY
            let g = if cmd_base == 32 { (*(data as *const AvInfo)).geometry } else { *(data as *const Geometry) };
            if cmd_base == 32 { with_emu(|e| e.av = *(data as *const AvInfo)); }
            let aspect = if g.aspect_ratio > 0.0 { g.aspect_ratio } else { g.base_width as f32 / g.base_height.max(1) as f32 };
            *shared().aspect.lock().unwrap() = aspect;
            with_emu(|e| if let Some(hw) = e.hw.as_mut() {
                if g.max_width > hw.fbo.w || g.max_height > hw.fbo.h { hw.fbo.destroy(); hw.fbo = gl::Fbo::create(g.max_width, g.max_height); }
            });
            true
        }
        (27, _) => { // GET_LOG_INTERFACE: the core's own warnings and errors go to our log
            #[repr(C)] struct LogCb { log: unsafe extern "C" fn(u32, *const c_char, ...) }
            *(data as *mut LogCb) = LogCb { log: ee_core_log }; true
        }
        (44, true) => true, // SET_HW_SHARED_CONTEXT
        (47, true) => { if !data.is_null() { *(data as *mut i32) = 3; } true } // GET_AUDIO_VIDEO_ENABLE: both
        (51, true) => true, // GET_INPUT_BITMASKS
        (56, _) => { // GET_PREFERRED_HW_RENDER
            if gl::AVAILABLE { *(data as *mut u32) = HW_OPENGL_CORE; true } else { false }
        }
        _ => false,
    }
}

// Calls into the engine go through src/guard.cpp: an error the engine "throws" becomes text here
// instead of closing the whole app.
extern "C" {
    fn ee_guard_void(f: unsafe extern "C" fn(), err: *mut c_char, n: libc::c_ulong) -> i32;
    fn ee_guard_load(f: unsafe extern "C" fn(*const GameInfo) -> bool, game: *const GameInfo, ok: *mut bool, err: *mut c_char, n: libc::c_ulong) -> i32;
}
unsafe fn guarded(f: unsafe extern "C" fn()) -> Result<(), String> {
    let mut buf = [0 as c_char; 512];
    if ee_guard_void(f, buf.as_mut_ptr(), buf.len() as libc::c_ulong) == 0 { Ok(()) }
    else { Err(CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned()) }
}
unsafe fn guarded_load(f: unsafe extern "C" fn(*const GameInfo) -> bool, gi: *const GameInfo) -> Result<bool, String> {
    let mut buf = [0 as c_char; 512]; let mut ok = false;
    if ee_guard_load(f, gi, &mut ok, buf.as_mut_ptr(), buf.len() as libc::c_ulong) == 0 { Ok(ok) }
    else { Err(CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned()) }
}
fn engine_error(stage: &str, e: String) -> String {
    note(&format!("[сбой] движок сообщил об ошибке ({stage}): {e}"));
    format!("Движок сообщил: {e}")
}

// The core's log messages: the C helper (log_shim.c) fills in the values and calls ee_log_line.
extern "C" { fn ee_core_log(level: u32, fmt: *const c_char, ...); }

/// Warnings and errors of the engine. The same message many times in a row becomes one line
/// with a counter, so the log stays short.
#[no_mangle]
pub unsafe extern "C" fn ee_log_line(level: u32, text: *const c_char) {
    if level < 2 || text.is_null() { return; }
    let t = CStr::from_ptr(text).to_string_lossy().trim_end().to_string();
    let mut last = LOG_LAST.lock().unwrap();
    if last.0 == t { last.1 += 1; return; }
    if last.1 > 0 { log_line(&format!("[{}] …(повторилось ещё {} раз)", tag(), last.1)); }
    *last = (t.clone(), 0);
    drop(last);
    log_line(&format!("[{}] {t}", tag()));
}

static LOG_LAST: Mutex<(String, u32)> = Mutex::new((String::new(), 0));
/// Name of the running engine, used as the tag of its own log lines: [ppsspp], [play], [pcee2].
static ENGINE_TAG: Mutex<String> = Mutex::new(String::new());
fn tag() -> String { let t = ENGINE_TAG.lock().unwrap(); if t.is_empty() { "core".into() } else { t.clone() } }

/// Writes the pending "repeated N more times" line before our own notes, so the order stays right.
fn flush_repeats() {
    let mut last = LOG_LAST.lock().unwrap();
    if last.1 > 0 { log_line(&format!("[{}] …(повторилось ещё {} раз)", tag(), last.1)); }
    *last = (String::new(), 0);
}

unsafe fn set_hw_render(cb: *mut HwRender) -> bool {
    if !gl::AVAILABLE { return false; }
    let cb = &mut *cb;
    let kind = match cb.context_type { 1 => "OpenGL 2", 3 => "OpenGL core", 2 => "OpenGL ES 2", 4 => "OpenGL ES 3", 6 => "Vulkan", 7 => "Direct3D 11", 8 => "Direct3D 10", 9 => "Direct3D 12", 10 => "Direct3D 9", 5 => "OpenGL ES (версия)", _ => "неизвестно" };
    note(&format!("ядро просит видеокарту: {kind} {}.{}", cb.version_major, cb.version_minor));
    if cb.context_type != HW_OPENGL_CORE && cb.context_type != HW_OPENGL { note("такой способ рисования мы пока не умеем — отказываю"); return false; }
    let ctx = match gl::Ctx::create(cb.context_type == HW_OPENGL_CORE) { Ok(c) => c, Err(e) => { eprintln!("GL: {e}"); return false; } };
    cb.get_current_framebuffer = Some(cb_fbo);
    cb.get_proc_address = Some(gl::proc_address);
    let hw = Hw { context_type: cb.context_type, reset: cb.context_reset, destroy: cb.context_destroy, bottom_left: cb.bottom_left_origin, gl: Some(ctx), fbo: gl::Fbo::default() };
    with_emu(|e| e.hw = Some(hw)).is_some()
}

unsafe extern "C" fn cb_fbo() -> usize { with_emu(|e| e.hw.as_ref().map(|h| h.fbo.id as usize)).flatten().unwrap_or(0) }

unsafe extern "C" fn cb_video(data: *const c_void, w: u32, h: u32, pitch: usize) {
    if data.is_null() || w == 0 || h == 0 { return; } // duplicate of the previous frame
    if EMU.with(|e| e.try_borrow().map(|b| b.is_none()).unwrap_or(false)) { note("кадр пришёл не из своего потока — пропускаю"); return; }
    let sh = shared();
    let mut f = sh.frame.lock().unwrap();
    let n = (w * h * 4) as usize;
    f.rgba.resize(n, 0);
    if data as usize == FRAME_VALID {
        // drawn by the GPU: read our framebuffer back
        let hw = with_emu(|e| e.hw.as_ref().map(|h| (h.fbo.id, h.fbo.w, h.fbo.h, h.bottom_left))).flatten();
        match hw { Some((id, fw, fh, flip)) => gl::read(id, fw, fh, w, h, flip, &mut f.rgba), None => return }
    } else {
        let fmt = with_emu(|e| e.pixfmt).unwrap_or(0);
        convert(data as *const u8, w, h, pitch, fmt, &mut f.rgba);
    }
    f.w = w; f.h = h; f.seq = f.seq.wrapping_add(1);
}

/// Software frame (any of the three libretro pixel formats) → RGBA, top row first.
unsafe fn convert(src: *const u8, w: u32, h: u32, pitch: usize, fmt: u32, out: &mut [u8]) {
    for y in 0..h as usize {
        let row = src.add(y * pitch);
        let o = &mut out[y * w as usize * 4..(y + 1) * w as usize * 4];
        for x in 0..w as usize {
            let (r, g, b) = match fmt {
                1 => { let p = row.add(x * 4); (*p.add(2), *p.add(1), *p) } // XRGB8888, little-endian
                2 => { let v = u16::from_le_bytes([*row.add(x * 2), *row.add(x * 2 + 1)]);
                       let (r, g, b) = ((v >> 11) & 31, (v >> 5) & 63, v & 31);
                       (((r << 3) | (r >> 2)) as u8, ((g << 2) | (g >> 4)) as u8, ((b << 3) | (b >> 2)) as u8) }
                _ => { let v = u16::from_le_bytes([*row.add(x * 2), *row.add(x * 2 + 1)]); // 0RGB1555
                       let (r, g, b) = ((v >> 10) & 31, (v >> 5) & 31, v & 31);
                       (((r << 3) | (r >> 2)) as u8, ((g << 3) | (g >> 2)) as u8, ((b << 3) | (b >> 2)) as u8) }
            };
            o[x * 4] = r; o[x * 4 + 1] = g; o[x * 4 + 2] = b; o[x * 4 + 3] = 255;
        }
    }
}

unsafe extern "C" fn cb_sample(l: i16, r: i16) { let a = [l, r]; cb_batch(a.as_ptr(), 1); }
unsafe extern "C" fn cb_batch(data: *const i16, frames: usize) -> usize {
    let s = std::slice::from_raw_parts(data, frames * 2);
    with_emu(|e| {
        let mut q = e.audio.lock().unwrap();
        q.extend(s.iter().copied());
        // too much waiting (fast-forward, slow speakers): drop the oldest sound rather than lag behind
        while q.len() > e.audio_cap { q.pop_front(); q.pop_front(); }
    });
    frames
}

unsafe extern "C" fn cb_poll() {}
unsafe extern "C" fn cb_state(port: u32, device: u32, index: u32, id: u32) -> i16 {
    if port != 0 { return 0; }
    seen_input(device, index, id);
    let sh = shared();
    match device & 0xff {
        DEV_JOYPAD => {
            let b = sh.buttons.load(Ordering::Relaxed);
            if id == ID_MASK { (b & 0xffff) as u16 as i16 } else if id < 16 { ((b >> id) & 1) as i16 } else { 0 }
        }
        DEV_ANALOG if index == 0 => match id { 0 => sh.ax.load(Ordering::Relaxed) as i16, 1 => sh.ay.load(Ordering::Relaxed) as i16, _ => 0 },
        DEV_ANALOG if index == 1 => match id { 0 => sh.rx.load(Ordering::Relaxed) as i16, 1 => sh.ry.load(Ordering::Relaxed) as i16, _ => 0 },
        // pressure-sensitive buttons (PS2 asks how hard L2/R2 etc. are pressed): pressed = full force
        DEV_ANALOG if index == 2 => if id < 16 && (sh.buttons.load(Ordering::Relaxed) >> id) & 1 == 1 { 0x7fff } else { 0 },
        _ => 0,
    }
}

// ---------- sound output ----------
mod audio_out {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    /// Plays the core's stereo 16-bit sound, converting its sample rate to the speakers' one.
    pub fn open(q: Arc<Mutex<VecDeque<i16>>>, src_rate: f64) -> Option<cpal::Stream> {
        let dev = cpal::default_host().default_output_device()?;
        let cfg = dev.default_output_config().ok()?;
        let ch = cfg.channels() as usize;
        let dst_rate = cfg.sample_rate().0 as f64;
        let step = src_rate / dst_rate;
        let mut pos = 0.0f64;
        let mut cur = [0.0f32; 2];
        let mut nxt = [0.0f32; 2];
        let stream = dev.build_output_stream::<f32, _, _>(
            &cfg.config(),
            move |out: &mut [f32], _| {
                let mut q = q.lock().unwrap();
                for frame in out.chunks_mut(ch) {
                    while pos >= 1.0 {
                        cur = nxt;
                        if q.len() >= 2 {
                            let l = q.pop_front().unwrap(); let r = q.pop_front().unwrap();
                            nxt = [l as f32 / 32768.0, r as f32 / 32768.0];
                        } // else: nothing new yet, hold the last sample (no click)
                        pos -= 1.0;
                    }
                    let t = pos as f32;
                    let l = cur[0] + (nxt[0] - cur[0]) * t;
                    let r = cur[1] + (nxt[1] - cur[1]) * t;
                    match ch { 1 => frame[0] = (l + r) * 0.5, _ => { frame[0] = l; frame[1] = r; for s in frame.iter_mut().skip(2) { *s = 0.0; } } }
                    pos += step;
                }
            },
            |e| eprintln!("sound: {e}"),
            None,
        ).ok()?;
        stream.play().ok()?;
        Some(stream)
    }
}

// ---------- OpenGL (macOS: CGL, an offscreen context without a window) ----------
#[cfg(target_os = "macos")]
mod gl {
    use std::ffi::{c_char, c_void};
    pub const AVAILABLE: bool = true;
    type Obj = *mut c_void;

    #[link(name = "OpenGL", kind = "framework")]
    extern "C" {
        fn CGLChoosePixelFormat(attribs: *const i32, pix: *mut Obj, npix: *mut i32) -> i32;
        fn CGLCreateContext(pix: Obj, share: Obj, ctx: *mut Obj) -> i32;
        fn CGLDestroyPixelFormat(pix: Obj) -> i32;
        fn CGLSetCurrentContext(ctx: Obj) -> i32;
        fn CGLDestroyContext(ctx: Obj) -> i32;
        fn glGenFramebuffers(n: i32, ids: *mut u32);
        fn glDeleteFramebuffers(n: i32, ids: *const u32);
        fn glBindFramebuffer(target: u32, id: u32);
        fn glGenRenderbuffers(n: i32, ids: *mut u32);
        fn glDeleteRenderbuffers(n: i32, ids: *const u32);
        fn glBindRenderbuffer(target: u32, id: u32);
        fn glRenderbufferStorage(target: u32, fmt: u32, w: i32, h: i32);
        fn glFramebufferRenderbuffer(target: u32, attach: u32, rbt: u32, rb: u32);
        fn glCheckFramebufferStatus(target: u32) -> u32;
        fn glPixelStorei(p: u32, v: i32);
        fn glReadPixels(x: i32, y: i32, w: i32, h: i32, fmt: u32, ty: u32, out: *mut c_void);
        fn glGetIntegerv(p: u32, out: *mut i32);
    }
    const FRAMEBUFFER: u32 = 0x8D40;
    const READ_FRAMEBUFFER: u32 = 0x8CA8;
    const READ_FB_BINDING: u32 = 0x8CAA;
    const RENDERBUFFER: u32 = 0x8D41;
    const RGBA8: u32 = 0x8058;
    const DEPTH24_STENCIL8: u32 = 0x88F0;
    const COLOR0: u32 = 0x8CE0;
    const DEPTH_STENCIL_ATT: u32 = 0x821A;
    const COMPLETE: u32 = 0x8CD5;
    const PACK_ALIGNMENT: u32 = 0x0D05;
    const RGBA: u32 = 0x1908;
    const UNSIGNED_BYTE: u32 = 0x1401;

    pub struct Ctx(Obj);
    impl Ctx {
        /// `core` = modern OpenGL 4.1 (what PPSSPP asks for); otherwise the old 2.1 one.
        pub fn create(core: bool) -> Result<Ctx, String> {
            let attrs: Vec<i32> = vec![
                99, if core { 0x4100 } else { 0x1000 }, // kCGLPFAOpenGLProfile
                73,          // accelerated
                96,          // allow offline renderers
                8, 24, 11, 8, 12, 24, 13, 8, // colour, alpha, depth, stencil
                0,
            ];
            unsafe {
                let mut pix: Obj = std::ptr::null_mut(); let mut n = 0;
                let e = CGLChoosePixelFormat(attrs.as_ptr(), &mut pix, &mut n);
                if e != 0 || pix.is_null() { return Err(format!("CGLChoosePixelFormat {e}")); }
                let mut ctx: Obj = std::ptr::null_mut();
                let e = CGLCreateContext(pix, std::ptr::null_mut(), &mut ctx);
                CGLDestroyPixelFormat(pix);
                if e != 0 || ctx.is_null() { return Err(format!("CGLCreateContext {e}")); }
                CGLSetCurrentContext(ctx);
                Ok(Ctx(ctx))
            }
        }
    }
    impl Drop for Ctx { fn drop(&mut self) { unsafe { CGLSetCurrentContext(std::ptr::null_mut()); CGLDestroyContext(self.0); } } }

    /// The core asks for OpenGL functions by name; the OpenGL framework exports all of them.
    pub unsafe extern "C" fn proc_address(name: *const c_char) -> *const c_void {
        libc::dlsym(libc::RTLD_DEFAULT, name) as *const c_void
    }

    #[derive(Default)]
    pub struct Fbo { pub id: u32, color: u32, depth: u32, pub w: u32, pub h: u32 }
    impl Fbo {
        /// Offscreen picture the core draws into (size = the biggest picture it may produce).
        pub fn create(w: u32, h: u32) -> Fbo {
            let (w, h) = (w.max(1), h.max(1));
            let mut f = Fbo { w, h, ..Default::default() };
            unsafe {
                glGenFramebuffers(1, &mut f.id);
                glBindFramebuffer(FRAMEBUFFER, f.id);
                glGenRenderbuffers(1, &mut f.color);
                glBindRenderbuffer(RENDERBUFFER, f.color);
                glRenderbufferStorage(RENDERBUFFER, RGBA8, w as i32, h as i32);
                glFramebufferRenderbuffer(FRAMEBUFFER, COLOR0, RENDERBUFFER, f.color);
                glGenRenderbuffers(1, &mut f.depth);
                glBindRenderbuffer(RENDERBUFFER, f.depth);
                glRenderbufferStorage(RENDERBUFFER, DEPTH24_STENCIL8, w as i32, h as i32);
                glFramebufferRenderbuffer(FRAMEBUFFER, DEPTH_STENCIL_ATT, RENDERBUFFER, f.depth);
                let st = glCheckFramebufferStatus(FRAMEBUFFER);
                if st != COMPLETE { eprintln!("framebuffer incomplete: {st:#x}"); }
                glBindRenderbuffer(RENDERBUFFER, 0);
                glBindFramebuffer(FRAMEBUFFER, 0);
            }
            f
        }
        pub fn destroy(&mut self) {
            unsafe {
                if self.id != 0 { glDeleteFramebuffers(1, &self.id); }
                let rbs = [self.color, self.depth];
                glDeleteRenderbuffers(2, rbs.as_ptr());
            }
            *self = Fbo::default();
        }
    }

    /// Copies the finished picture (w×h, lower-left corner of the framebuffer) into `out` as RGBA,
    /// top row first, fully opaque.
    pub fn read(id: u32, fw: u32, fh: u32, w: u32, h: u32, flip: bool, out: &mut [u8]) {
        let (w, h) = (w.min(fw), h.min(fh));
        unsafe {
            let mut prev = 0i32;
            glGetIntegerv(READ_FB_BINDING, &mut prev);
            glBindFramebuffer(READ_FRAMEBUFFER, id);
            glPixelStorei(PACK_ALIGNMENT, 1);
            glReadPixels(0, 0, w as i32, h as i32, RGBA, UNSIGNED_BYTE, out.as_mut_ptr() as *mut c_void);
            glBindFramebuffer(READ_FRAMEBUFFER, prev as u32);
        }
        super::finish_readback(out, w, h, flip);
    }
}

#[cfg(not(target_os = "macos"))]
mod gl {
    //! Not wired up yet on Windows / Linux: the core is told there is no GPU drawing.
    use std::ffi::{c_char, c_void};
    pub const AVAILABLE: bool = false;
    pub struct Ctx;
    impl Ctx { pub fn create(_core: bool) -> Result<Ctx, String> { Err("OpenGL пока только на Mac".into()) } }
    pub unsafe extern "C" fn proc_address(_n: *const c_char) -> *const c_void { std::ptr::null() }
    #[derive(Default)]
    pub struct Fbo { pub id: u32, pub w: u32, pub h: u32 }
    impl Fbo { pub fn create(w: u32, h: u32) -> Fbo { Fbo { id: 0, w, h } } pub fn destroy(&mut self) {} }
    pub fn read(_id: u32, _fw: u32, _fh: u32, w: u32, h: u32, flip: bool, out: &mut [u8]) { super::finish_readback(out, w, h, flip); }
}

/// After a GPU readback: rows come bottom-up (OpenGL's habit) → flip; alpha may be 0 → make opaque.
fn finish_readback(out: &mut [u8], w: u32, h: u32, flip: bool) {
    let row = w as usize * 4;
    if flip {
        for y in 0..h as usize / 2 {
            let (a, b) = out.split_at_mut((h as usize - 1 - y) * row);
            a[y * row..(y + 1) * row].swap_with_slice(&mut b[..row]);
        }
    }
    for px in out[..row * h as usize].chunks_exact_mut(4) { px[3] = 255; }
}
