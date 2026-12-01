// What only the Gaming page needs: how busy the graphics chip is, and which Omen
// performance mode HP last noted. A small helper process reads both, and it only exists
// while that page is on screen, so the resting island pays nothing for it.
//
// Graphics: Windows' own "GPU Engine" counters, added up the way Task Manager does it.
// Omen mode: HP offers no way to ask, so this reads the mode from the notes (logs) that
// OMEN Gaming Hub writes. It is the last mode HP noted, so it is shown with its age.

use std::ffi::c_void;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use crate::win::{local_time, wide};

#[derive(Clone, Copy, PartialEq, Default)]
pub struct Reading {
    pub gpu: Option<f32>,                   // 0..1, the busiest part of either graphics chip
    pub mode: Option<(&'static str, u64)>,  // name, and how many minutes ago HP noted it
    pub looked: bool,                       // the notes have been read at least once
}

struct Helper {
    process: Option<Child>,
    latest: Arc<Mutex<Reading>>,
}

#[derive(Default)]
pub struct Game {
    pub now: Reading,
    helper: Option<Helper>,
}

impl Game {
    pub fn running(&self) -> bool {
        self.helper.is_some()
    }

    /// Starts or stops the reading. Returns true if there is something new to draw.
    pub fn update(&mut self, wanted: bool) -> bool {
        if !wanted {
            if let Some(Helper { process: Some(mut process), .. }) = self.helper.take() {
                let _ = process.kill();
                let _ = process.wait();
                self.now.gpu = None; // the mode stays: it is still the last one noted
            }
            return false;
        }
        let helper = self.helper.get_or_insert_with(start);
        let latest = helper.latest.lock().map(|r| *r).unwrap_or_default();
        let new = latest.looked && latest != self.now;
        if new {
            self.now = latest;
        }
        new
    }
}

/// A second copy of the island that only reads, so that everything the counters load
/// is given back to Windows the moment the page is left.
fn start() -> Helper {
    let latest: Arc<Mutex<Reading>> = Default::default();
    let process = std::env::current_exe().ok().and_then(|exe| {
        Command::new(exe).arg("--game-feed").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()
    });
    let mut process = process;
    if let Some(output) = process.as_mut().and_then(|p| p.stdout.take()) {
        let latest = latest.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if let (Some(reading), Ok(mut out)) = (from_line(&line), latest.lock()) {
                    *out = reading;
                }
            }
        });
    }
    Helper { process, latest }
}

/// "0.14 Performance 113": graphics load (-1 = not yet), mode (- = none), its age in minutes.
fn from_line(line: &str) -> Option<Reading> {
    let mut words = line.split(' ');
    let gpu: f32 = words.next()?.parse().ok()?;
    let name = match words.next()? {
        "Eco" => Some("Eco"),
        "Balanced" => Some("Balanced"),
        "Performance" => Some("Performance"),
        "-" => None,
        _ => Some("other"),
    };
    let minutes = words.next()?.parse().ok()?;
    Some(Reading { gpu: (gpu >= 0.0).then_some(gpu), mode: name.map(|n| (n, minutes)), looked: true })
}

/// What the helper does: one line a second until the island stops listening.
pub fn feed() {
    let mut notes = Notes::default();
    let mut counters = Counters::open();
    let mut gpu = None;
    let mut out = std::io::stdout();
    for second in 0u64.. {
        if second % 10 == 0 {
            notes.read();
        }
        let (name, minutes) = notes.mode().unwrap_or(("-", 0));
        // writing fails once the island has gone, and then this ends too
        if writeln!(out, "{} {name} {minutes}", gpu.unwrap_or(-1.0)).and_then(|_| out.flush()).is_err() {
            return;
        }
        std::thread::sleep(Duration::from_secs(1));
        gpu = counters.as_mut().and_then(Counters::busiest);
    }
}
// ---- graphics counters (pdh.dll, loaded only while needed) ----

#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryW(name: *const u16) -> isize;
    fn GetProcAddress(module: isize, name: *const u8) -> *const c_void;
    fn FreeLibrary(module: isize) -> i32;
}

#[repr(C)]
struct Item {
    name: *const u16,
    status: u32,
    value: f64,
}

