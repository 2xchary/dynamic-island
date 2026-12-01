// Brief messages on the small bar: the charger, a low battery, Claude finishing or needing you,
// and what is slowing the laptop down. Nothing is kept or written anywhere.

use crate::canvas::Rgb;
use crate::system::Battery;
use std::collections::HashMap;
use std::time::{Duration, Instant};

const SHOWN_FOR: Duration = Duration::from_secs(5);
/// An alert that had to wait this long (the island was open) is old news.
const STALE: Duration = Duration::from_secs(60);
const SETTLED: Duration = Duration::from_secs(2);

const GREEN: Rgb = (0x6C, 0xD9, 0x8B);
const YELLOW: Rgb = (0xFF, 0xC2, 0x4A);
const RED: Rgb = (0xFF, 0x6B, 0x6B);

#[derive(Clone, Debug, PartialEq)]
pub struct Alert {
    pub text: String,
    pub tone: Rgb,
    weight: u8, // the heaviest waiting alert goes first
}

fn alert(weight: u8, tone: Rgb, text: impl Into<String>) -> Alert {
    Alert { text: text.into(), tone, weight }
}

/// One message at a time; the rest wait their turn.
#[derive(Default)]
pub struct Alerts {
    waiting: Vec<(Alert, Instant)>,
    showing: Option<(Alert, Instant)>,
    battery: Power,
    claude: Claude,
    slow: Slow,
}

impl Alerts {
    pub fn add(&mut self, alert: Alert, now: Instant) {
        if !self.waiting.iter().any(|(a, _)| *a == alert) {
            self.waiting.push((alert, now));
        }
    }

    /// For testing: says these words.
    pub fn say(&mut self, text: String, now: Instant) {
        self.add(alert(9, YELLOW, text), now);
    }

    pub fn showing(&self) -> Option<&Alert> {
        self.showing.as_ref().map(|(a, _)| a)
    }

    /// Moves time on. `free` = the small bar is in view, so something can be said. True if the message changed.
    pub fn tick(&mut self, now: Instant, free: bool) -> bool {
        self.waiting.retain(|(_, since)| now.saturating_duration_since(*since) < STALE);
        let over = self.showing.as_ref().is_some_and(|(_, since)| !free || now.saturating_duration_since(*since) >= SHOWN_FOR);
        if over {
            self.showing = None;
        }
        if self.showing.is_none() && free && !self.waiting.is_empty() {
            let next = (0..self.waiting.len()).rev().max_by_key(|&i| self.waiting[i].0.weight).unwrap_or(0);
            self.showing = Some((self.waiting.remove(next).0, now));
            return true;
        }
        over
    }

    pub fn power(&mut self, battery: Option<Battery>, now: Instant) {
        if let Some(found) = battery.and_then(|b| self.battery.look(b, now)) {
            self.add(found, now);
        }
    }

    /// `counts`: sessions working, needing you, done. None while Claude is switched off.
    pub fn claude(&mut self, counts: Option<[usize; 3]>, now: Instant) {
        let Some(counts) = counts else {
            self.claude = Claude::default();
            return;
        };
        if let Some(found) = self.claude.look(counts, now) {
            self.add(found, now);
        }
    }

    pub fn load(&mut self, cpu: Option<f32>, ram: Option<f32>, now: Instant) {
        for found in self.slow.look(cpu.unwrap_or(0.0), ram.unwrap_or(0.0), now, read_apps) {
            self.add(found, now);
        }
    }
}

// ---------------------------------------------------------------- the charger and the battery

#[derive(Default)]
struct Power {
    plugged: Option<bool>, // as last accepted, None before the first reading
    other_since: Option<Instant>, // a loose plug must hold for a moment before it counts
    said: u8, // the lowest level already said since it was last plugged in
}

