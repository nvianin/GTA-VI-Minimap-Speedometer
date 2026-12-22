//! GTA VI 100% Native RetainedUI Minimap Speedometer (`gtavi_minimap_speedometer.dll`).
//!
//! Standalone ASI/DLL mod for GTA VI (`game_scarlett_master.exe` 1.0.2.1):
//! - Hooks `CMinimap::vt[+0xC8]` (`0x0619EC68` -> `0x00B83EC0`) and installs a
//!   ±2GB near-cave 5-byte `E8` patch at `0x00B8404A` (sole callsite of `0x00B84870`).
//! - Drives GTA VI's native bottom-left `GPS_DISTANCE`-styled `UIText` widget
//!   (`[CMinimap + 0x2D0]` = `TXT_Altimeter` inside `SP_Altimeter_Text`, `$font15`
//!   `robin_pro_regular`, `#F9F9F9` fill, `#111111` 12px stroke, `leftMargin=96`,
//!   `bottomMargin=96`, inheriting `UI_VISIBILITY_SLOT_RADAR`) in all non-aircraft
//!   vehicles, yielding seamlessly to Rockstar's native altimeter in aircraft.

#![allow(clippy::missing_safety_doc)]

mod telemetry;

use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const DLL_PROCESS_ATTACH: u32 = 1;
const DLL_PROCESS_DETACH: u32 = 0;

const TH32CS_SNAPMODULE: u32 = 0x0000_0008;
const INVALID_HANDLE_VALUE: usize = usize::MAX;
const RVA_MINIMAP_VT_TICK_SLOT: usize = 0x0619_EC68;
const RVA_MINIMAP_TICK_ORIG: usize = 0x00B8_3EC0;
const RVA_MINIMAP_VT_RECT_SLOT: usize = 0x0619_EF08;
const RVA_MINIMAP_CALC_RECT_ORIG: usize = 0x0183_3C20;

#[repr(C)]
struct ModuleEntry32W {
    dw_size: u32,
    th32_module_id: u32,
    th32_process_id: u32,
    glbl_cnt_usage: u32,
    proc_cnt_usage: u32,
    _pad0: u32,
    mod_base_addr: *mut u8,
    mod_base_size: u32,
    _pad1: u32,
    h_module: usize,
    sz_module: [u16; 256],
    sz_exe_path: [u16; 260],
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn DisableThreadLibraryCalls(hmodule: usize) -> i32;
    fn CreateThread(
        attrs: *mut c_void,
        stack_size: usize,
        start: unsafe extern "system" fn(*mut c_void) -> u32,
        param: *mut c_void,
        flags: u32,
        tid: *mut u32,
    ) -> usize;
    fn CloseHandle(handle: usize) -> i32;
    fn GetCurrentProcessId() -> u32;
    fn GetModuleFileNameW(hmodule: usize, buf: *mut u16, size: u32) -> u32;
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> usize;
    fn Module32FirstW(snapshot: usize, me: *mut ModuleEntry32W) -> i32;
    fn Module32NextW(snapshot: usize, me: *mut ModuleEntry32W) -> i32;
    fn Sleep(ms: u32);
}

static SELF_HMOD: AtomicUsize = AtomicUsize::new(0);
static WORKER_THREAD: AtomicUsize = AtomicUsize::new(0);
static SHUTDOWN: AtomicBool = AtomicBool::new(false);
static WORKER_DONE: AtomicBool = AtomicBool::new(false);
static LOG_FILE: Mutex<Option<File>> = Mutex::new(None);

#[inline]
pub(crate) fn is_shutting_down() -> bool {
    SHUTDOWN.load(Ordering::Acquire)
}

fn init_log_file() {
    let hmod = SELF_HMOD.load(Ordering::Acquire);
    let mut buf = [0u16; 520];
    let len = unsafe { GetModuleFileNameW(hmod, buf.as_mut_ptr(), buf.len() as u32) };
    let mut path = if len > 0 && (len as usize) < buf.len() {
        let s = String::from_utf16_lossy(&buf[..len as usize]);
        PathBuf::from(s).with_file_name("gtavi_speedometer.log")
    } else {
        PathBuf::from("gtavi_speedometer.log")
    };
    if path.as_os_str().is_empty() {
        path = PathBuf::from("gtavi_speedometer.log");
    }
    if let Ok(mut guard) = LOG_FILE.lock() {
        if guard.is_none() {
            if let Ok(f) = OpenOptions::new().create(true).write(true).truncate(true).open(path) {
                *guard = Some(f);
            }
        }
    }
}

pub(crate) fn log_line(msg: &str) {
    if let Ok(mut guard) = LOG_FILE.lock() {
        if let Some(f) = guard.as_mut() {
            let _ = writeln!(f, "{msg}");
        }
    }
}

fn verify_gtavi_module(base: usize, size: usize) -> bool {
    if base < 0x10000 || size < 0x0700_0000 {
        return false;
    }
    let mut rc = telemetry::RegionCache::<4>::new();
    if !rc.is_readable(base, 0x1000) {
        return false;
    }
    let mz = unsafe { std::ptr::read_unaligned(base as *const u16) };
    if mz != 0x5A4D {
        return false;
    }
    let rect_slot = base + RVA_MINIMAP_VT_RECT_SLOT;
    let tick_slot = base + RVA_MINIMAP_VT_TICK_SLOT;
    if !rc.is_readable(rect_slot, 8) || !rc.is_readable(tick_slot, 8) {
        return false;
    }
    let rect_val = unsafe { *(rect_slot as *const usize) };
    let tick_val = unsafe { *(tick_slot as *const usize) };
    let rect_ok = rect_val == base + RVA_MINIMAP_CALC_RECT_ORIG
        || (rect_val >= base && rect_val < base.saturating_add(size) && rc.is_readable(rect_val, 16));
    let tick_ok = tick_val == base + RVA_MINIMAP_TICK_ORIG
        || (tick_val >= base && tick_val < base.saturating_add(size) && rc.is_readable(tick_val, 16));
    rect_ok && tick_ok && telemetry::verify_e8_site(base)
}