type OpenQuery = unsafe extern "system" fn(*const u16, usize, *mut isize) -> u32;
type AddCounter = unsafe extern "system" fn(isize, *const u16, usize, *mut isize) -> u32;
type Collect = unsafe extern "system" fn(isize) -> u32;
type CounterArray = unsafe extern "system" fn(isize, u32, *mut u32, *mut u32, *mut u64) -> u32;
type CloseQuery = unsafe extern "system" fn(isize) -> u32;

struct Counters {
    library: isize,
    query: isize,
    counter: isize,
    collect: Collect,
    array: CounterArray,
    close: CloseQuery,
}

impl Counters {
    fn open() -> Option<Counters> {
        unsafe {
            let library = LoadLibraryW(wide("pdh.dll").as_ptr());
            if library == 0 {
                return None;
            }
            let find = |name: &[u8]| {
                let address = GetProcAddress(library, name.as_ptr());
                (!address.is_null()).then_some(address)
            };
            let open: OpenQuery = std::mem::transmute(find(b"PdhOpenQueryW\0")?);
            let add: AddCounter = std::mem::transmute(find(b"PdhAddEnglishCounterW\0")?);
            let mut counters = Counters {
                library,
                query: 0,
                counter: 0,
                collect: std::mem::transmute::<*const c_void, Collect>(find(b"PdhCollectQueryData\0")?),
                array: std::mem::transmute::<*const c_void, CounterArray>(find(b"PdhGetFormattedCounterArrayW\0")?),
                close: std::mem::transmute::<*const c_void, CloseQuery>(find(b"PdhCloseQuery\0")?),
            };
            let path = wide("\\GPU Engine(*)\\Utilization Percentage");
            if open(std::ptr::null(), 0, &mut counters.query) != 0 || add(counters.query, path.as_ptr(), 0, &mut counters.counter) != 0 {
                return None;
            }
            (counters.collect)(counters.query); // a percentage needs two samples
            Some(counters)
        }
    }

    /// Adds up every program's share of each engine, then takes the busiest engine.
    fn busiest(&mut self) -> Option<f32> {
        unsafe {
            if (self.collect)(self.query) != 0 {
                return None;
            }
            let (mut bytes, mut count) = (0u32, 0u32);
            const DOUBLE: u32 = 0x200;
            (self.array)(self.counter, DOUBLE, &mut bytes, &mut count, std::ptr::null_mut());
            if bytes == 0 {
                return None;
            }
            let mut buffer = vec![0u64; (bytes as usize).div_ceil(8)];
            if (self.array)(self.counter, DOUBLE, &mut bytes, &mut count, buffer.as_mut_ptr()) != 0 {
                return None;
            }
            let items = std::slice::from_raw_parts(buffer.as_ptr() as *const Item, count as usize);
            let mut engines: Vec<(Vec<u16>, f64)> = Vec::new();
            let mut any = false;
            for item in items {
                if item.status > 1 {
                    continue;
                }
                any = true;
                if item.value <= 0.0 {
                    continue;
                }
                let mut length = 0;
                while *item.name.add(length) != 0 {
                    length += 1;
                }
                // "pid_12_luid_..._phys_0_eng_3_engtype_3D": from "luid" on names the engine
                let name = std::slice::from_raw_parts(item.name, length);
                let from = name.windows(4).position(|w| w == [108, 117, 105, 100]).unwrap_or(0);
                let engine = &name[from..];
                match engines.iter_mut().find(|e| e.0 == engine) {
                    Some(e) => e.1 += item.value,
                    None => engines.push((engine.to_vec(), item.value)),
                }
            }
            any.then(|| (engines.iter().fold(0.0f64, |most, e| most.max(e.1)) / 100.0).clamp(0.0, 1.0) as f32)
        }
    }
}

impl Drop for Counters {
    fn drop(&mut self) {
        unsafe {
            if self.query != 0 {
                (self.close)(self.query);
            }
            FreeLibrary(self.library);
        }
    }
}

// ---- the Omen mode, from OMEN Gaming Hub's notes ----

#[derive(Default)]
struct Notes {
    seen: Vec<(PathBuf, u64)>,               // how much of each file has been read
    latest: Option<(String, &'static str)>, // "2026-11-26 23:13" and the mode
}

fn folder() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")?;
    Some(Path::new(&local).join("Packages").join("AD2F1837.OMENCommandCenter_v10z8vjag6ke6").join("LocalCache").join("Local").join("HPOMEN"))
}

