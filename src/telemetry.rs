//! Game telemetry, `.pdata` native resolver, and 100% Native RetainedUI
//! `[CMinimap + 0x2D0]` (`TXT_Altimeter`) driver for GTA VI (`game_scarlett_master.exe` 1.0.2.1).
//!
//! Zero Win32 overlay windows, zero GDI/DirectWrite, zero `Segoe UI`.

use std::cell::UnsafeCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering};

// =========================================================================
// 1. VERIFIED GTA VI 1.0.2.1 RVAs, OFFSETS & NATIVE HASHES
// =========================================================================

const DEFAULT_GAME_IMAGE_SPAN: usize = 0x0B06_D000;
static GAME_IMAGE_SIZE: AtomicUsize = AtomicUsize::new(DEFAULT_GAME_IMAGE_SPAN);

pub(crate) fn set_game_image_size(size: usize) {
    if size >= 0x0700_0000 {
        GAME_IMAGE_SIZE.store(size, Ordering::Release);
    }
}

#[inline]
fn game_image_span() -> usize {
    GAME_IMAGE_SIZE.load(Ordering::Relaxed)
}

const RVA_MINIMAP_VT_TICK_SLOT: usize = 0x0619_EC68; // CMinimap::vt[+0xC8] (.rdata)
const RVA_MINIMAP_TICK_ORIG: usize = 0x00B8_3EC0;

const RVA_MINIMAP_E8_UPDATE_ALT: usize = 0x00B8_404A; // `e8 21 08 00 00` -> 0x00B84870
const ORIG_E8_BYTES: [u8; 5] = [0xE8, 0x21, 0x08, 0x00, 0x00];
const RVA_MINIMAP_UPDATE_ALT_ORIG: usize = 0x00B8_4870;

const RVA_SET_VP_ALTIMETER_HIDDEN: usize = 0x00B8_4C20;
const RVA_SET_DM_SHOW_ALTIMETER: usize = 0x00B8_4C10;
const RVA_SET_WIDGET_TEXT: usize = 0x00B8_4D20;
const RVA_SET_WIDGET_VISIBLE: usize = 0x00B8_44A0;

const OFF_CMINIMAP_VIEWPORT: usize = 0x01C0;
const OFF_CMINIMAP_TXT_ALT: usize = 0x02D0;
const OFF_CMINIMAP_ALT_ENABLED: usize = 0x02F8;
const OFF_CMINIMAP_SHOW_ALT_DM: usize = 0x02FA;
const OFF_CMINIMAP_ALT_DIRTY: usize = 0x02FE;
const OFF_VP_ALT_HIDDEN: usize = 0x19AB0;

const OFF_VEH_TYPE: usize = 0x00FA;
const OFF_WIDGET_PARENT: usize = 0x0070;
const OFF_WIDGET_NAME_HASH: usize = 0x0134;
const OFF_WIDGET_153: usize = 0x0153;
const OFF_WIDGET_VISIBLE: usize = 0x0154;
const OFF_SP_CHILDREN_COUNT: usize = 0x016C;
const OFF_SP_CHILDREN_ARR: usize = 0x0170;

const JOAAT_PAN_ARROW: u32 = 0x20D9_E1F5;       // joaat("pan_arrow")
const JOAAT_PAN_ARROW_MIXED: u32 = 0xD125_8796; // joaat("PAN_Arrow")

const RVA_MEASUREMENT_SYSTEM: usize = 0x08FD_C7F4; // 1 = Metric (km/h), 2 = Imperial (mph)

const RVA_LOCAL_PLAYER_PED_PTR: usize = 0x0AB5_6E38;
const RVA_G_PLAYER_VEHICLE: usize = 0x0AB7_60C8;
const RVA_GET_PED_VEHICLE_COMP: usize = 0x04DD_7540;
const RVA_GET_HELD_OBJECT: usize = 0x04E5_8940;
const RVA_ENTITY_TO_GUID: usize = 0x002A_6520;
const RVA_PED_POOL: usize = 0x0ABB_6918;

const RVA_GAME_TIME_MS: usize = 0x0ABB_EF40;
const RVA_PAUSE_STATE_A: usize = 0x078A_EF10;
const RVA_PAUSE_STATE_B: usize = 0x074F_8AC8;
const RVA_BIGMAP_STATE: usize = 0x074F_8A98;
const RVA_IS_HUD_HIDDEN: usize = 0x09DF_77C0;
const RVA_HUD_SUPPRESS_A: usize = 0x0ABB_E2E0;
const RVA_HUD_SUPPRESS_B: usize = 0x0ABB_E2E1;

const RVA_UI_HUD_MGR: usize = 0x0999_ABD8;
const RVA_HUD_STD_STATE_VFN: usize = 0x04DF_8430;
const HUD_SHOP_MENU: u32 = 0x4CE0_2008;

const NATIVE_IS_ENTITY_DEAD: u64 = 0x18AF_B445_82A4_E077;
const NATIVE_IS_GAMEPLAY_CAM_RENDERING: u64 = 0xB7CB_1BED_799F_158E;
const NATIVE_IS_SCREEN_FADED_OUT: u64 = 0x20D0_07B8_0AB8_D37F;
const NATIVE_IS_SCREEN_FADING_IN: u64 = 0x005D_10DB_F313_339C;
const NATIVE_IS_SCREEN_FADING_OUT: u64 = 0x1847_72FF_FD0C_6410;
const NATIVE_IS_PLAYER_SWITCH_IN_PROGRESS: u64 = 0xAD68_86E2_12DF_34E0;
const NATIVE_GET_IS_LOADING_SCREEN_ACTIVE: u64 = 0x6F9A_64F3_8E2B_40A7;
const NATIVE_IS_RADAR_HIDDEN: u64 = 0xFC1A_C7DA_6AC6_BC36;
const NATIVE_SHOULD_USE_METRIC: u64 = 0x45AD_EEF5_A743_238A;

const REST_DEADZONE_MPS: f32 = 0.14;
const MPS_TO_KMH: f32 = 3.6;
const MPS_TO_MPH: f32 = 2.236_936_3;

// Near-cave layout:
//   0x00..0x14: mov rax, [rip+0x39]; test rax, rax; je +2; jmp rax; jmp [rip+0x34]
//   0x40: callback AtomicUsize (hk_update_altimeter or 0)
//   0x48: orig target (base + RVA_MINIMAP_UPDATE_ALT_ORIG)
//   0x50: magic (CAVE_MAGIC)
const CAVE_MAGIC: u64 = 0x5350_444F_4341_5631; // "SPDOCAV1"
const OFF_CAVE_CB: usize = 0x40;
const OFF_CAVE_ORIG: usize = 0x48;
const OFF_CAVE_MAGIC: usize = 0x50;

const MEM_COMMIT: u32 = 0x1000;
const MEM_COMMIT_RESERVE: u32 = 0x3000;
const MEM_RELEASE: u32 = 0x8000;
const PAGE_NOACCESS: u32 = 0x01;
const PAGE_READWRITE: u32 = 0x04;
const PAGE_EXECUTE_READWRITE: u32 = 0x40;
const PAGE_GUARD: u32 = 0x100;

// =========================================================================
// 2. KERNEL32 FFI
// =========================================================================

#[repr(C)]
struct MemoryBasicInformation {
    base_address: *mut c_void,
    allocation_base: *mut c_void,
    allocation_protect: u32,
    partition_id: u16,
    _pad0: u16,
    region_size: usize,
    state: u32,
    protect: u32,
    type_: u32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn VirtualQuery(
        lp_address: *const c_void,
        lp_buffer: *mut MemoryBasicInformation,
        dw_length: usize,
    ) -> usize;
    fn VirtualAlloc(
        addr: *mut c_void,
        size: usize,
        alloc_type: u32,
        protect: u32,
    ) -> *mut c_void;
    fn VirtualFree(addr: *mut c_void, size: usize, free_type: u32) -> i32;
    fn VirtualProtect(
        lp_address: *mut c_void,
        dw_size: usize,
        fl_new_protect: u32,
        lpfl_old_protect: *mut u32,
    ) -> i32;
    fn GetCurrentProcess() -> *mut c_void;
    fn FlushInstructionCache(proc: *mut c_void, base: *const c_void, size: usize) -> i32;
    fn GetTickCount64() -> u64;
    fn Sleep(ms: u32);
    fn QueryPerformanceCounter(lp: *mut i64) -> i32;
    fn QueryPerformanceFrequency(lp: *mut i64) -> i32;
    fn AddVectoredExceptionHandler(first: u32, handler: VehHandler) -> *mut c_void;
    fn RemoveVectoredExceptionHandler(handle: *mut c_void) -> u32;
}

// =========================================================================
// 3. SAFE MEMORY REGION CACHE (ZERO `thread_local!`, ZERO PER-FRAME SYSCALLS)
// =========================================================================

// PERF FIX: the original created a fresh cache on every hook call, so every
// readability check became a `VirtualQuery` syscall (~30-40 per frame on the
// game thread). `VirtualQuery` takes the process address-space lock and is
// especially slow under Wine/Proton. The hot paths now share ONE cache that
// persists across frames, caches unreadable windows too, and is flushed every
// `HOT_CACHE_TTL_MS` so freed memory is still noticed quickly.

pub(crate) struct RegionCache<const N: usize> {
    slots: [(usize, usize, bool); N],
    len: usize,
    next: usize,
    stamp_ms: u64,
    /// true: calls VirtualQuery directly (init only). false: game-thread mode,
    /// answers come only from the background-maintained region snapshot.
    live: bool,
}

static VQ_CALLS: AtomicU64 = AtomicU64::new(0);

impl<const N: usize> RegionCache<N> {
    #[inline]
    pub(crate) const fn new() -> Self {
        Self {
            slots: [(0, 0, false); N],
            len: 0,
            next: 0,
            stamp_ms: 0,
            live: true,
        }
    }

    #[inline]
    const fn new_snapshot() -> Self {
        let mut c = Self::new();
        c.live = false;
        c
    }

    #[inline]
    fn lookup(&self, addr: usize) -> Option<(usize, usize, bool)> {
        if self.live { query_region(addr) } else { snapshot_region(addr) }
    }

    #[inline]
    fn clear(&mut self) {
        self.len = 0;
        self.next = 0;
    }

    #[inline]
    fn push(&mut self, b: usize, e: usize, ok: bool) {
        if self.len < N {
            self.slots[self.len] = (b, e, ok);
            self.len += 1;
        } else {
            self.slots[self.next] = (b, e, ok);
            self.next = (self.next + 1) % N;
        }
    }