impl Power {
    fn look(&mut self, b: Battery, now: Instant) -> Option<Alert> {
        let level = [5, 10, 20].into_iter().find(|&l| b.percent <= l).unwrap_or(100);
        let Some(plugged) = self.plugged else {
            (self.plugged, self.said) = (Some(b.plugged), level); // the first reading is not news
            return None;
        };
        if b.plugged != plugged {
            let since = *self.other_since.get_or_insert(now);
            if now.saturating_duration_since(since) < SETTLED {
                return None;
            }
            (self.plugged, self.other_since) = (Some(b.plugged), None);
            if b.plugged {
                self.said = 100;
                return Some(alert(1, GREEN, if b.percent >= 100 { "Plugged in, full".into() } else { format!("Plugged in \u{00B7} {}%", b.percent) }));
            }
            self.said = level; // the message below says the level already
            return Some(alert(1, if level < 100 { YELLOW } else { (0xFF, 0xFF, 0xFF) }, format!("On battery \u{00B7} {}%", b.percent)));
        }
        self.other_since = None;
        if !b.plugged && level < self.said {
            self.said = level;
            return Some(alert(4, if level <= 10 { RED } else { YELLOW }, format!("Battery low \u{00B7} {}%", b.percent)));
        }
        None
    }
}

// ---------------------------------------------------------------- Claude

#[derive(Default)]
struct Claude {
    last: Option<[usize; 3]>, // as last accepted
    new: Option<([usize; 3], Instant)>, // holds still for a moment first: between steps Claude can look done
}

impl Claude {
    fn look(&mut self, counts: [usize; 3], now: Instant) -> Option<Alert> {
        let Some(last) = self.last else {
            self.last = Some(counts);
            return None;
        };
        if counts == last {
            self.new = None;
            return None;
        }
        match self.new {
            Some((seen, since)) if seen == counts => {
                if now.saturating_duration_since(since) < SETTLED {
                    return None;
                }
            }
            _ => {
                self.new = Some((counts, now));
                return None;
            }
        }
        (self.last, self.new) = (Some(counts), None);
        if counts[1] > last[1] {
            return Some(alert(3, YELLOW, "Claude needs you"));
        }
        // fewer at work: one finished (or a chat in the Claude window did, which is never counted as done)
        let finished = counts[0] < last[0] && (counts[2] > last[2] || counts[0] + counts[1] == 0);
        finished.then(|| alert(2, GREEN, "Claude is done"))
    }
}

// ---------------------------------------------------------------- what is slowing it down

const BUSY: f32 = 0.9;
const BUSY_FOR: Duration = Duration::from_secs(30);
const COMPARE_FROM: Duration = Duration::from_secs(25);
const AGAIN_AFTER: Duration = Duration::from_secs(15 * 60);

/// An app's processor time (in 100 ns steps) and memory (bytes), all its processes together.
pub type Apps = HashMap<String, (u64, u64)>;

#[derive(Default)]
struct Slow {
    looked: Option<Instant>,
    cpu_since: Option<Instant>,
    ram_since: Option<Instant>,
    before: Option<(Apps, Instant)>,
    cpu_said: Option<Instant>,
    ram_said: Option<Instant>,
    cpu_quiet: bool, // already said, and it has not calmed down since
    ram_quiet: bool,
}

impl Slow {
    fn look(&mut self, cpu: f32, ram: f32, now: Instant, read: impl Fn() -> Apps) -> Vec<Alert> {
        // readings come every second; after a gap (sleep, a full-screen game) counting starts over
        if self.looked.is_some_and(|t| now.saturating_duration_since(t) > Duration::from_secs(4)) {
            (self.cpu_since, self.ram_since, self.before) = (None, None, None);
        }
        self.looked = Some(now);
        let mut found = Vec::new();

        let rested = |t: Option<Instant>| t.is_none_or(|t| now.saturating_duration_since(t) >= AGAIN_AFTER);
        if cpu < 0.7 {
            self.cpu_quiet = false;
        }
        // once it has begun to count, a small dip does not start it over
        let busy = |since: Option<Instant>| if since.is_some() { BUSY - 0.05 } else { BUSY };
        if cpu < busy(self.cpu_since) || self.cpu_quiet || !rested(self.cpu_said) {
            (self.cpu_since, self.before) = (None, None);
        } else {
            let lasted = now.saturating_duration_since(*self.cpu_since.get_or_insert(now));
            if lasted >= COMPARE_FROM && self.before.is_none() {
                self.before = Some((read(), now));
            }
            if lasted >= BUSY_FOR {
                if let Some((before, at)) = self.before.take() {
                    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
                    let whole = now.saturating_duration_since(at).as_secs_f64().max(1.0) * 1e7 * cores;
                    // an app that only just started is counted from nothing
                    let used = |(name, (time, _)): (String, (u64, u64))| (time.saturating_sub(before.get(&name).map_or(0, |b| b.0)), name);
                    let top = read().into_iter().map(used).max();
                    let share = |t: u64| ((t as f64 / whole * 100.0).round() as u32).min(100);
                    found.push(alert(2, RED, match top {
                        Some((time, name)) if share(time) >= 20 => format!("CPU {}% \u{00B7} {name}", share(time)),
                        _ => format!("CPU {:.0}% \u{00B7} many apps", cpu * 100.0),
                    }));
                }
                (self.cpu_quiet, self.cpu_said, self.cpu_since) = (true, Some(now), None);
            }
        }

        if ram < 0.8 {
            self.ram_quiet = false;
        }
        if ram < busy(self.ram_since) || self.ram_quiet || !rested(self.ram_said) {
            self.ram_since = None;
        } else if now.saturating_duration_since(*self.ram_since.get_or_insert(now)) >= BUSY_FOR {
            let top = read().into_iter().map(|(name, (_, memory))| (memory, name)).max();
            found.push(alert(2, RED, match top {
                Some((memory, name)) if memory >= 1 << 30 => format!("RAM {:.1} GB \u{00B7} {name}", memory as f64 / (1u64 << 30) as f64),
                _ => format!("Memory {:.0}% full", ram * 100.0),
            }));
            (self.ram_quiet, self.ram_said, self.ram_since) = (true, Some(now), None);
        }
        found
    }
}

