// How busy the laptop is: processor, memory and battery, asked straight from Windows.
// These calls are instant and cheap, so no extra thread is needed.

use std::collections::VecDeque;
use std::mem::{size_of, zeroed};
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
    pub uptime: u64, // minutes since Windows last started, sleep included
    pub pretend_uptime: Option<u64>, // for testing
    last: Option<(u64, u64)>, // idle and total processor time so far
    read_at: Option<Instant>,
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

            let mut power: PowerStatus = zeroed();
            self.battery = (GetSystemPowerStatus(&mut power) != 0 && power.flag & 128 == 0 && power.percent <= 100).then(|| Battery {
                percent: power.percent,
                plugged: power.line == 1,
                charging: power.flag & 8 != 0,
            });
        }
        true
    }
}