    #[inline]
    pub(crate) fn is_readable(&mut self, addr: usize, size: usize) -> bool {
        if addr < 0x10000 || addr > 0x7FFF_FFFF_FFFF || size == 0 {
            return false;
        }
        let Some(req_end) = addr.checked_add(size) else {
            return false;
        };
        if !self.live && PROBE_OK.load(Ordering::Relaxed) {
            // Recently-faulted pages are remembered (until the 250 ms flush) so a
            // persistently bad pointer doesn't take an exception every frame.
            for &(b, e, ok) in &self.slots[..self.len] {
                if !ok && addr >= b && addr < e {
                    return false;
                }
            }
            if probe_range(addr, req_end) {
                return true;
            }
            let pg = addr & !0xFFF;
            self.push(pg, pg + 0x1000, false);
            return false;
        }
        for &(b, e, ok) in &self.slots[..self.len] {
            if addr >= b && addr < e {
                if !ok {
                    return false;
                }
                if req_end <= e {
                    return true;
                }
            }
        }
        let Some((b, e, readable)) = self.lookup(addr) else {
            return false;
        };
        let cb = b.max(addr & !0xFFFF);
        if !readable {
            let ce = e.min(cb.saturating_add(0x10000)).max(addr + 1);
            self.push(cb, ce, false);
            return false;
        }
        if req_end <= e {
            let ce = e.min(cb.saturating_add(0x10000).max(req_end));
            self.push(cb, ce, true);
            return true;
        }
        // Multi-region span (e.g. `.text` split by another mod's VirtualProtect page): walk adjacent regions
        let mut cur = e;
        while cur < req_end {
            let Some((_, next_e, ok)) = self.lookup(cur) else {
                return false;
            };
            if !ok || next_e <= cur {
                return false;
            }
            cur = next_e;
        }
        true
    }
}

const HOT_N: usize = 64;
const HOT_CACHE_TTL_MS: u64 = 250;
type HotCache = RegionCache<HOT_N>;

struct SharedHotCache {
    lock: AtomicBool,
    cache: UnsafeCell<HotCache>,
}
unsafe impl Sync for SharedHotCache {}

static HOT_CACHE: SharedHotCache = SharedHotCache {
    lock: AtomicBool::new(false),
    cache: UnsafeCell::new(HotCache::new_snapshot()),
};

/// Runs `f` with the shared persistent cache. If another thread (or a nested
/// call) holds it, falls back to a throwaway local cache, which is always safe.
#[inline]
fn with_hot_cache<R>(f: impl FnOnce(&mut HotCache) -> R) -> R {
    if HOT_CACHE
        .lock
        .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_ok()
    {
        let c = unsafe { &mut *HOT_CACHE.cache.get() };
        let now = unsafe { GetTickCount64() };
        if now.wrapping_sub(c.stamp_ms) >= HOT_CACHE_TTL_MS {
            c.clear();
            c.stamp_ms = now;
        }
        let r = f(c);
        HOT_CACHE.lock.store(false, Ordering::Release);
        r
    } else {
        let mut local = HotCache::new_snapshot();
        f(&mut local)
    }
}



// ---- PERF FIX v3: fault-safe probing, zero VirtualQuery during gameplay ----
// VirtualQuery takes Wine's process-wide memory lock (~2 ms per call under
// Proton), which stalls game threads even when called from our own thread.
// Instead, readability is tested by touching one byte per page with a single
// instruction; a vectored exception handler that only reacts to faults at that
// exact instruction turns an access violation into "not readable".

type VehHandler = unsafe extern "system" fn(*mut ExceptionPointers) -> i32;

#[repr(C)]
struct ExceptionPointers {
    record: *mut u32,     // EXCEPTION_RECORD*, ExceptionCode at +0
    context: *mut u8,     // CONTEXT*
}

const CTX_RIP: usize = 0xF8;
const EXC_ACCESS_VIOLATION: u32 = 0xC000_0005;
const EXC_GUARD_PAGE: u32 = 0x8000_0001;
const EXC_IN_PAGE_ERROR: u32 = 0xC000_0006;

std::arch::global_asm!(
    ".section .text",
    ".p2align 4",
    ".globl spd_probe_byte",
    ".globl spd_probe_insn",
    ".globl spd_probe_fail",
    "spd_probe_byte:",
    "    xor eax, eax",
    "spd_probe_insn:",
    "    movzx edx, byte ptr [rcx]",
    "    mov eax, 1",
    "spd_probe_fail:",
    "    ret",
);

unsafe extern "C" {
    fn spd_probe_byte(addr: usize) -> u32;
    static spd_probe_insn: u8;
    static spd_probe_fail: u8;
}

static PROBE_OK: AtomicBool = AtomicBool::new(false);
static VEH_HANDLE: AtomicUsize = AtomicUsize::new(0);
static PROBE_FAULTS: AtomicU64 = AtomicU64::new(0);

unsafe extern "system" fn spd_veh(ep: *mut ExceptionPointers) -> i32 {
    unsafe {
        if ep.is_null() || (*ep).record.is_null() || (*ep).context.is_null() {
            return 0;
        }
        let code = *(*ep).record;
        if code != EXC_ACCESS_VIOLATION && code != EXC_GUARD_PAGE && code != EXC_IN_PAGE_ERROR {
            return 0;
        }
        let rip = (*ep).context.add(CTX_RIP) as *mut u64;
        if *rip as usize != (&raw const spd_probe_insn) as usize {
            return 0; // not ours: let the game / other handlers deal with it
        }
        *rip = (&raw const spd_probe_fail) as usize as u64; // eax is already 0
        PROBE_FAULTS.fetch_add(1, Ordering::Relaxed);
        -1 // EXCEPTION_CONTINUE_EXECUTION
    }
}

pub fn install_probe_handler() -> bool {
    if PROBE_OK.load(Ordering::Acquire) {
        return true;
    }
    let h = unsafe { AddVectoredExceptionHandler(1, spd_veh) };
    if h.is_null() {
        return false;
    }
    VEH_HANDLE.store(h as usize, Ordering::Release);
    // Self-test: a known-unmapped address must report 0, a known-good one 1.
    let good = 0u64;
    let ok_good = unsafe { spd_probe_byte(&good as *const u64 as usize) } == 1;
    let ok_bad = unsafe { spd_probe_byte(0x1000) } == 0;
    if ok_good && ok_bad {
        PROBE_OK.store(true, Ordering::Release);
        true
    } else {
        unsafe { RemoveVectoredExceptionHandler(h) };
        VEH_HANDLE.store(0, Ordering::Release);
        false
    }
}

pub fn remove_probe_handler() {
    PROBE_OK.store(false, Ordering::Release);
    let h = VEH_HANDLE.swap(0, Ordering::AcqRel);
    if h != 0 {
        unsafe { RemoveVectoredExceptionHandler(h as *mut c_void) };
    }
}

pub fn probe_active() -> bool {
    PROBE_OK.load(Ordering::Acquire)
}

pub fn take_probe_faults() -> u64 {
    PROBE_FAULTS.swap(0, Ordering::Relaxed)
}

/// Touches the first byte and every page boundary in [addr, req_end).
#[inline]
fn probe_range(addr: usize, req_end: usize) -> bool {
    if unsafe { spd_probe_byte(addr) } == 0 {
        return false;
    }
    let mut p = (addr & !0xFFF) + 0x1000;
    while p < req_end {
        if unsafe { spd_probe_byte(p) } == 0 {
            return false;
        }
        p += 0x1000;
    }
    true
}

// ---- PERF FIX v2 (fallback only if the probe handler can't be installed): VirtualQuery never runs on the game thread ----
// Under Proton each VirtualQuery measured ~2 ms (and growing) on the game
// thread. The game thread now only looks addresses up in a snapshot of memory
// regions. Unknown addresses are reported unreadable for that frame and queued;
// the mod's worker thread queries them (and re-validates every known region
// twice a second) without blocking the game.

const SNAP_N: usize = 128;
const PENDING_N: usize = 64;
const SNAP_EVICT_MS: u64 = 5000;

#[derive(Clone, Copy)]
struct SnapEntry {
    b: usize,
    e: usize,
    ok: bool,
    probe: usize,
    last_used: u64,
}
const EMPTY_ENTRY: SnapEntry = SnapEntry { b: 0, e: 0, ok: false, probe: 0, last_used: 0 };

struct Snap {
    entries: [SnapEntry; SNAP_N],
    len: usize,
    pending: [usize; PENDING_N],
    pending_len: usize,
}

struct SharedSnap {
    lock: AtomicBool,
    s: UnsafeCell<Snap>,
}
unsafe impl Sync for SharedSnap {}

static SNAP: SharedSnap = SharedSnap {
    lock: AtomicBool::new(false),
    s: UnsafeCell::new(Snap {
        entries: [EMPTY_ENTRY; SNAP_N],
        len: 0,
        pending: [0; PENDING_N],
        pending_len: 0,
    }),
};
static SNAP_MISSES: AtomicU64 = AtomicU64::new(0);

#[inline]
fn snap_try_lock(max_spins: u32) -> bool {
    for _ in 0..max_spins {
        if SNAP
            .lock
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_ok()
        {
            return true;
        }
        std::hint::spin_loop();
    }
    false
}

#[inline]
fn snap_unlock() {
    SNAP.lock.store(false, Ordering::Release);
}

fn snapshot_region(addr: usize) -> Option<(usize, usize, bool)> {
    if !snap_try_lock(20_000) {
        return None;
    }
    let s = unsafe { &mut *SNAP.s.get() };
    let now = unsafe { GetTickCount64() };
    for en in &mut s.entries[..s.len] {
        if addr >= en.b && addr < en.e {
            en.last_used = now;
            let r = Some((en.b, en.e, en.ok));
            snap_unlock();
            return r;
        }
    }
    let page = addr & !0xFFF;
    if s.pending_len < PENDING_N && !s.pending[..s.pending_len].contains(&page) {
        s.pending[s.pending_len] = page;
        s.pending_len += 1;
    }
    snap_unlock();
    SNAP_MISSES.fetch_add(1, Ordering::Relaxed);
    None
}