fn find_game_image_base() -> (usize, usize) {
    let pid = unsafe { GetCurrentProcessId() };
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPMODULE, pid) };
    if snap == 0 || snap == INVALID_HANDLE_VALUE {
        return (0, 0);
    }
    let mut me: ModuleEntry32W = unsafe { std::mem::zeroed() };
    me.dw_size = std::mem::size_of::<ModuleEntry32W>() as u32;

    let mut found = (0usize, 0usize);
    if unsafe { Module32FirstW(snap, &mut me) } != 0 {
        loop {
            let base = me.mod_base_addr as usize;
            let size = me.mod_base_size as usize;
            let name_len = me
                .sz_module
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(me.sz_module.len());
            let name = String::from_utf16_lossy(&me.sz_module[..name_len]);
            let name_match = name.starts_with("larp-image-")
                || name.eq_ignore_ascii_case("game_scarlett_master.exe")
                || name.to_ascii_lowercase().contains("gta");
            if (name_match || size >= 0x0800_0000) && verify_gtavi_module(base, size) {
                found = (base, size);
                log_line(&format!(
                    "[SPEEDO] Bound GTA VI module '{name}' @ {base:#x} (size={size:#x})"
                ));
                break;
            }
            if unsafe { Module32NextW(snap, &mut me) } == 0 {
                break;
            }
        }
    }
    unsafe { CloseHandle(snap) };
    found
}

unsafe extern "system" fn worker_main(_param: *mut c_void) -> u32 {
    init_log_file();
    log_line("[SPEEDO] Standalone 100% Native RetainedUI speedometer v1.0.3 initializing...");

    let mut base = 0usize;
    let mut img_size = 0usize;
    for _ in 0..300 {
        if SHUTDOWN.load(Ordering::Acquire) {
            WORKER_DONE.store(true, Ordering::Release);
            return 0;
        }
        let (b, sz) = find_game_image_base();
        if b != 0 {
            base = b;
            img_size = sz;
            break;
        }
        unsafe { Sleep(100) };
    }

    if base == 0 {
        log_line("[SPEEDO] Timed out waiting for GTA VI module image");
        WORKER_DONE.store(true, Ordering::Release);
        return 0;
    }

    telemetry::set_game_image_size(img_size);
    let n_nat = telemetry::init_natives(base);
    log_line(&format!("[SPEEDO] Resolved {n_nat} native handlers via .pdata"));
    if telemetry::install_probe_handler() {
        log_line("[SPEEDO] Fault-safe probe active: no VirtualQuery during gameplay");
    } else {
        log_line("[SPEEDO] Probe handler unavailable; falling back to background region snapshot");
    }
    telemetry::install_hooks(base);

    let _ = telemetry::take_perf_snapshot();
    let mut ticks = 0u32;
    let mut perf_logged = false;
    while !SHUTDOWN.load(Ordering::Acquire) {
        unsafe { Sleep(25) };
        ticks += 1;
        // Background region validation: new addresses every 25 ms, full re-check every 500 ms.
        if !telemetry::probe_active() {
            telemetry::refresh_regions(ticks % 20 == 0);
        }
        if !perf_logged && ticks >= 400 {
            ticks = 0;
            let (frames, avg_us, vq) = telemetry::take_perf_snapshot();
            if frames > 0 {
                log_line(&format!(
                    "[PERF] initial 10s: {frames} minimap ticks, mod cost {avg_us:.1} us/tick, {vq} VirtualQuery calls, {} probe faults, {} snapshot misses",
                    telemetry::take_probe_faults(),
                    telemetry::take_snapshot_misses()
                ));
                let _ = telemetry::take_prof_lines();
                perf_logged = true;
            }
        }
    }

    telemetry::restore_hooks(true);
    telemetry::remove_probe_handler();
    log_line("[SPEEDO] Shutdown complete");
    WORKER_DONE.store(true, Ordering::Release);
    0
}

#[unsafe(no_mangle)]
pub extern "system" fn DllMain(
    hinst_dll: usize,
    fdw_reason: u32,
    lp_reserved: *mut c_void,
) -> i32 {
    match fdw_reason {
        DLL_PROCESS_ATTACH => {
            SELF_HMOD.store(hinst_dll, Ordering::Release);
            SHUTDOWN.store(false, Ordering::Release);
            WORKER_DONE.store(false, Ordering::Release);
            unsafe { DisableThreadLibraryCalls(hinst_dll) };
            let th = unsafe {
                CreateThread(
                    std::ptr::null_mut(),
                    0,
                    worker_main,
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                )
            };
            if th != 0 {
                WORKER_THREAD.store(th, Ordering::Release);
            } else {
                WORKER_DONE.store(true, Ordering::Release);
            }
            1
        }
        DLL_PROCESS_DETACH => {
            SHUTDOWN.store(true, Ordering::Release);
            let th = WORKER_THREAD.swap(0, Ordering::AcqRel);
            if lp_reserved.is_null() {
                for _ in 0..100 {
                    if WORKER_DONE.load(Ordering::Acquire) {
                        break;
                    }
                    unsafe { Sleep(5) };
                }
            } else {
                // Process exit: avoid VirtualProtect under Loader Lock; atomically disarm near-cave only.
                telemetry::disarm_cave_on_exit();
            }
            if th != 0 {
                unsafe { CloseHandle(th) };
            }
            1
        }
        _ => 1,
    }
}
