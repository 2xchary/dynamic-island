// How busy the laptop is: processor, memory and battery, asked straight from Windows.
// These calls are instant and cheap, so no extra thread is needed.

use crate::win::lookup;
use std::collections::VecDeque;
use std::mem::{size_of, zeroed};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Once;
use std::time::Instant;

/// Seconds of processor history kept for the graph.
pub const HISTORY: usize = 60;

#[repr(C)]
struct MemoryStatus {
    length: u32,
    load: u32, // percent in use
    total_physical: u64,
    available_physical: u64,
    rest: [u64; 5],
}

#[repr(C)]
struct PowerStatus {
    line: u8, // 1 = plugged in
    flag: u8, // 8 = charging, 128 = no battery
    percent: u8,
    saver: u8,
    life: u32,
    full_life: u32,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetSystemTimes(idle: *mut [u32; 2], kernel: *mut [u32; 2], user: *mut [u32; 2]) -> i32;
    fn GlobalMemoryStatusEx(status: *mut MemoryStatus) -> i32;
    fn GetTickCount64() -> u64;
    fn GetSystemPowerStatus(status: *mut PowerStatus) -> i32;
}

#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);

#[repr(C)]
struct Subscribe {
    callback: unsafe extern "system" fn(*const u8, u32, *const u8) -> u32,
    context: *const u8,
}

/// GUID_ENERGY_SAVER_STATUS, Windows 11's newer setting: 0 off, 1 or 2 on. Unlike the older flag
/// it also covers energy saver while plugged in.
const ENERGY_SAVER: Guid = Guid(0x550E_8400, 0xE29B, 0x41D4, [0xA7, 0x16, 0x44, 0x66, 0x55, 0x44, 0x00, 0x00]);
static SAVER: AtomicU32 = AtomicU32::new(u32::MAX); // not heard yet
static LISTEN: Once = Once::new();

/// Windows calls this once straight away, then whenever energy saver changes.
unsafe extern "system" fn saver_changed(_context: *const u8, kind: u32, setting: *const u8) -> u32 {
    // a 16-byte GUID, a 4-byte length, then the value
    if kind == 0x8013 && !setting.is_null() && (setting.add(16) as *const u32).read_unaligned() >= 4 {
        SAVER.store((setting.add(20) as *const u32).read_unaligned(), Ordering::Relaxed);
    }
    0
}

/// Starts listening, once. Where Windows does not know the setting, the older flag still works.
fn listen() {
    LISTEN.call_once(|| unsafe {
        type Register = unsafe extern "system" fn(*const Guid, u32, *const Subscribe, *mut isize) -> u32;
        let address = lookup("powrprof.dll", b"PowerSettingRegisterNotification\0");
        if address.is_null() {
            return;
        }
        let register: Register = std::mem::transmute(address);
        let subscribe = Box::leak(Box::new(Subscribe { callback: saver_changed, context: std::ptr::null() })); // kept for good
        let mut handle = 0;
        register(&ENERGY_SAVER, 2, subscribe, &mut handle); // 2 = by callback
    });
}

#[derive(Clone, Copy)]
pub struct Battery {
    pub percent: u8,
    pub plugged: bool,
    pub charging: bool,
}

#[derive(Default)]
pub struct Stats {
    pub cpu: Option<f32>, // 0..1, None until two readings exist
    pub history: VecDeque<f32>,
    pub ram: Option<f32>, // 0..1
    pub battery: Option<Battery>,
    pub saver: bool, // battery saver (energy saver) is on
    pub pretend_saver: bool, // for testing
    pub uptime: u64, // minutes since Windows last started, sleep included
    pub pretend_uptime: Option<u64>, // for testing
    last: Option<(u64, u64)>, // idle and total processor time so far
    read_at: Option<Instant>,
}

/// What Windows last said about energy saver, if it has said anything (for --system-print).
pub fn saver_heard() -> Option<u32> {
    Some(SAVER.load(Ordering::Relaxed)).filter(|v| *v != u32::MAX)
}

impl Stats {
    /// Reads again if a second has passed. Returns true if it did.
    pub fn update(&mut self) -> bool {
        if self.read_at.is_some_and(|t| t.elapsed().as_secs_f32() < 1.0) {
            return false;
        }
        self.read_at = Some(Instant::now());
        self.uptime = self.pretend_uptime.unwrap_or_else(|| unsafe { GetTickCount64() } / 60_000);
        unsafe {
            let whole = |t: [u32; 2]| (t[1] as u64) << 32 | t[0] as u64;
            let (mut idle, mut kernel, mut user) = ([0; 2], [0; 2], [0; 2]);
            if GetSystemTimes(&mut idle, &mut kernel, &mut user) != 0 {
                let now = (whole(idle), whole(kernel) + whole(user)); // kernel time includes idle
                if let Some(before) = self.last {
                    let total = now.1.saturating_sub(before.1);
                    if total > 0 {
                        let busy = 1.0 - now.0.saturating_sub(before.0) as f32 / total as f32;
                        let busy = busy.clamp(0.0, 1.0);
                        self.cpu = Some(busy);
                        self.history.push_back(busy);
                        if self.history.len() > HISTORY {
                            self.history.pop_front();
                        }
                    }
                }
                self.last = Some(now);
            }

            let mut memory: MemoryStatus = zeroed();
            memory.length = size_of::<MemoryStatus>() as u32;
            self.ram = (GlobalMemoryStatusEx(&mut memory) != 0).then(|| memory.load as f32 / 100.0);

            listen();
            let mut power: PowerStatus = zeroed();
            let read = GetSystemPowerStatus(&mut power) != 0;
            self.saver = self.pretend_saver || matches!(SAVER.load(Ordering::Relaxed), 1 | 2) || (read && power.saver == 1);
            self.battery = (read && power.flag & 128 == 0 && power.percent <= 100).then(|| Battery {
                percent: power.percent,
                plugged: power.line == 1,
                charging: power.flag & 8 != 0,
            });
        }
        true
    }
}