/// Worker thread only. `full` = also re-validate every known region.
pub fn refresh_regions(full: bool) {
    let mut probes: Vec<(usize, u64)> = Vec::new();
    let now = unsafe { GetTickCount64() };
    if !snap_try_lock(u32::MAX) {
        return;
    }
    {
        let s = unsafe { &mut *SNAP.s.get() };
        for &p in &s.pending[..s.pending_len] {
            probes.push((p, now));
        }
        s.pending_len = 0;
        if full {
            for en in &s.entries[..s.len] {
                if now.wrapping_sub(en.last_used) < SNAP_EVICT_MS {
                    probes.push((en.probe, en.last_used));
                }
            }
        }
    }
    snap_unlock();
    if probes.is_empty() && !full {
        return;
    }

    // Slow part, off the game thread, no lock held.
    let mut results: Vec<SnapEntry> = Vec::with_capacity(probes.len());
    for &(probe, last_used) in &probes {
        if let Some((b, e, ok)) = query_region(probe) {
            if results.iter().any(|r| probe >= r.b && probe < r.e) {
                continue;
            }
            results.push(SnapEntry { b, e, ok, probe, last_used });
        }
    }

    if !snap_try_lock(u32::MAX) {
        return;
    }
    {
        let s = unsafe { &mut *SNAP.s.get() };
        if full {
            s.len = 0;
        }
        for r in results {
            if s.entries[..s.len].iter().any(|en| r.probe >= en.b && r.probe < en.e) {
                continue;
            }
            if s.len < SNAP_N {
                s.entries[s.len] = r;
                s.len += 1;
            } else {
                // replace least recently used
                let mut lru = 0usize;
                for i in 1..s.len {
                    if s.entries[i].last_used < s.entries[lru].last_used {
                        lru = i;
                    }
                }
                s.entries[lru] = r;
            }
        }
    }
    snap_unlock();
}

pub fn take_snapshot_misses() -> u64 {
    SNAP_MISSES.swap(0, Ordering::Relaxed)
}

/// Returns (region_base, region_end, readable). `None` only if `VirtualQuery` fails.
fn query_region(addr: usize) -> Option<(usize, usize, bool)> {
    if addr < 0x10000 || addr > 0x7FFF_FFFF_FFFF {
        return None;
    }
    VQ_CALLS.fetch_add(1, Ordering::Relaxed);
    let mut mbi = std::mem::MaybeUninit::<MemoryBasicInformation>::zeroed();
    let got = unsafe {
        VirtualQuery(
            addr as *const c_void,
            mbi.as_mut_ptr(),
            std::mem::size_of::<MemoryBasicInformation>(),
        )
    };
    if got == 0 {
        return None;
    }
    let mbi = unsafe { mbi.assume_init() };
    const READABLE_MASK: u32 = 0x02 | 0x04 | 0x08 | 0x20 | 0x40 | 0x80;
    let base = mbi.base_address as usize;
    let end = base.saturating_add(mbi.region_size);
    if end <= addr {
        return None;
    }
    let readable = mbi.state == MEM_COMMIT
        && (mbi.protect & (PAGE_NOACCESS | PAGE_GUARD)) == 0
        && (mbi.protect & READABLE_MASK) != 0;
    Some((base, end, readable))
}

// ---- lightweight self-profiling (logged by the worker thread every 10 s) ----

static QPC_FREQ: AtomicU64 = AtomicU64::new(0);
static PERF_FRAMES: AtomicU64 = AtomicU64::new(0);
static PERF_QPC_SUM: AtomicU64 = AtomicU64::new(0);
static PERF_EXCL_QPC: AtomicU64 = AtomicU64::new(0);

#[inline]
fn qpc_now() -> u64 {
    let mut v = 0i64;
    unsafe { QueryPerformanceCounter(&mut v) };
    v as u64
}

#[inline]
fn qpc_freq() -> u64 {
    let f = QPC_FREQ.load(Ordering::Relaxed);
    if f != 0 {
        return f;
    }
    let mut v = 0i64;
    unsafe { QueryPerformanceFrequency(&mut v) };
    let f = (v as u64).max(1);
    QPC_FREQ.store(f, Ordering::Relaxed);
    f
}

/// (frames, avg microseconds of mod work per frame, VirtualQuery calls) since last call.
pub fn take_perf_snapshot() -> (u64, f64, u64) {
    let frames = PERF_FRAMES.swap(0, Ordering::Relaxed);
    let sum = PERF_QPC_SUM.swap(0, Ordering::Relaxed);
    let vq = VQ_CALLS.swap(0, Ordering::Relaxed);
    let avg_us = if frames == 0 {
        0.0
    } else {
        (sum as f64) * 1_000_000.0 / (qpc_freq() as f64) / (frames as f64)
    };
    (frames, avg_us, vq)
}

#[inline]
fn is_canon_ptr(p: usize) -> bool {
    p >= 0x10000 && p <= 0x7FFF_FFFF_FFFF
}

#[inline]
fn is_valid_heap_ptr(ptr: usize, base: usize) -> bool {
    is_canon_ptr(ptr) && (ptr < base || ptr >= base.saturating_add(game_image_span()))
}

#[inline]
fn is_valid_image_vtbl(vtbl: usize, base: usize) -> bool {
    vtbl >= base && vtbl < base.saturating_add(game_image_span()) && (vtbl & 7) == 0
}


// ---- DIAGNOSTIC: per-section timing (sum/count/max), logged every 10 s ----
pub const PROF_NAMES: [&str; 19] = [
    "pause/bigmap/hud/shop checks", "find_active_player_vehicle", "entity_to_guid(ped)",
    "native IS_ENTITY_DEAD", "native IS_GAMEPLAY_CAM_RENDERING", "natives transition x5",
    "native IS_RADAR_HIDDEN", "read_vehicle_speed", "game fn get_ped_vehicle_comp",
    "game fn get_held_object", "resolve_pan_arrow", "game fn set_vp_altimeter_hidden(active)",
    "arrow 153=0 + game fn set_visible(arrow,0)", "game fn set_widget_text", "game fn set_dm_show_altimeter(1)",
    "game orig UpdateAltimeter", "game orig CMinimap tick (incl. nested)", "TOTAL tick_on_game_thread",
    "TOTAL update_altimeter body",
];
static PROF_SUM: [AtomicU64; 19] = [const { AtomicU64::new(0) }; 19];
static PROF_CNT: [AtomicU64; 19] = [const { AtomicU64::new(0) }; 19];
static PROF_MAX: [AtomicU64; 19] = [const { AtomicU64::new(0) }; 19];

#[inline]
fn prof_add(i: usize, dt: u64) {
    PROF_SUM[i].fetch_add(dt, Ordering::Relaxed);
    PROF_CNT[i].fetch_add(1, Ordering::Relaxed);
    PROF_MAX[i].fetch_max(dt, Ordering::Relaxed);
}

macro_rules! prof {
    ($i:expr, $e:expr) => {{
        let __t = qpc_now();
        let __r = $e;
        prof_add($i, qpc_now().wrapping_sub(__t));
        __r
    }};
}

/// Lines of (name, calls, avg_us, max_us) since last call.
pub fn take_prof_lines() -> Vec<String> {
    let f = qpc_freq() as f64 / 1_000_000.0;
    let mut out = Vec::new();
    for i in 0..PROF_NAMES.len() {
        let c = PROF_CNT[i].swap(0, Ordering::Relaxed);
        let sm = PROF_SUM[i].swap(0, Ordering::Relaxed);
        let mx = PROF_MAX[i].swap(0, Ordering::Relaxed);
        if c > 0 {
            out.push(format!(
                "    {:<44} calls={:<6} avg={:>9.1}us max={:>9.1}us",
                PROF_NAMES[i], c, sm as f64 / f / c as f64, mx as f64 / f
            ));
        }
    }
    out
}

// =========================================================================
// 4. MINIMAL `.pdata` NATIVE RESOLVER
// =========================================================================

#[repr(C)]
struct NativeContext {
    args: *const u64,
    ret: *mut u64,
    argc: i32,
    retc: i32,
}

type NativeHandler = unsafe extern "C" fn(*mut NativeContext);

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ScriptEntity {
    a: u64,
    b: u64,
}

impl ScriptEntity {
    #[inline]
    fn valid(self) -> bool {
        self.a != 0 || self.b != 0
    }
}

static NATIVE_MAP: OnceLock<HashMap<u64, usize>> = OnceLock::new();

pub fn init_natives(base: usize) -> usize {
    let map = NATIVE_MAP.get_or_init(|| scan_natives_pdata(base));
    for (i, id) in HOT_NATIVES.iter().enumerate() {
        HOT_NATIVE_PTRS[i].store(map.get(id).copied().unwrap_or(0), Ordering::Relaxed);
    }
    map.len()
}

fn scan_natives_pdata(base: usize) -> HashMap<u64, usize> {
    let mut out = HashMap::with_capacity(8192);
    let mut rc = RegionCache::<8>::new();
    if base < 0x10000 || !rc.is_readable(base, 0x1000) {
        return out;
    }
    unsafe {
        if std::ptr::read_unaligned(base as *const u16) != 0x5A4D {
            return out;
        }
        let e_lfanew = std::ptr::read_unaligned((base + 0x3C) as *const u32) as usize;
        let Some(nt) = base.checked_add(e_lfanew) else {
            return out;
        };
        if e_lfanew > 0x4000 || !rc.is_readable(nt, 0x120) {
            return out;
        }
        if std::ptr::read_unaligned(nt as *const u32) != 0x0000_4550 {
            return out;
        }
        let num_sec = std::ptr::read_unaligned((nt + 0x06) as *const u16) as usize;
        let opt_size = std::ptr::read_unaligned((nt + 0x14) as *const u16) as usize;
        if opt_size < 0x90 {
            return out;
        }
        let pd_rva = std::ptr::read_unaligned((nt + 0x18 + 0x70 + 3 * 8) as *const u32) as usize;
        let pd_size =
            std::ptr::read_unaligned((nt + 0x18 + 0x70 + 3 * 8 + 4) as *const u32) as usize;
        let safe_pd_size = pd_size.min(0x400_000);
        let Some(pd_addr) = base.checked_add(pd_rva) else {
            return out;
        };
        if pd_rva == 0 || safe_pd_size < 12 || !rc.is_readable(pd_addr, safe_pd_size) {
            return out;
        }
        let sec_base = nt + 0x18 + opt_size;
        let mut t0 = 0usize;
        let mut t1 = 0usize;
        for i in 0..num_sec.min(64) {
            let s = sec_base + i * 40;
            if !rc.is_readable(s, 40) {
                break;
            }
            let name = std::slice::from_raw_parts(s as *const u8, 8);
            if name.starts_with(b".text\0") {
                let vsize = std::ptr::read_unaligned((s + 8) as *const u32) as usize;
                let vaddr = std::ptr::read_unaligned((s + 12) as *const u32) as usize;
                if let Some(end_rva) = vaddr.checked_add(vsize) {
                    t0 = vaddr;
                    t1 = end_rva;
                }
                break;
            }
        }
        if t0 == 0 || t1 <= t0 {
            return out;
        }
        let (Some(text_start), Some(text_end)) = (base.checked_add(t0), base.checked_add(t1))
        else {
            return out;
        };
        if !rc.is_readable(text_start, t1 - t0) {
            return out;
        }

        let count = safe_pd_size / 12;
        let funcs = pd_addr as *const u32;
        let mut seen: HashMap<u64, u32> = HashMap::with_capacity(8192);
        for i in 0..count {
            let begin = std::ptr::read_unaligned(funcs.add(i * 3)) as usize;
            let end = std::ptr::read_unaligned(funcs.add(i * 3 + 1)) as usize;
            if begin < t0 || end > t1 || end.saturating_sub(begin) < 0x10 {
                continue;
            }
            let f_len = end - begin;
            let f_ptr = (base + begin) as *const u8;
            let scan_len = f_len.min(0x50);
            let mut o = 0usize;
            while o + 4 <= scan_len {
                if *f_ptr.add(o) == 0x83
                    && *f_ptr.add(o + 1) == 0x79
                    && *f_ptr.add(o + 2) == 0x10
                    && *f_ptr.add(o + 3) == 0x00
                {
                    let mut tgt: usize = 0;
                    let mut k = o + 4;
                    let k_end = (o + 16).min(f_len.saturating_sub(6));
                    while k < k_end {
                        let b0 = *f_ptr.add(k);
                        if b0 == 0x78 {
                            let rel = *f_ptr.add(k + 1) as i8 as isize;
                            if let Some(t) = (base + begin + k + 2).checked_add_signed(rel) {
                                tgt = t;
                            }
                            break;
                        }
                        if b0 == 0x0F && *f_ptr.add(k + 1) == 0x88 {
                            let rel = std::ptr::read_unaligned(f_ptr.add(k + 2) as *const i32)
                                as isize;
                            if let Some(t) = (base + begin + k + 6).checked_add_signed(rel) {
                                tgt = t;
                            }
                            break;
                        }
                        k += 1;
                    }
                    if tgt >= text_start && tgt.checked_add(24).is_some_and(|e| e <= text_end) {
                        let tp = tgt as *const u8;
                        for j in 0..14usize {
                            let b0 = *tp.add(j);
                            let b1 = *tp.add(j + 1);
                            if (b0 == 0x48 || b0 == 0x49) && (0xB8..=0xBF).contains(&b1) {
                                let id = std::ptr::read_unaligned(tp.add(j + 2) as *const u64);
                                let c = seen.entry(id).or_insert(0);
                                *c += 1;
                                if *c == 1 {
                                    out.insert(id, base + begin);
                                } else {
                                    out.remove(&id);
                                }
                                break;
                            }
                        }
                    }
                    break;
                }
                o += 1;
            }
        }
    }
    out
}