impl Notes {
    fn read(&mut self) {
        let Some(entries) = folder().and_then(|f| std::fs::read_dir(f).ok()) else { return };
        let mut files: Vec<(SystemTime, PathBuf, u64)> = entries
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().into_string().ok()?;
                let ours = (name.starts_with("HPOMEN_2") || name.starts_with("HPOMENBG_2")) && name.ends_with(".log");
                // the folder listing can lag behind a file that is still being written
                let facts = std::fs::metadata(e.path()).ok()?;
                ours.then(|| Some((facts.modified().ok()?, e.path(), facts.len())))?
            })
            .collect();
        files.sort_by(|a, b| b.0.cmp(&a.0));
        // the newest few of each kind are enough
        for (_, path, length) in files.into_iter().take(8) {
            let from = match self.seen.iter().find(|s| s.0 == path) {
                Some(s) if s.1 == length => continue,
                Some(s) if s.1 < length => s.1,
                _ => 0,
            };
            if let Some(found) = last_mode(&path, from, length) {
                if self.latest.as_ref().is_none_or(|latest| found.0 >= latest.0) {
                    self.latest = Some(found);
                }
            }
            self.seen.retain(|s| s.0 != path);
            self.seen.push((path, length));
        }
    }

    fn mode(&self) -> Option<(&'static str, u64)> {
        let (when, name) = self.latest.as_ref()?;
        let number = |at: usize, long: usize| when.get(at..at + long)?.parse::<i64>().ok();
        let then = minutes(number(0, 4)?, number(5, 2)?, number(8, 2)?, number(11, 2)?, number(14, 2)?);
        let now = local_time();
        let now = minutes(now.year as i64, now.month as i64, now.day as i64, now.hour as i64, now.minute as i64);
        Some((name, (now - then).max(0) as u64))
    }
}

/// Minutes on one running count, so two clock readings can be subtracted.
fn minutes(year: i64, month: i64, day: i64, hour: i64, minute: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let month = (month + 9) % 12; // March first, so the leap day comes last
    let days = year * 365 + year / 4 - year / 100 + year / 400 + (month * 153 + 2) / 5 + day;
    (days * 24 + hour) * 60 + minute
}

/// The last line between `from` and `end` that names a mode. Reads backwards in small
/// pieces, so a large file never sits in memory.
fn last_mode(path: &Path, from: u64, mut end: u64) -> Option<(String, &'static str)> {
    let mut file = File::open(path).ok()?;
    let mut piece = vec![0u8; 64 * 1024];
    while end > from {
        let start = end.saturating_sub(piece.len() as u64).max(from);
        let bytes = &mut piece[..(end - start) as usize];
        file.seek(SeekFrom::Start(start)).ok()?;
        file.read_exact(bytes).ok()?;
        // the first line of a piece is usually cut in half: leave it for the next piece
        let whole = if start == from { 0 } else { bytes.iter().position(|&b| b == b'\n').map_or(0, |i| i + 1) };
        let text = String::from_utf8_lossy(&bytes[whole..]);
        if let Some(found) = text.lines().rev().find_map(mode_in) {
            return Some(found);
        }
        end = if whole > 0 { start + whole as u64 } else { start };
    }
    None
}

fn mode_in(line: &str) -> Option<(String, &'static str)> {
    const AFTER: [&str; 4] = [
        "RestoreStorageSettings - Mode = ",
        "GetInnerPerformanceMode(), result=",
        "PerformanceControl_Get_Mode , mode=",
        "PerformanceControl_Get_Mode_Text , mode=",
    ];
    let word = |rest: &str| rest.split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or("").to_string();
    let code = AFTER.iter().find_map(|a| line.split_once(a).map(|(_, rest)| word(rest))).or_else(|| {
        // a change being saved is written as a number
        let (_, rest) = line.split_once("\\PerformanceControl :: Key = Mode")?;
        if !line.contains("SetValue") {
            return None;
        }
        Some(match word(rest.split_once("value = ")?.1).as_str() {
            "48" => "L2".into(),
            "49" => "L7".into(),
            "256" => "Eco".into(),
            other => other.to_string(),
        })
    })?;
    // HP's own screen calls these Eco, Balanced and Performance; others were never seen named
    let name = match code.as_str() {
        "Eco" => "Eco",
        "L2" => "Balanced",
        "L7" => "Performance",
        _ => "other",
    };
    let when = line.get(..16).filter(|w| w.starts_with("20"))?;
    Some((when.to_string(), name))
}