#[repr(C)]
struct Entry { size: u32, usage: u32, pid: u32, heap: usize, module: u32, threads: u32, parent: u32, priority: i32, flags: u32, name: [u16; 260] }
#[repr(C)]
struct Memory { size: u32, faults: u32, peak: usize, working: usize, rest: [usize; 6] }

#[link(name = "kernel32")]
extern "system" {
    fn CreateToolhelp32Snapshot(what: u32, pid: u32) -> isize;
    fn Process32FirstW(list: isize, entry: *mut Entry) -> i32;
    fn Process32NextW(list: isize, entry: *mut Entry) -> i32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
    fn GetProcessTimes(process: isize, made: *mut u64, left: *mut u64, kernel: *mut u64, user: *mut u64) -> i32;
    fn K32GetProcessMemoryInfo(process: isize, memory: *mut Memory, size: u32) -> i32;
    fn CloseHandle(handle: isize) -> i32;
}

/// "msedge.exe" as a person would say it.
fn spoken(exe: &str) -> String {
    let name = exe.strip_suffix(".exe").or_else(|| exe.strip_suffix(".EXE")).unwrap_or(exe);
    match name.to_ascii_lowercase().as_str() {
        "msedge" => return "Edge".into(),
        "msmpeng" => return "Windows Security".into(),
        "explorer" => return "File Explorer".into(),
        "vmmem" | "vmmemwsl" => return "Linux (WSL)".into(),
        _ => {}
    }
    let mut letters = name.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// Every running app Windows lets us ask about, without the island and Windows' own bookkeeping.
pub fn read_apps() -> Apps {
    let mut apps = Apps::new();
    unsafe {
        let list = CreateToolhelp32Snapshot(2, 0);
        if list == -1 {
            return apps;
        }
        let mut entry: Entry = std::mem::zeroed();
        entry.size = std::mem::size_of::<Entry>() as u32;
        let mut more = Process32FirstW(list, &mut entry);
        while more != 0 {
            let name = String::from_utf16_lossy(&entry.name[..entry.name.iter().position(|&c| c == 0).unwrap_or(0)]);
            let skip = entry.pid <= 4 || entry.pid == std::process::id() || ["Memory Compression", "Registry", "Secure System"].contains(&name.as_str());
            let process = if skip { 0 } else { OpenProcess(0x1000, 0, entry.pid) };
            if process != 0 {
                let (mut made, mut left, mut kernel, mut user) = (0, 0, 0, 0);
                let mut memory: Memory = std::mem::zeroed();
                memory.size = std::mem::size_of::<Memory>() as u32;
                GetProcessTimes(process, &mut made, &mut left, &mut kernel, &mut user);
                K32GetProcessMemoryInfo(process, &mut memory, memory.size);
                let app = apps.entry(spoken(&name)).or_default();
                (app.0, app.1) = (app.0 + kernel + user, app.1 + memory.working as u64);
                CloseHandle(process);
            }
            more = Process32NextW(list, &mut entry);
        }
        CloseHandle(list);
    }
    apps
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, seconds: f32) -> Instant {
        start + Duration::from_secs_f32(seconds)
    }
    fn battery(percent: u8, plugged: bool) -> Battery {
        Battery { percent, plugged, charging: plugged }
    }

    #[test]
    fn battery_levels_are_said_once_each_and_reset_by_the_charger() {
        let (mut p, t) = (Power::default(), Instant::now());
        assert_eq!(p.look(battery(21, false), t), None); // the first reading is never news
        let said: Vec<u8> = [20, 19, 20, 10, 9, 11, 10, 5, 4].into_iter().filter(|&n| p.look(battery(n, false), t).is_some()).collect();
        assert_eq!(said, [20, 10, 5]);
        assert!(p.look(battery(4, true), t).is_none() && p.look(battery(4, true), at(t, 3.0)).is_some());
        assert!(p.look(battery(50, true), at(t, 4.0)).is_none());
        assert!(p.look(battery(21, false), at(t, 5.0)).is_none() && p.look(battery(21, false), at(t, 8.0)).is_some());
        assert!(p.look(battery(20, false), at(t, 9.0)).is_some());
    }

    #[test]
    fn a_loose_plug_says_nothing() {
        let (mut p, t) = (Power::default(), Instant::now());
        for (i, plugged) in [true, false, true, false, true].into_iter().enumerate() {
            assert_eq!(p.look(battery(80, plugged), at(t, i as f32)), None);
        }
        assert_eq!(p.look(battery(3, true), at(t, 9.0)), None); // low, but charging
    }

    #[test]
    fn claude_says_done_and_needs_you_only_once_settled() {
        let (mut c, t) = (Claude::default(), Instant::now());
        let mut look = |counts, s| c.look(counts, at(t, s)).map(|a| a.text);
        assert_eq!(look([1, 0, 0], 0.0), None);
        assert_eq!(look([0, 0, 1], 1.0), None);
        assert_eq!(look([1, 0, 0], 2.0), None); // went straight back to work
        assert_eq!(look([0, 0, 1], 3.0), None);
        assert_eq!(look([0, 0, 1], 5.1).as_deref(), Some("Claude is done"));
        assert_eq!(look([0, 0, 1], 9.0), None);
        assert_eq!(look([0, 1, 1], 10.0), None);
        assert_eq!(look([0, 1, 1], 12.1).as_deref(), Some("Claude needs you"));
    }

    #[test]
    fn slowdown_names_the_app_after_thirty_seconds_once() {
        let (mut s, t) = (Slow::default(), Instant::now());
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as u64;
        let mut said = Vec::new();
        for i in 0..200u64 {
            let read = || Apps::from([("Chrome".into(), (i * 5_000_000 * cores, 1)), ("Idle app".into(), (9 << 40, 1))]);
            let cpu = if i == 5 { 0.5 } else { 0.99 }; // one dip starts the count again
            said.extend(s.look(cpu, 0.5, at(t, i as f32), read).into_iter().map(|a| (i, a.text)));
        }
        assert_eq!(said, [(36, "CPU 50% \u{00B7} Chrome".to_string())]);
    }

    #[test]
    fn full_memory_names_the_largest_app() {
        let (mut s, t) = (Slow::default(), Instant::now());
        let read = || Apps::from([("Big".into(), (0, 3u64 << 30)), ("Small".into(), (0, 1 << 20))]);
        let said: Vec<_> = (0..100).flat_map(|i| s.look(0.1, 0.95, at(t, i as f32), read)).map(|a| a.text).collect();
        assert_eq!(said, ["RAM 3.0 GB \u{00B7} Big"]);
    }

    #[test]
    fn alerts_wait_their_turn_and_go_stale() {
        let (mut a, t) = (Alerts::default(), Instant::now());
        a.add(alert(1, GREEN, "light"), t);
        a.add(alert(4, RED, "heavy"), t);
        assert!(!a.tick(t, false) && a.showing().is_none());
        assert!(a.tick(t, true) && a.showing().unwrap().text == "heavy");
        assert!(a.tick(at(t, 5.1), true) && a.showing().unwrap().text == "light");
        assert!(a.tick(at(t, 11.0), true) && a.showing().is_none());
        a.add(alert(1, GREEN, "old"), t);
        assert!(!a.tick(at(t, 61.0), true) && a.showing().is_none());
    }

    #[test]
    fn reading_apps_finds_some() {
        assert!(read_apps().values().any(|a| a.1 > 0));
    }
}