// PERF FIX: resolve the handful of natives we call each frame into a fixed
// table once, instead of hashing into the 8k-entry HashMap on every call.
const HOT_NATIVES: [u64; 9] = [
    NATIVE_IS_ENTITY_DEAD,
    NATIVE_IS_GAMEPLAY_CAM_RENDERING,
    NATIVE_IS_SCREEN_FADED_OUT,
    NATIVE_IS_SCREEN_FADING_IN,
    NATIVE_IS_SCREEN_FADING_OUT,
    NATIVE_IS_PLAYER_SWITCH_IN_PROGRESS,
    NATIVE_GET_IS_LOADING_SCREEN_ACTIVE,
    NATIVE_IS_RADAR_HIDDEN,
    NATIVE_SHOULD_USE_METRIC,
];
static HOT_NATIVE_PTRS: [AtomicUsize; 9] = [const { AtomicUsize::new(0) }; 9];

#[inline]
fn native_handler(id: u64) -> Option<NativeHandler> {
    if let Some(i) = HOT_NATIVES.iter().position(|&h| h == id) {
        let p = HOT_NATIVE_PTRS[i].load(Ordering::Relaxed);
        return if p == 0 { None } else { Some(unsafe { std::mem::transmute(p) }) };
    }
    let ptr = *NATIVE_MAP.get()?.get(&id)?;
    if ptr == 0 {
        None
    } else {
        Some(unsafe { std::mem::transmute(ptr) })
    }
}

unsafe fn call_raw(id: u64, args: &[u64], retc: i32) -> Option<[u64; 4]> {
    let h = native_handler(id)?;
    #[repr(C, align(16))]
    struct AlignedRet([u64; 4]);
    let mut ret = AlignedRet([0u64; 4]);
    let mut ctx = NativeContext {
        args: if args.is_empty() {
            std::ptr::null()
        } else {
            args.as_ptr()
        },
        ret: ret.0.as_mut_ptr(),
        argc: args.len() as i32,
        retc,
    };
    unsafe { h(&mut ctx) };
    Some(ret.0)
}

unsafe fn has_live_entity_vtable(entity_ptr: usize, rc: &mut HotCache) -> bool {
    if !is_canon_ptr(entity_ptr) || !rc.is_readable(entity_ptr, 8) {
        return false;
    }
    let vt = unsafe { *(entity_ptr as *const usize) };
    if !is_canon_ptr(vt) || !rc.is_readable(vt, 16) {
        return false;
    }
    let fn0 = unsafe { *(vt as *const usize) };
    let fn1 = unsafe { *((vt + 8) as *const usize) };
    is_canon_ptr(fn0) && is_canon_ptr(fn1)
}

unsafe fn is_ped_pool_slot_active(
    base: usize,
    ped_ptr: usize,
    rc: &mut HotCache,
) -> bool {
    if !rc.is_readable(base + RVA_PED_POOL, 8) {
        return true;
    }
    let pool = unsafe { *((base + RVA_PED_POOL) as *const usize) };
    if pool < 0x10000 || !rc.is_readable(pool, 0x38) {
        return true;
    }
    let arr = unsafe { *(pool as *const usize) };
    let flags_arr = unsafe { *((pool + 0x08) as *const usize) };
    let cap = unsafe { *((pool + 0x10) as *const u32) } as usize;
    let stride = unsafe { *((pool + 0x14) as *const u32) } as usize;
    if arr < 0x10000 || flags_arr < 0x10000 || cap == 0 || stride == 0 || ped_ptr < arr {
        return true;
    }
    let off = ped_ptr - arr;
    if off % stride != 0 {
        return false;
    }
    let idx = off / stride;
    if idx >= cap || !rc.is_readable(flags_arr + idx, 1) {
        return false;
    }
    let f = unsafe { *((flags_arr + idx) as *const i8) };
    f >= 0
}

unsafe fn entity_to_guid(
    base: usize,
    entity_ptr: usize,
    rc: &mut HotCache,
) -> ScriptEntity {
    if base < 0x10000 || entity_ptr < 0x10000 || !rc.is_readable(entity_ptr, 0xA0) {
        return ScriptEntity::default();
    }
    if !unsafe { has_live_entity_vtable(entity_ptr, rc) } {
        return ScriptEntity::default();
    }
    if unsafe { *((entity_ptr + 0x30) as *const u8) } == 3
        && !unsafe { is_ped_pool_slot_active(base, entity_ptr, rc) }
    {
        return ScriptEntity::default();
    }
    #[repr(C, align(16))]
    struct AlignedGuid(ScriptEntity);
    let mut out = AlignedGuid(ScriptEntity::default());
    let f: unsafe extern "C" fn(usize, *mut ScriptEntity, i32) =
        unsafe { std::mem::transmute(base + RVA_ENTITY_TO_GUID) };
    unsafe { f(entity_ptr, &mut out.0, 2) };
    out.0
}

#[inline]
unsafe fn is_entity_dead(e: ScriptEntity) -> bool {
    if !e.valid() {
        return true;
    }
    unsafe { call_raw(NATIVE_IS_ENTITY_DEAD, &[e.a, e.b], 1) }
        .is_some_and(|r| (r[0] & 0xFF) != 0)
}

#[inline]
unsafe fn is_gameplay_cam_rendering() -> bool {
    unsafe { call_raw(NATIVE_IS_GAMEPLAY_CAM_RENDERING, &[], 1) }
        .map_or(true, |r| (r[0] & 0xFF) != 0)
}

#[inline]
unsafe fn is_in_transition() -> bool {
    for &id in &[
        NATIVE_IS_SCREEN_FADED_OUT,
        NATIVE_IS_SCREEN_FADING_OUT,
        NATIVE_IS_SCREEN_FADING_IN,
        NATIVE_IS_PLAYER_SWITCH_IN_PROGRESS,
        NATIVE_GET_IS_LOADING_SCREEN_ACTIVE,
    ] {
        if unsafe { call_raw(id, &[], 1) }.is_some_and(|r| (r[0] & 0xFF) != 0) {
            return true;
        }
    }
    false
}

// =========================================================================
// 5. HOOK #1 (`CMinimap::vt[+0xC8]`) & HOOK #2 (`0x00B8404A` -> `0x00B84870`)
// =========================================================================

type MinimapFn = unsafe extern "C" fn(usize);

static GAME_BASE: AtomicUsize = AtomicUsize::new(0);

static HOOK_VT_OK: AtomicBool = AtomicBool::new(false);
static ORIG_VT_C8: AtomicUsize = AtomicUsize::new(0);
static E8_PATCHED: AtomicBool = AtomicBool::new(false);
static CAVE_ADDR: AtomicUsize = AtomicUsize::new(0);
static IN_FLIGHT: AtomicU32 = AtomicU32::new(0);

static LAST_BOUND_TXT: AtomicUsize = AtomicUsize::new(0);
static LAST_BOUND_ARROW: AtomicUsize = AtomicUsize::new(0);
static ORIG_ARROW_153: AtomicU8 = AtomicU8::new(1);
static ORIG_153_CAPTURED: AtomicBool = AtomicBool::new(false);
static LOG_ARROW_MISS_ONCE: AtomicBool = AtomicBool::new(false);

static HUD_OK: AtomicBool = AtomicBool::new(false);
static USED_HELD_OBJ: AtomicBool = AtomicBool::new(false);
static SPEED_MPS_BITS: AtomicU32 = AtomicU32::new(0);
static LAST_MAIN_TICK_MS: AtomicU64 = AtomicU64::new(0);
static LAST_NATIVE_METRIC: AtomicBool = AtomicBool::new(true);

static SPOOFED_2F8: AtomicBool = AtomicBool::new(false);
static WAS_OWNED: AtomicBool = AtomicBool::new(false);
static LAST_SENT_KEY: AtomicU32 = AtomicU32::new(u32::MAX);

static LAST_GTIME_MS: AtomicU32 = AtomicU32::new(0);
static LAST_GTIME_ADV_WALL_MS: AtomicU64 = AtomicU64::new(0);

static RADAR_HIDDEN_CACHED: AtomicBool = AtomicBool::new(false);
static TICK_COUNTER: AtomicU32 = AtomicU32::new(0);

struct InFlightGuard;
impl InFlightGuard {
    #[inline]
    fn enter() -> Self {
        IN_FLIGHT.fetch_add(1, Ordering::AcqRel);
        Self
    }
}
impl Drop for InFlightGuard {
    #[inline]
    fn drop(&mut self) {
        IN_FLIGHT.fetch_sub(1, Ordering::AcqRel);
    }
}

#[inline]
fn is_valid_vehicle_ptr<const N: usize>(veh: usize, rc: &mut RegionCache<N>) -> bool {
    if !is_canon_ptr(veh) || !rc.is_readable(veh, 0x100) {
        return false;
    }
    let handle = unsafe { *((veh + 0x9C) as *const u32) };
    (handle & 0x3E_0000) == 0x4_0000
}

#[inline]
unsafe fn is_aircraft_veh(veh: usize) -> bool {
    let vtype = unsafe { *((veh + OFF_VEH_TYPE) as *const u8) };
    vtype <= 6 && ((0x62u32 >> vtype) & 1) != 0
}

#[inline]
fn live_g_player_aircraft<const N: usize>(base: usize, rc: &mut RegionCache<N>) -> (bool, bool) {
    if !is_canon_ptr(base) || !rc.is_readable(base + RVA_G_PLAYER_VEHICLE, 8) {
        return (false, false);
    }
    let gv = unsafe { *((base + RVA_G_PLAYER_VEHICLE) as *const usize) };
    if !is_valid_vehicle_ptr(gv, rc) {
        return (false, false);
    }
    (true, unsafe { is_aircraft_veh(gv) })
}

#[inline]
fn compute_want_speedo<const N: usize>(base: usize, rc: &mut RegionCache<N>) -> bool {
    if crate::is_shutting_down() {
        return false;
    }
    let now_ms = unsafe { GetTickCount64() };
    let fresh = now_ms.saturating_sub(LAST_MAIN_TICK_MS.load(Ordering::Acquire)) < 450;
    if !fresh || !HUD_OK.load(Ordering::Acquire) {
        return false;
    }
    let (has_g_veh, is_air) = live_g_player_aircraft(base, rc);
    if is_air {
        return false;
    }
    if !has_g_veh && !USED_HELD_OBJ.load(Ordering::Acquire) {
        return false;
    }
    true
}

#[inline]
unsafe fn read_is_metric_fast<const N: usize>(base: usize, rc: &mut RegionCache<N>) -> bool {
    if rc.is_readable(base + RVA_MEASUREMENT_SYSTEM, 4) {
        let v = unsafe { *((base + RVA_MEASUREMENT_SYSTEM) as *const i32) };
        if v == 1 {
            return true;
        }
        if v == 2 {
            return false;
        }
    }
    LAST_NATIVE_METRIC.load(Ordering::Acquire)
}

#[inline]
unsafe fn resolve_pan_arrow<const N: usize>(
    txt_alt: usize,
    rc: &mut RegionCache<N>,
) -> Option<(usize, usize)> {
    if !is_canon_ptr(txt_alt) || !rc.is_readable(txt_alt + OFF_WIDGET_PARENT, 8) {
        return None;
    }
    let sp = unsafe { *((txt_alt + OFF_WIDGET_PARENT) as *const usize) };
    if !is_canon_ptr(sp) || !rc.is_readable(sp + OFF_SP_CHILDREN_COUNT, 16) {
        return None;
    }
    let count = (unsafe { *((sp + OFF_SP_CHILDREN_COUNT) as *const u32) } as usize).min(16);
    if count < 2 {
        return None;
    }
    let arr = unsafe { *((sp + OFF_SP_CHILDREN_ARR) as *const usize) };
    if !is_canon_ptr(arr) || !rc.is_readable(arr, count * 8) {
        return None;
    }
    for i in 0..count {
        let child = unsafe { *((arr + i * 8) as *const usize) };
        if child == txt_alt || !is_canon_ptr(child) || !rc.is_readable(child + OFF_WIDGET_NAME_HASH, 0x28) {
            continue;
        }
        let h = unsafe { *((child + OFF_WIDGET_NAME_HASH) as *const u32) };
        if h == JOAAT_PAN_ARROW || h == JOAAT_PAN_ARROW_MIXED {
            return Some((sp, child));
        }
    }
    if count == 2 {
        for i in 0..2 {
            let child = unsafe { *((arr + i * 8) as *const usize) };
            if child != txt_alt && is_canon_ptr(child) && rc.is_readable(child + OFF_WIDGET_153, 8) {
                return Some((sp, child));
            }
        }
    }
    None
}

#[inline]
fn format_speed_cstr(buf: &mut [u8; 24], spd_int: u32, is_metric: bool) {
    let mut digits = [0u8; 4];
    let mut n = 0usize;
    let mut v = spd_int.min(999);
    if v == 0 {
        digits[0] = b'0';
        n = 1;
    } else {
        while v > 0 && n < digits.len() {
            digits[n] = b'0' + (v % 10) as u8;
            v /= 10;
            n += 1;
        }
    }
    let mut pos = 0usize;
    for i in (0..n).rev() {
        buf[pos] = digits[i];
        pos += 1;
    }
    let unit = if is_metric { b" km/h\0".as_slice() } else { b" mph\0".as_slice() };
    buf[pos..pos + unit.len()].copy_from_slice(unit);
}

unsafe extern "C" fn hk_minimap_tick(cm: usize) {
    let _guard = InFlightGuard::enter();
    let t0 = qpc_now();
    let base = GAME_BASE.load(Ordering::Acquire);

    let orig = ORIG_VT_C8.load(Ordering::Acquire);
    // Some((spoofed, saved_2f8)) => run the spoof path; None => plain passthrough.
    let plan: Option<Option<(bool, u8)>> = with_hot_cache(|rc| {
        if !crate::is_shutting_down() && is_canon_ptr(base) {
            prof!(17, unsafe { tick_on_game_thread(base, rc) });
        }
        if !is_canon_ptr(orig) {
            return None;
        }
        let e8_ready =
            E8_PATCHED.load(Ordering::Acquire) && CAVE_ADDR.load(Ordering::Acquire) != 0;
        if !e8_ready
            || !is_canon_ptr(base)
            || !is_canon_ptr(cm)
            || !rc.is_readable(cm + OFF_CMINIMAP_ALT_ENABLED, 1)
        {
            return Some(None);
        }
        let want_speedo = compute_want_speedo(base, rc);
        let need_cleanup = !want_speedo && WAS_OWNED.load(Ordering::Acquire);
        let saved_2f8 = unsafe { *((cm + OFF_CMINIMAP_ALT_ENABLED) as *const u8) };
        let spoofed = (want_speedo || need_cleanup) && saved_2f8 == 0;
        Some(Some((spoofed, saved_2f8)))
    });
    PERF_QPC_SUM.fetch_add(qpc_now().wrapping_sub(t0), Ordering::Relaxed);
    PERF_FRAMES.fetch_add(1, Ordering::Relaxed);

    let Some(plan) = plan else {
        return;
    };
    let orig_fn: MinimapFn = unsafe { std::mem::transmute(orig) };
    let Some((spoofed, saved_2f8)) = plan else {
        prof!(16, unsafe { orig_fn(cm) });
        return;
    };

    if spoofed {
        unsafe { *((cm + OFF_CMINIMAP_ALT_ENABLED) as *mut u8) = 1 };
    }
    SPOOFED_2F8.store(spoofed, Ordering::Release);

    prof!(16, unsafe { orig_fn(cm) });

    SPOOFED_2F8.store(false, Ordering::Release);
    if spoofed && with_hot_cache(|rc| rc.is_readable(cm + OFF_CMINIMAP_ALT_ENABLED, 1)) {
        unsafe { *((cm + OFF_CMINIMAP_ALT_ENABLED) as *mut u8) = saved_2f8 };
    }
}

#[inline]
unsafe fn call_orig_alt_timed(f: MinimapFn, cm: usize) {
    let t = qpc_now();
    unsafe { f(cm) };
    let dt = qpc_now().wrapping_sub(t);
    prof_add(15, dt);
    PERF_EXCL_QPC.fetch_add(dt, Ordering::Relaxed);
}

unsafe extern "C" fn hk_update_altimeter(cm: usize) {
    let _guard = InFlightGuard::enter();
    let t0 = qpc_now();
    let excl0 = PERF_EXCL_QPC.load(Ordering::Relaxed);
    prof!(18, with_hot_cache(|rc| unsafe { update_altimeter_body(cm, rc) }));
    let excl = PERF_EXCL_QPC.load(Ordering::Relaxed).wrapping_sub(excl0);
    let own = qpc_now().wrapping_sub(t0).saturating_sub(excl);
    PERF_QPC_SUM.fetch_add(own, Ordering::Relaxed);
}

unsafe fn update_altimeter_body(cm: usize, rc: &mut HotCache) {
    let base = GAME_BASE.load(Ordering::Acquire);
    if !is_canon_ptr(base) {
        return;
    }
    let orig_alt_addr = base + RVA_MINIMAP_UPDATE_ALT_ORIG;
    let orig_alt: MinimapFn = unsafe { std::mem::transmute(orig_alt_addr) };

    let true_2f8 = if SPOOFED_2F8.load(Ordering::Acquire) {
        0u8
    } else if is_canon_ptr(cm) && rc.is_readable(cm + OFF_CMINIMAP_ALT_ENABLED, 1) {
        unsafe { *((cm + OFF_CMINIMAP_ALT_ENABLED) as *const u8) }
    } else {
        1u8
    };

    if crate::is_shutting_down() && !WAS_OWNED.load(Ordering::Acquire) {
        if true_2f8 != 0 {
            unsafe { call_orig_alt_timed(orig_alt, cm) };
        }
        return;
    }

    if !is_canon_ptr(cm) || !rc.is_readable(cm, 0x300) {
        if true_2f8 != 0 {
            unsafe { call_orig_alt_timed(orig_alt, cm) };
        }
        return;
    }

    let vp = unsafe { *((cm + OFF_CMINIMAP_VIEWPORT) as *const usize) };
    let txt_alt = unsafe { *((cm + OFF_CMINIMAP_TXT_ALT) as *const usize) };
    if !is_canon_ptr(vp)
        || !rc.is_readable(vp + OFF_VP_ALT_HIDDEN, 1)
        || !is_canon_ptr(txt_alt)
        || !rc.is_readable(txt_alt + OFF_WIDGET_PARENT, 8)
    {
        if true_2f8 != 0 {
            unsafe { call_orig_alt_timed(orig_alt, cm) };
        } else if is_canon_ptr(vp) && rc.is_readable(vp + OFF_VP_ALT_HIDDEN, 1) {
            let set_vp_hidden: unsafe extern "C" fn(usize, u8) =
                unsafe { std::mem::transmute(base + RVA_SET_VP_ALTIMETER_HIDDEN) };
            let set_dm_show: unsafe extern "C" fn(usize, u8, u32) =
                unsafe { std::mem::transmute(base + RVA_SET_DM_SHOW_ALTIMETER) };
            unsafe {
                set_vp_hidden(vp, 1);
                set_dm_show(cm + OFF_CMINIMAP_SHOW_ALT_DM, 0, 0);
            }
        }
        return;
    }

    let set_vp_hidden: unsafe extern "C" fn(usize, u8) =
        unsafe { std::mem::transmute(base + RVA_SET_VP_ALTIMETER_HIDDEN) };
    let set_dm_show: unsafe extern "C" fn(usize, u8, u32) =
        unsafe { std::mem::transmute(base + RVA_SET_DM_SHOW_ALTIMETER) };
    let set_text: unsafe extern "C" fn(usize, *const u8) =
        unsafe { std::mem::transmute(base + RVA_SET_WIDGET_TEXT) };
    let set_vis: unsafe extern "C" fn(usize, u8) =
        unsafe { std::mem::transmute(base + RVA_SET_WIDGET_VISIBLE) };

    let arrow_pair = prof!(10, unsafe { resolve_pan_arrow(txt_alt, rc) });
    if let Some((sp, arrow)) = arrow_pair {
        let prev_txt = LAST_BOUND_TXT.swap(txt_alt, Ordering::AcqRel);
        let prev_arrow = LAST_BOUND_ARROW.swap(arrow, Ordering::AcqRel);
        if prev_txt != txt_alt || prev_arrow != arrow {
            let arrow_vis = unsafe { *((arrow + OFF_WIDGET_VISIBLE) as *const u8) };
            let arrow_153 = unsafe { *((arrow + OFF_WIDGET_153) as *const u8) };
            ORIG_ARROW_153.store(arrow_153, Ordering::Release);
            ORIG_153_CAPTURED.store(true, Ordering::Release);
            LAST_SENT_KEY.store(u32::MAX, Ordering::Release);
            crate::log_line(&format!(
                "[SPEEDO] Native TXT_Altimeter bound! cm={cm:#x} txt={txt_alt:#x} sp={sp:#x} arrow={arrow:#x} arrow_vis={arrow_vis} arrow_153={arrow_153}"
            ));
        }
    } else if !LOG_ARROW_MISS_ONCE.swap(true, Ordering::AcqRel) {
        crate::log_line(&format!(
            "[SPEEDO] Note: PAN_Arrow (0x20D9E1F5) not found under txt={txt_alt:#x}; continuing with TXT_Altimeter"
        ));
    }

    let active = compute_want_speedo(base, rc);
    if active {
        prof!(11, unsafe { set_vp_hidden(vp, 1) });

        if let Some((_, arrow)) = arrow_pair {
            prof!(12, unsafe {
                *((arrow + OFF_WIDGET_153) as *mut u8) = 0;
                set_vis(arrow, 0);
            });
        }

        let is_metric = unsafe { read_is_metric_fast(base, rc) };
        let speed_mps = f32::from_bits(SPEED_MPS_BITS.load(Ordering::Acquire));
        let speed_mps = if speed_mps.is_finite() && speed_mps >= REST_DEADZONE_MPS {
            speed_mps
        } else {
            0.0
        };
        let scaled = if is_metric {
            speed_mps * MPS_TO_KMH
        } else {
            speed_mps * MPS_TO_MPH
        };
        let spd_int = scaled.round().clamp(0.0, 999.0) as u32;

        let key = (spd_int << 1) | (is_metric as u32);
        let dirty_2fe = unsafe { *((cm + OFF_CMINIMAP_ALT_DIRTY) as *const u8) } != 0;
        let was_owned = WAS_OWNED.load(Ordering::Acquire);
        if LAST_SENT_KEY.load(Ordering::Acquire) != key || dirty_2fe || !was_owned {
            let mut buf = [0u8; 24];
            format_speed_cstr(&mut buf, spd_int, is_metric);
            prof!(13, unsafe {
                set_text(txt_alt, buf.as_ptr());
                *((cm + OFF_CMINIMAP_ALT_DIRTY) as *mut u8) = 0;
            });
            LAST_SENT_KEY.store(key, Ordering::Release);
        }

        prof!(14, unsafe { set_dm_show(cm + OFF_CMINIMAP_SHOW_ALT_DM, 1, 0) });
        WAS_OWNED.store(true, Ordering::Release);
    } else {
        let was_owned = WAS_OWNED.swap(false, Ordering::AcqRel);
        if was_owned {
            if true_2f8 == 0 {
                unsafe {
                    set_vp_hidden(vp, 1);
                    set_dm_show(cm + OFF_CMINIMAP_SHOW_ALT_DM, 0, 0);
                }
            }
            if let Some((_, arrow)) = arrow_pair {
                if ORIG_153_CAPTURED.load(Ordering::Acquire) {
                    unsafe {
                        *((arrow + OFF_WIDGET_153) as *mut u8) =
                            ORIG_ARROW_153.load(Ordering::Acquire);
                    }
                }
                unsafe { set_vis(arrow, 1) };
            }
            unsafe { *((cm + OFF_CMINIMAP_ALT_DIRTY) as *mut u8) = 1 };
            LAST_SENT_KEY.store(u32::MAX, Ordering::Release);
        }

        if true_2f8 == 0 {
            unsafe {
                set_vp_hidden(vp, 1);
                set_dm_show(cm + OFF_CMINIMAP_SHOW_ALT_DM, 0, 0);
            }
        } else {
            unsafe { call_orig_alt_timed(orig_alt, cm) };
        }
    }
}

fn alloc_near_2gb_cave(base: usize, site_addr: usize) -> usize {
    const GRAN: usize = 0x10000;
    let site_next = (site_addr + 5) as i128;

    let up_start = (base.saturating_add(0x0C00_0000) + (GRAN - 1)) & !(GRAN - 1);
    let up_end = base.saturating_add(0x7000_0000);
    let mut addr = up_start;
    let mut step = GRAN;
    while addr < up_end {
        let p = unsafe { VirtualAlloc(addr as *mut c_void, 0x1000, MEM_COMMIT_RESERVE, PAGE_EXECUTE_READWRITE) };
        if !p.is_null() {
            let pa = p as usize;
            let rel = (pa as i128) - site_next;
            if rel >= i32::MIN as i128 && rel <= i32::MAX as i128 {
                return pa;
            }
            unsafe { let _ = VirtualFree(p, 0, MEM_RELEASE); }
        }
        if addr.saturating_sub(up_start) >= 0x0200_0000 {
            step = 0x0010_0000;
        }
        addr = addr.saturating_add(step);
    }

    let dn_start = base.saturating_sub(0x0010_0000) & !(GRAN - 1);
    let dn_end = base.saturating_sub(0x7000_0000).max(0x1000_0000);
    let mut addr = dn_start;
    let mut step = GRAN;
    while addr >= dn_end {
        let p = unsafe { VirtualAlloc(addr as *mut c_void, 0x1000, MEM_COMMIT_RESERVE, PAGE_EXECUTE_READWRITE) };
        if !p.is_null() {
            let pa = p as usize;
            let rel = (pa as i128) - site_next;
            if rel >= i32::MIN as i128 && rel <= i32::MAX as i128 {
                return pa;
            }
            unsafe { let _ = VirtualFree(p, 0, MEM_RELEASE); }
        }
        if dn_start.saturating_sub(addr) >= 0x0200_0000 {
            step = 0x0010_0000;
        }
        if addr < step {
            break;
        }
        addr -= step;
    }
    0
}

pub(crate) fn verify_e8_site(base: usize) -> bool {
    let site_addr = base + RVA_MINIMAP_E8_UPDATE_ALT;
    let mut rc = RegionCache::<4>::new();
    if !rc.is_readable(site_addr, 5) {
        return false;
    }
    let cur = unsafe { *(site_addr as *const [u8; 5]) };
    if cur == ORIG_E8_BYTES {
        return true;
    }
    if cur[0] == 0xE8 {
        let existing_rel = i32::from_le_bytes([cur[1], cur[2], cur[3], cur[4]]) as isize;
        let existing_target = (site_addr + 5).wrapping_add_signed(existing_rel);
        if is_canon_ptr(existing_target)
            && rc.is_readable(existing_target, 0x60)
            && unsafe { *((existing_target + OFF_CAVE_MAGIC) as *const u64) } == CAVE_MAGIC
        {
            return true;
        }
    }
    false
}

fn patch_text_5(addr: usize, expected: Option<&[u8; 5]>, bytes: &[u8; 5]) -> bool {
    let mut rc = RegionCache::<4>::new();
    let qword_addr = addr & !7;
    let byte_off = addr - qword_addr;
    if byte_off + 5 > 8 || !rc.is_readable(qword_addr, 8) {
        return false;
    }
    let mut old_prot = 0u32;
    if unsafe { VirtualProtect(qword_addr as *mut c_void, 8, PAGE_EXECUTE_READWRITE, &mut old_prot) } == 0 {
        return false;
    }
    let ok = unsafe {
        let slot = &*(qword_addr as *const AtomicU64);
        let cur_q = slot.load(Ordering::Acquire);
        let mut cur_bytes = cur_q.to_le_bytes();
        if let Some(exp) = expected {
            if &cur_bytes[byte_off..byte_off + 5] != exp {
                let mut dummy = 0u32;
                let _ = VirtualProtect(qword_addr as *mut c_void, 8, old_prot, &mut dummy);
                return false;
            }
        }
        cur_bytes[byte_off..byte_off + 5].copy_from_slice(bytes);
        let new_q = u64::from_le_bytes(cur_bytes);
        let swapped = slot
            .compare_exchange(cur_q, new_q, Ordering::SeqCst, Ordering::Acquire)
            .is_ok();
        let _ = FlushInstructionCache(GetCurrentProcess(), qword_addr as *const c_void, 8);
        let mut dummy = 0u32;
        let _ = VirtualProtect(qword_addr as *mut c_void, 8, old_prot, &mut dummy);
        swapped
    };
    ok
}

fn install_e8_hook(base: usize) -> bool {
    let site_addr = base + RVA_MINIMAP_E8_UPDATE_ALT;
    let mut rc = RegionCache::<4>::new();
    if !rc.is_readable(site_addr, 5) {
        crate::log_line("[SPEEDO] 0x00B8404A unreadable");
        return false;
    }
    let cur = unsafe { *(site_addr as *const [u8; 5]) };
    let cb_addr = hk_update_altimeter as *const () as usize;
    let orig_target = base + RVA_MINIMAP_UPDATE_ALT_ORIG;

    if cur != ORIG_E8_BYTES {
        if cur[0] == 0xE8 {
            let existing_rel = i32::from_le_bytes([cur[1], cur[2], cur[3], cur[4]]) as isize;
            let existing_target = (site_addr + 5).wrapping_add_signed(existing_rel);
            if is_canon_ptr(existing_target)
                && rc.is_readable(existing_target, 0x60)
                && unsafe { *((existing_target + OFF_CAVE_MAGIC) as *const u64) } == CAVE_MAGIC
            {
                unsafe {
                    *((existing_target + OFF_CAVE_ORIG) as *mut usize) = orig_target;
                    let slot = &*((existing_target + OFF_CAVE_CB) as *const AtomicUsize);
                    slot.store(cb_addr, Ordering::SeqCst);
                }
                CAVE_ADDR.store(existing_target, Ordering::Release);
                E8_PATCHED.store(true, Ordering::Release);
                crate::log_line(&format!(
                    "[SPEEDO] Rebound 0x00B8404A near-cave @ {existing_target:#x}"
                ));
                return true;
            }
        }
        crate::log_line(&format!(
            "[SPEEDO] Unexpected bytes at 0x00B8404A: {cur:02x?}"
        ));
        return false;
    }

    let cave = alloc_near_2gb_cave(base, site_addr);
    if cave == 0 {
        crate::log_line("[SPEEDO] FAILED to allocate ±2GB near-cave for 0x00B8404A");
        return false;
    }

    let stub: [u8; 20] = [
        0x48, 0x8B, 0x05, 0x39, 0x00, 0x00, 0x00,
        0x48, 0x85, 0xC0,
        0x74, 0x02,
        0xFF, 0xE0,
        0xFF, 0x25, 0x34, 0x00, 0x00, 0x00,
    ];
    unsafe {
        std::ptr::write_bytes(cave as *mut u8, 0xCC, 0x40);
        std::ptr::copy_nonoverlapping(stub.as_ptr(), cave as *mut u8, stub.len());
        *((cave + OFF_CAVE_ORIG) as *mut usize) = orig_target;
        *((cave + OFF_CAVE_MAGIC) as *mut u64) = CAVE_MAGIC;
        let slot = &*((cave + OFF_CAVE_CB) as *const AtomicUsize);
        slot.store(cb_addr, Ordering::SeqCst);
        let _ = FlushInstructionCache(GetCurrentProcess(), cave as *const c_void, 0x100);
    }

    let rel = (cave as i128) - ((site_addr + 5) as i128);
    if rel < i32::MIN as i128 || rel > i32::MAX as i128 {
        unsafe { let _ = VirtualFree(cave as *mut c_void, 0, MEM_RELEASE); }
        return false;
    }
    let mut patch = [0xE8u8; 5];
    patch[1..5].copy_from_slice(&(rel as i32).to_le_bytes());

    if !patch_text_5(site_addr, Some(&ORIG_E8_BYTES), &patch) {
        unsafe { let _ = VirtualFree(cave as *mut c_void, 0, MEM_RELEASE); }
        crate::log_line("[SPEEDO] patch_text_5 failed at 0x00B8404A");
        return false;
    }

    CAVE_ADDR.store(cave, Ordering::Release);
    E8_PATCHED.store(true, Ordering::Release);
    crate::log_line(&format!(
        "[SPEEDO] Patched 0x00B8404A -> near-cave {cave:#x} (hk={cb_addr:#x})"
    ));
    true
}

fn install_vtable_hook(base: usize) {
    let slot_addr = base + RVA_MINIMAP_VT_TICK_SLOT;
    let mut rc = RegionCache::<4>::new();
    if !rc.is_readable(slot_addr, 8) {
        crate::log_line("[SPEEDO] CMinimap::vt[+0xC8] unreadable");
        return;
    }
    let cur = unsafe { *(slot_addr as *const usize) };
    let hook_addr = hk_minimap_tick as *const () as usize;
    if cur == hook_addr {
        HOOK_VT_OK.store(true, Ordering::Release);
        return;
    }
    let expected = base + RVA_MINIMAP_TICK_ORIG;
    // Chain to any valid readable existing hook (even outside game image) for multi-mod compatibility
    let orig_to_save = if is_canon_ptr(cur) && rc.is_readable(cur, 16) {
        cur
    } else {
        expected
    };
    ORIG_VT_C8.store(orig_to_save, Ordering::Release);
    let mut old_prot = 0u32;
    unsafe {
        if VirtualProtect(slot_addr as *mut c_void, 8, PAGE_READWRITE, &mut old_prot) != 0 {
            (&*(slot_addr as *const AtomicUsize)).store(hook_addr, Ordering::SeqCst);
            let mut tmp = 0u32;
            VirtualProtect(slot_addr as *mut c_void, 8, old_prot, &mut tmp);
            HOOK_VT_OK.store(true, Ordering::Release);
            crate::log_line(&format!(
                "[SPEEDO] Hooked CMinimap::vt[+0xC8] (orig={orig_to_save:#x}, expected_match={})",
                orig_to_save == expected
            ));
        } else {
            ORIG_VT_C8.store(0, Ordering::Release);
            crate::log_line("[SPEEDO] VirtualProtect failed on CMinimap::vt[+0xC8]");
        }
    }
}

pub fn install_hooks(base: usize) {
    GAME_BASE.store(base, Ordering::Release);
    LAST_GTIME_ADV_WALL_MS.store(unsafe { GetTickCount64() }, Ordering::Release);
    LAST_BOUND_TXT.store(0, Ordering::Release);
    LAST_BOUND_ARROW.store(0, Ordering::Release);
    ORIG_153_CAPTURED.store(false, Ordering::Release);
    LOG_ARROW_MISS_ONCE.store(false, Ordering::Release);
    LAST_SENT_KEY.store(u32::MAX, Ordering::Release);
    WAS_OWNED.store(false, Ordering::Release);
    SPOOFED_2F8.store(false, Ordering::Release);

    let e8_ok = install_e8_hook(base);
    if !e8_ok {
        crate::log_line("[SPEEDO] Aborting vtable hook because 0x00B8404A E8 hook failed");
        return;
    }
    install_vtable_hook(base);
    crate::log_line(&format!(
        "[SPEEDO] Hooks active (vt_c8={}, e8_00B8404A={e8_ok})",
        HOOK_VT_OK.load(Ordering::Acquire)
    ));
}

pub fn disarm_cave_on_exit() {
    HUD_OK.store(false, Ordering::Release);
    let cave = CAVE_ADDR.swap(0, Ordering::AcqRel);
    if is_canon_ptr(cave) {
        let mut rc = RegionCache::<4>::new();
        if rc.is_readable(cave + OFF_CAVE_CB, 8) {
            unsafe {
                (&*((cave + OFF_CAVE_CB) as *const AtomicUsize)).store(0, Ordering::SeqCst);
            }
        }
    }
}

pub fn restore_hooks(allow_frame_drain: bool) {
    HUD_OK.store(false, Ordering::Release);

    if allow_frame_drain
        && WAS_OWNED.load(Ordering::Acquire)
        && HOOK_VT_OK.load(Ordering::Acquire)
        && E8_PATCHED.load(Ordering::Acquire)
    {
        for _ in 0..30 {
            if !WAS_OWNED.load(Ordering::Acquire) {
                break;
            }
            unsafe { Sleep(2) };
        }
    }

    let cave = CAVE_ADDR.load(Ordering::Acquire);
    if is_canon_ptr(cave) {
        let mut rc = RegionCache::<4>::new();
        if rc.is_readable(cave + OFF_CAVE_CB, 8) {
            unsafe {
                let slot = &*((cave + OFF_CAVE_CB) as *const AtomicUsize);
                slot.store(0, Ordering::SeqCst);
            }
        }
    }

    let base = GAME_BASE.load(Ordering::Acquire);
    if E8_PATCHED.swap(false, Ordering::AcqRel) && is_canon_ptr(base) {
        let _ = patch_text_5(base + RVA_MINIMAP_E8_UPDATE_ALT, None, &ORIG_E8_BYTES);
    }

    let orig = ORIG_VT_C8.load(Ordering::Acquire);
    if HOOK_VT_OK.swap(false, Ordering::AcqRel) && is_canon_ptr(base) && is_canon_ptr(orig) {
        let slot_addr = base + RVA_MINIMAP_VT_TICK_SLOT;
        let mut rc = RegionCache::<4>::new();
        if rc.is_readable(slot_addr, 8) {
            let mut old_prot = 0u32;
            unsafe {
                if VirtualProtect(slot_addr as *mut c_void, 8, PAGE_READWRITE, &mut old_prot) != 0 {
                    (&*(slot_addr as *const AtomicUsize)).store(orig, Ordering::SeqCst);
                    let mut tmp = 0u32;
                    VirtualProtect(slot_addr as *mut c_void, 8, old_prot, &mut tmp);
                }
            }
        }
    }

    if allow_frame_drain {
        for _ in 0..100 {
            if IN_FLIGHT.load(Ordering::Acquire) == 0 {
                break;
            }
            unsafe { Sleep(1) };
        }
        let cave = CAVE_ADDR.swap(0, Ordering::AcqRel);
        if is_canon_ptr(cave) && IN_FLIGHT.load(Ordering::Acquire) == 0 {
            unsafe {
                Sleep(15);
                let _ = VirtualFree(cave as *mut c_void, 0, MEM_RELEASE);
            }
        }
    } else {
        CAVE_ADDR.store(0, Ordering::Release);
    }

    ORIG_VT_C8.store(0, Ordering::Release);
    WAS_OWNED.store(false, Ordering::Release);
    LAST_SENT_KEY.store(u32::MAX, Ordering::Release);
}

// =========================================================================
// 6. GAME-THREAD TELEMETRY & AUTHENTIC VISIBILITY GATING
// =========================================================================

fn refresh_game_time_pause(base: usize, rc: &mut HotCache, now_wall: u64) -> bool {
    let gt = if rc.is_readable(base + RVA_GAME_TIME_MS, 4) {
        unsafe { *((base + RVA_GAME_TIME_MS) as *const u32) }
    } else {
        0
    };
    let prev = LAST_GTIME_MS.swap(gt, Ordering::Relaxed);
    if gt != prev && gt != 0 {
        LAST_GTIME_ADV_WALL_MS.store(now_wall, Ordering::Relaxed);
        false
    } else {
        let last_adv = LAST_GTIME_ADV_WALL_MS.load(Ordering::Relaxed);
        last_adv != 0 && now_wall.saturating_sub(last_adv) >= 240
    }
}

#[inline]
fn is_paused_memory(base: usize, rc: &mut HotCache) -> bool {
    if rc.is_readable(base + RVA_PAUSE_STATE_A, 8) {
        let p = unsafe { *((base + RVA_PAUSE_STATE_A) as *const usize) };
        if is_canon_ptr(p)
            && rc.is_readable(p + 1, 1)
            && (unsafe { *((p + 1) as *const u8) } & 1) != 0
        {
            return true;
        }
    }
    if rc.is_readable(base + RVA_PAUSE_STATE_B, 8) {
        let p = unsafe { *((base + RVA_PAUSE_STATE_B) as *const usize) };
        if is_canon_ptr(p)
            && rc.is_readable(p + 0x10, 4)
            && unsafe { *((p + 0x10) as *const u32) } == 4
        {
            return true;
        }
    }
    false
}

#[inline]
fn is_bigmap_open(base: usize, rc: &mut HotCache) -> bool {
    if !rc.is_readable(base + RVA_BIGMAP_STATE, 8) {
        return false;
    }
    let ptr = unsafe { *((base + RVA_BIGMAP_STATE) as *const usize) };
    if !is_canon_ptr(ptr) || !rc.is_readable(ptr, 0x68) {
        return false;
    }
    unsafe { *((ptr + 0x20) as *const u16) != 0 || *((ptr + 0x60) as *const u64) != 0 }
}

#[inline]
fn is_hud_hidden_globally(base: usize, rc: &mut HotCache) -> bool {
    if rc.is_readable(base + RVA_IS_HUD_HIDDEN, 1)
        && unsafe { *((base + RVA_IS_HUD_HIDDEN) as *const u8) } != 0
    {
        return true;
    }
    if rc.is_readable(base + RVA_HUD_SUPPRESS_A, 2) {
        let a = unsafe { *((base + RVA_HUD_SUPPRESS_A) as *const u8) };
        let b = unsafe { *((base + RVA_HUD_SUPPRESS_B) as *const u8) };
        if a != 0 || b != 0 {
            return true;
        }
    }
    false
}

fn is_shop_menu_open(base: usize, rc: &mut HotCache) -> bool {
    if !rc.is_readable(base + RVA_UI_HUD_MGR, 8) {
        return false;
    }
    let mgr = unsafe { *((base + RVA_UI_HUD_MGR) as *const usize) };
    if !is_valid_heap_ptr(mgr, base) || !rc.is_readable(mgr + 0x20, 0x10) {
        return false;
    }
    let data = unsafe { *((mgr + 0x20) as *const usize) };
    let count = unsafe { *((mgr + 0x28) as *const u16) } as usize;
    if count == 0
        || count > 2048
        || !is_valid_heap_ptr(data, base)
        || !rc.is_readable(data, count * 16)
    {
        return false;
    }
    let mut lo = 0usize;
    let mut hi = count;
    while lo < hi {
        let mid = lo + ((hi - lo) >> 1);
        let h = unsafe { *((data + mid * 16) as *const u32) };
        if h < HUD_SHOP_MENU {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    if lo >= count {
        return false;
    }
    let entry = data + lo * 16;
    if unsafe { *(entry as *const u32) } != HUD_SHOP_MENU {
        return false;
    }
    let comp = unsafe { *((entry + 0x08) as *const usize) };
    if !is_valid_heap_ptr(comp, base) || !rc.is_readable(comp, 0x40) {
        return false;
    }
    let vtbl = unsafe { *(comp as *const usize) };
    if !is_valid_image_vtbl(vtbl, base) || !rc.is_readable(vtbl + 0x28, 8) {
        return false;
    }
    if unsafe { *((vtbl + 0x28) as *const usize) } != base + RVA_HUD_STD_STATE_VFN {
        return false;
    }
    unsafe { *((comp + 0x3A) as *const u8) == 2 }
}

unsafe fn find_active_player_vehicle(
    base: usize,
    ped: usize,
    rc: &mut HotCache,
) -> (usize, bool) {
    let g_veh = if rc.is_readable(base + RVA_G_PLAYER_VEHICLE, 8) {
        let vg = unsafe { *((base + RVA_G_PLAYER_VEHICLE) as *const usize) };
        if is_valid_vehicle_ptr(vg, rc) { vg } else { 0 }
    } else {
        0
    };

    if !is_canon_ptr(ped) || !rc.is_readable(ped, 0xA0) {
        return (0, false);
    }
    let ped_handle = unsafe { *((ped + 0x9C) as *const u32) };
    if (ped_handle & 0x3E_0000) != 0x6_0000 {
        return (0, false);
    }

    let get_vc: unsafe extern "C" fn(u32) -> usize =
        unsafe { std::mem::transmute(base + RVA_GET_PED_VEHICLE_COMP) };
    let comp = prof!(8, unsafe { get_vc(ped_handle) });
    if is_canon_ptr(comp) && rc.is_readable(comp, 0x8A0) {
        let flags = unsafe { *((comp + 0x10) as *const u8) };
        if (flags & 0x20) != 0 {
            let v1 = unsafe { *((comp + 0x580) as *const usize) };
            if is_valid_vehicle_ptr(v1, rc) {
                return (v1, v1 != g_veh);
            }
            let v2 = unsafe { *((comp + 0x898) as *const usize) };
            if is_valid_vehicle_ptr(v2, rc) {
                return (v2, v2 != g_veh);
            }
            if g_veh != 0 {
                return (g_veh, false);
            }
        }
    }

    let get_held: unsafe extern "C" fn(u32) -> usize =
        unsafe { std::mem::transmute(base + RVA_GET_HELD_OBJECT) };
    let held = prof!(9, unsafe { get_held(ped_handle) });
    if is_valid_vehicle_ptr(held, rc) {
        return (held, held != g_veh);
    }
    (0, false)
}

unsafe fn read_vehicle_speed_mps(veh: usize, rc: &mut HotCache) -> Option<f32> {
    if !rc.is_readable(veh + 0x38, 8) {
        return None;
    }
    let ph_inst = unsafe { *((veh + 0x38) as *const usize) };
    if !is_canon_ptr(ph_inst) || !rc.is_readable(ph_inst, 0x38) {
        return None;
    }
    let flags = unsafe { *((ph_inst + 0x1A) as *const u8) };
    if (flags & 0x20) != 0 {
        return None;
    }
    let col28 = unsafe { *((ph_inst + 0x28) as *const usize) };
    let (col, off) = if is_canon_ptr(col28) && rc.is_readable(col28, 0xB0) {
        (col28, 0x80usize)
    } else {
        let col20 = unsafe { *((ph_inst + 0x20) as *const usize) };
        if is_canon_ptr(col20) && rc.is_readable(col20, 0x100) {
            (col20, 0xD0usize)
        } else {
            return None;
        }
    };
    let lv = unsafe { *((col + off) as *const [f32; 3]) };
    if !lv[0].is_finite() || !lv[1].is_finite() || !lv[2].is_finite() {
        return None;
    }
    let spd = (lv[0] * lv[0] + lv[1] * lv[1] + lv[2] * lv[2]).sqrt();
    if !spd.is_finite() {
        None
    } else if spd < REST_DEADZONE_MPS {
        Some(0.0)
    } else {
        Some(spd)
    }
}

static LAST_TICK_QPC: AtomicU64 = AtomicU64::new(0);

unsafe fn tick_on_game_thread(base: usize, rc: &mut HotCache) {
    // PERF FIX: run the full telemetry pass at most ~125 times/s, even if the
    // minimap tick fires more often (high refresh rates / multiple calls per frame).
    let now_q = qpc_now();
    let min_dt = qpc_freq() / 125;
    if now_q.wrapping_sub(LAST_TICK_QPC.load(Ordering::Relaxed)) < min_dt {
        return;
    }
    LAST_TICK_QPC.store(now_q, Ordering::Relaxed);

    let now_wall = unsafe { GetTickCount64() };
    LAST_MAIN_TICK_MS.store(now_wall, Ordering::Release);

    let time_paused = refresh_game_time_pause(base, rc, now_wall);

    if prof!(0, time_paused
        || is_paused_memory(base, rc)
        || is_bigmap_open(base, rc)
        || is_hud_hidden_globally(base, rc)
        || is_shop_menu_open(base, rc))
    {
        HUD_OK.store(false, Ordering::Release);
        return;
    }

    if !rc.is_readable(base + RVA_LOCAL_PLAYER_PED_PTR, 8) {
        HUD_OK.store(false, Ordering::Release);
        return;
    }
    let ped = unsafe { *((base + RVA_LOCAL_PLAYER_PED_PTR) as *const usize) };
    let (veh, used_held) = prof!(1, unsafe { find_active_player_vehicle(base, ped, rc) });
    if veh == 0 || unsafe { is_aircraft_veh(veh) } {
        USED_HELD_OBJ.store(false, Ordering::Release);
        HUD_OK.store(false, Ordering::Release);
        return;
    }

    let ped_se = prof!(2, unsafe { entity_to_guid(base, ped, rc) });
    if !ped_se.valid() || prof!(3, unsafe { is_entity_dead(ped_se) }) {
        HUD_OK.store(false, Ordering::Release);
        return;
    }

    if !prof!(4, unsafe { is_gameplay_cam_rendering() }) || prof!(5, unsafe { is_in_transition() }) {
        HUD_OK.store(false, Ordering::Release);
        return;
    }

    let tick_n = TICK_COUNTER.fetch_add(1, Ordering::Relaxed);
    if tick_n % 4 == 0 {
        if let Some(r) = prof!(6, unsafe { call_raw(NATIVE_IS_RADAR_HIDDEN, &[], 1) }) {
            RADAR_HIDDEN_CACHED.store((r[0] & 0xFF) != 0, Ordering::Release);
        }
    }
    if RADAR_HIDDEN_CACHED.load(Ordering::Acquire) {
        HUD_OK.store(false, Ordering::Release);
        return;
    }

    if tick_n % 8 == 0 {
        let need_fallback = if rc.is_readable(base + RVA_MEASUREMENT_SYSTEM, 4) {
            let v = unsafe { *((base + RVA_MEASUREMENT_SYSTEM) as *const i32) };
            v != 1 && v != 2
        } else {
            true
        };
        if need_fallback {
            if let Some(r) = unsafe { call_raw(NATIVE_SHOULD_USE_METRIC, &[], 1) } {
                LAST_NATIVE_METRIC.store((r[0] & 0xFF) != 0, Ordering::Release);
            }
        }
    }

    let Some(speed_mps) = prof!(7, unsafe { read_vehicle_speed_mps(veh, rc) }) else {
        HUD_OK.store(false, Ordering::Release);
        return;
    };

    USED_HELD_OBJ.store(used_held, Ordering::Release);
    SPEED_MPS_BITS.store(speed_mps.to_bits(), Ordering::Release);
    HUD_OK.store(true, Ordering::Release);
}
