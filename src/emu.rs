// What only the Play page needs: where the emulation front end is, and which
// controllers are plugged in. Read only while that page is open, so the resting island
// pays nothing for it.
//
// The drive: which emulator to look for is up to you. Documents\Island\emulator.txt holds its
// name on the first line (its program is that name with .exe) and, below it, any other files
// that mark its folder, one a line. Without that file nothing is looked for. Every drive but
// the system one is looked at, its top folder and the folders right inside it (never deeper,
// so a sleeping disk is barely woken), for those marks. The folder found is remembered in
// Documents\Island\emulation.txt; a path written there by hand is used first.
// Looking happens on its own thread, since a disk spinning up can take seconds.
//
// The controllers: Windows' raw input list, kept to game pads and joysticks, named by what
// each one says it is. A keyboard that also offers a "game controller" part (some do) is left
// out. One of them is yours: click it once and it is remembered in
// Documents\Island\controller.txt, one line per way it connects. Over Bluetooth a controller
// has an address of its own, so that is what is kept ("bt:0123456789AB"). Over a cable most
// controllers give no serial number, so only the maker and model numbers can be kept
// ("3537:1141"). One controller can be both: plugged in it may say it is an Xbox pad and over
// Bluetooth a PlayStation one, so while yours is away, another one clicked is added as yours
// too. Xbox pads add their battery through XInput.
// A Bluetooth controller cannot be made to connect from here; it connects when woken.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::win::{lookup, wide};

#[derive(Clone, PartialEq, Default)]
pub struct Drive {
    pub folder: PathBuf,
    pub letter: char,
    pub label: String,        // the drive's name in This PC, if it has one
    pub exe: Option<PathBuf>, // the emulator.exe, when the emulator is a built program there
}

#[derive(Clone, PartialEq)]
pub struct Pad {
    pub name: String,
    pub id: (u16, u16),          // maker and model numbers
    pub bluetooth: bool,
    pub battery: Option<u8>,     // 0 empty .. 3 full (Xbox pads only)
    pub wired: bool,             // XInput says it is on a cable
    pub address: Option<String>, // its Bluetooth address, "0123456789AB"
    pub seat: Option<u8>,        // its XInput seat 0..3, when that can be known (see pads)
}

impl Pad {
    /// How this controller is remembered: its Bluetooth address, or else its model.
    pub fn key(&self) -> String {
        match &self.address {
            Some(a) if self.bluetooth => format!("bt:{a}"),
            _ => format!("{:04X}:{:04X}", self.id.0, self.id.1),
        }
    }
}

#[derive(Default)]
pub struct Emu {
    pub drive: Option<Drive>,
    pub looked: bool, // the drives have been looked through at least once
    pub pads: Vec<Pad>,
    pub receivers: Vec<String>, // wireless dongles plugged in with no controller on them yet
    pub mine: Vec<(String, String)>, // each way yours connects: its key, its name
    pub started: Option<Instant>, // the emulator was just started from here
    shared: Arc<Mutex<Option<(Option<Drive>, u32)>>>,
    searching: bool,
    mask: u32,
    open: bool,
    last: Option<Instant>,
    names: Vec<(String, String, Option<String>)>, // device path, its name, its address (asking is slow-ish)
}

impl Emu {
    /// Reads while the Play page is open. Returns true if there is something new to draw.
    pub fn update(&mut self, wanted: bool) -> bool {
        if !wanted {
            self.open = false;
            return false;
        }
        let mut changed = false;
        if !self.open {
            // each time the page opens: look again, as a drive may have come or gone
            self.open = true;
            self.mine = mine::read();
            self.last = None;
            self.mask = 0;
        }
        if let Ok(mut found) = self.shared.try_lock() {
            if let Some((drive, mask)) = found.take() {
                self.searching = false;
                self.looked = true;
                self.mask = mask;
                if drive != self.drive {
                    if let Some(d) = &drive {
                        remember(&d.folder);
                    }
                    self.drive = drive;
                }
                changed = true;
            }
        }
        if self.last.is_some_and(|t| t.elapsed().as_secs_f32() < 1.0) {
            return changed;
        }
        self.last = Some(Instant::now());
        let mask = unsafe { GetLogicalDrives() };
        if mask != self.mask && !self.searching {
            self.searching = true;
            let shared = self.shared.clone();
            std::thread::spawn(move || {
                let drive = find_drive();
                if let Ok(mut out) = shared.lock() {
                    *out = Some((drive, mask));
                }
            });
        }
        let (pads, receivers) = pads(&mut self.names);
        if pads != self.pads || receivers != self.receivers {
            self.pads = pads;
            self.receivers = receivers;
            changed = true;
        }
        if self.started.is_some_and(|t| t.elapsed().as_secs() >= 8) {
            self.started = None; // "Starting the emulator" goes back to the usual words
            changed = true;
        }
        changed
    }

    /// The controller marked as yours, if it is plugged in.
    /// Yours connected over Bluetooth comes first: its address is yours alone, while a cable
    /// only gives the model, which another player's copy shares. Then the model, plugged in first.
    pub fn my_pad(&self) -> Option<&Pad> {
        let is_mine = |p: &&Pad| self.mine.iter().any(|m| m.0 == p.key());
        self.pads.iter().filter(is_mine).find(|p| p.address.is_some()).or_else(|| self.pads.iter().find(is_mine))
    }

    /// Yours is connected and known for certain, by its Bluetooth address.
    fn surely_mine(&self) -> bool {
        self.my_pad().is_some_and(|p| p.address.is_some() && p.bluetooth)
    }

    /// What clicking another controller does: true replaces yours, false adds it as yours
    /// too. Only a controller known for certain is replaced; a model match may be someone
    /// else's copy, so then the one clicked is the same controller connected another way.
    pub fn picks_replace(&self) -> bool {
        self.surely_mine()
    }

    pub fn has_mine(&self) -> bool {
        !self.mine.is_empty()
    }

    /// What yours is called, for when it is not connected.
    pub fn mine_name(&self) -> Option<&str> {
        self.mine.first().map(|m| m.1.as_str())
    }

    /// Another controller just like yours is plugged in too, so yours is known only as the
    /// one plugged in first.
    pub fn has_twin(&self) -> bool {
        self.my_pad().is_some_and(|m| self.pads.iter().filter(|p| p.key() == m.key()).count() > 1)
    }

    /// The other controllers plugged in (a second copy of your model counts as another).
    pub fn others(&self) -> Vec<&Pad> {
        let my = self.my_pad();
        self.pads.iter().filter(|p| !my.is_some_and(|m| std::ptr::eq(m, *p))).collect()
    }

    /// See picks_replace: replaces yours, or adds this as yours too (the same controller
    /// connecting another way, cable or Bluetooth).
    pub fn make_mine(&mut self, key: String, name: String) {
        if self.picks_replace() {
            self.mine.clear();
        }
        if !self.mine.iter().any(|m| m.0 == key) {
            self.mine.push((key, name));
        }
        mine::write(&self.mine);
    }

    /// Starts the emulator, or opens its folder when it is run from source there.
    pub fn launch(&mut self) {
        let Some(drive) = &self.drive else { return };
        match &drive.exe {
            Some(exe) => {
                let folder = exe.parent().unwrap_or(&drive.folder);
                shell("open", &exe.to_string_lossy(), Some(folder));
                self.started = Some(Instant::now());
            }
            None => shell("open", &drive.folder.to_string_lossy(), None),
        }
    }

    pub fn starting(&self) -> bool {
        self.started.is_some()
    }
}

/// Opens Windows' Bluetooth page, where a sleeping controller can be connected.
pub fn bluetooth() {
    shell("open", "ms-settings:bluetooth", None);
}

#[link(name = "shell32")]
extern "system" {
    fn ShellExecuteW(window: isize, verb: *const u16, file: *const u16, parameters: *const u16, folder: *const u16, show: i32) -> isize;
}

fn shell(verb: &str, file: &str, folder: Option<&Path>) {
    let folder = folder.map(|f| wide(&f.to_string_lossy()));
    let (verb, file_w) = (wide(verb), wide(file));
    let result = unsafe { ShellExecuteW(0, verb.as_ptr(), file_w.as_ptr(), std::ptr::null(), folder.as_ref().map_or(std::ptr::null(), |f| f.as_ptr()), 1) };
    println!("open {file}: {result}");
}

// ---- the drive ----

#[link(name = "kernel32")]
extern "system" {
    fn GetLogicalDrives() -> u32;
    fn GetDriveTypeW(root: *const u16) -> u32;
    fn GetVolumeInformationW(root: *const u16, name: *mut u16, name_len: u32, serial: *mut u32, longest: *mut u32, flags: *mut u32, fs: *mut u16, fs_len: u32) -> i32;
    fn SetErrorMode(mode: u32) -> u32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: *const c_void, how: u32, flags: u32, template: isize) -> isize;
    fn CloseHandle(handle: isize) -> i32;
}

fn island_file(name: &str) -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("Documents").join("Island").join(name))
}

fn remember(folder: &Path) {
    if let Some(f) = island_file("emulation.txt") {
        if std::fs::read_to_string(&f).ok().is_some_and(|t| Path::new(t.trim()) == folder) {
            return;
        }
        if let Some(parent) = f.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(f, folder.to_string_lossy().as_bytes());
    }
}

/// The lines of emulator.txt: the emulator's name, then its marks. Read once.
fn emulator() -> &'static [String] {
    static LINES: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    LINES.get_or_init(|| {
        let text = island_file("emulator.txt").and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
        text.trim_start_matches('\u{FEFF}').lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()
    })
}

/// What the emulator is called, if one was set up.
pub fn name() -> Option<&'static str> {
    emulator().first().map(String::as_str)
}

fn program() -> Option<String> {
    name().map(|n| format!("{n}.exe"))
}

/// The emulator's marks in this folder: its program, or one of the files listed.
fn is_emulator(folder: &Path) -> bool {
    program().is_some_and(|p| folder.join(p).is_file()) || emulator().iter().skip(1).any(|m| folder.join(m).is_file())
}

fn drive_of(folder: PathBuf) -> Drive {
    let letter = folder.to_string_lossy().chars().next().unwrap_or('?').to_ascii_uppercase();
    let exe = program().map(|p| folder.join(p)).filter(|e| e.is_file());
    Drive { label: label(letter), letter, exe, folder }
}

fn label(letter: char) -> String {
    let root = wide(&format!("{letter}:\\"));
    let mut name = [0u16; 64];
    let ok = unsafe { GetVolumeInformationW(root.as_ptr(), name.as_mut_ptr(), 64, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), 0) };
    if ok == 0 {
        return String::new();
    }
    let len = name.iter().position(|&c| c == 0).unwrap_or(0);
    String::from_utf16_lossy(&name[..len])
}

pub fn find_drive() -> Option<Drive> {
    let wanted = name()?.to_lowercase();
    // no "insert a disk" box for an empty card reader
    unsafe { SetErrorMode(0x0001 | 0x8000) };
    // the folder remembered (or written by hand) first, if its drive is plugged in
    if let Some(saved) = island_file("emulation.txt").and_then(|f| std::fs::read_to_string(f).ok()) {
        let saved = PathBuf::from(saved.trim());
        if !saved.as_os_str().is_empty() && is_emulator(&saved) {
            return Some(drive_of(saved));
        }
    }
    let system = std::env::var("SystemDrive").ok().and_then(|s| s.chars().next()).unwrap_or('C').to_ascii_uppercase();
    let mask = unsafe { GetLogicalDrives() };
    for i in 2..26u32 {
        let letter = (b'A' + i as u8) as char;
        if mask & (1 << i) == 0 || letter == system {
            continue;
        }
        let root = format!("{letter}:\\");
        // fixed (3) and removable (2) drives; not CDs or network shares
        if !matches!(unsafe { GetDriveTypeW(wide(&root).as_ptr()) }, 2 | 3) {
            continue;
        }
        let root = PathBuf::from(root);
        if is_emulator(&root) {
            return Some(drive_of(root));
        }
        let Ok(entries) = std::fs::read_dir(&root) else { continue };
        let mut folders: Vec<PathBuf> = entries.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()).collect();
        // a folder named like the emulator first
        folders.sort_by_key(|f| !f.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().contains(&wanted)));
        if let Some(found) = folders.into_iter().find(|f| is_emulator(f)) {
            return Some(drive_of(found));
        }
    }
    None
}

// ---- the controllers ----

#[link(name = "user32")]
extern "system" {
    fn GetRawInputDeviceList(list: *mut [usize; 2], count: *mut u32, size: u32) -> u32;
    fn GetRawInputDeviceInfoW(device: usize, command: u32, data: *mut c_void, size: *mut u32) -> u32;
}

const DEVICE_NAME: u32 = 0x2000_0007;
const DEVICE_INFO: u32 = 0x2000_000B;

/// "VID_054C&PID_0CE6" in a device path, as numbers.
fn ids_in(path: &str) -> Option<(u16, u16)> {
    let upper = path.to_uppercase();
    let number = |key: &str| {
        let at = upper.find(key)? + key.len();
        u16::from_str_radix(upper.get(at..at + 4)?, 16).ok()
    };
    Some((number("VID_")?, number("PID_")?))
}

/// The same controller can show up once per part ("&COL01", "&COL02"): one entry each.
fn one_device(path: &str) -> String {
    let upper = path.to_uppercase();
    match upper.find("&COL") {
        Some(at) => format!("{}{}", &upper[..at], &upper[(at + 6).min(upper.len())..]),
        None => upper,
    }
}

/// A controller's wireless dongle, waiting with no controller on it. GameSir's says it is
/// another model while its controller is off ("GameSir-Nova Vision", 3537:2106) and turns
/// into the controller itself once it is on (an Xbox 360 pad, 3537:10BD; on a cable the
/// same controller is 3537:1141, so both are kept as yours).
fn receiver((maker, model): (u16, u16)) -> Option<&'static str> {
    Some(match (maker, model) {
        (0x3537, 0x2106) => "GameSir receiver",
        _ => return None,
    })
}

fn pads(names: &mut Vec<(String, String, Option<String>)>) -> (Vec<Pad>, Vec<String>) {
    let mut count = 0u32;
    let size = std::mem::size_of::<[usize; 2]>() as u32;
    unsafe { GetRawInputDeviceList(std::ptr::null_mut(), &mut count, size) };
    let mut list = vec![[0usize; 2]; count as usize];
    let got = unsafe { GetRawInputDeviceList(list.as_mut_ptr(), &mut count, size) };
    if got == u32::MAX {
        return (Vec::new(), Vec::new());
    }
    list.truncate(got as usize);

    let mut receivers: Vec<String> = Vec::new();
    let mut keyboards = Vec::new();
    let mut found: Vec<(String, (u16, u16), String)> = Vec::new(); // one-device key, ids, path
    for [device, kind] in list {
        let path = device_path(device);
        if kind == 1 {
            keyboards.extend(ids_in(&path));
            continue;
        }
        if kind != 2 {
            continue;
        }
        let mut info = [0u32; 8];
        let mut bytes = 32u32;
        info[0] = 32;
        if unsafe { GetRawInputDeviceInfoW(device, DEVICE_INFO, info.as_mut_ptr() as *mut c_void, &mut bytes) } == u32::MAX {
            continue;
        }
        let id = (info[2] as u16, info[3] as u16);
        if let Some(name) = receiver(id) {
            if !receivers.iter().any(|r| r == name) {
                receivers.push(name.to_string());
            }
            continue;
        }
        let (page, usage) = (info[5] & 0xFFFF, info[5] >> 16);
        if page != 1 || !(usage == 4 || usage == 5) {
            continue; // not a joystick or game pad
        }
        let key = one_device(&path);
        if !found.iter().any(|f| f.0 == key) {
            found.push((key, id, path));
        }
    }
    // a keyboard's own "game controller" part goes; an XInput pad ("IG_") is a real one even
    // when it also offers keyboard keys, as some do for their extra buttons
    found.retain(|f| f.2.to_uppercase().contains("IG_") || !keyboards.contains(&f.1));
    names.retain(|n| found.iter().any(|f| f.2 == n.0));

    // XInput's seats, for the Xbox-style pads (their paths carry "IG_"). Windows seats them in
    // the order they were plugged in, the lowest free seat first. XInput cannot say which seat
    // is which raw device, so seats are only handed out when every Xbox-style pad is the same
    // model: then they cannot be told apart anyway, and the first one listed gets the lowest
    // seat, the one plugged in first. That is the one taken as yours.
    let seats = xinput_seats();
    let xbox: Vec<(u16, u16)> = found.iter().filter(|f| f.2.to_uppercase().contains("IG_")).map(|f| f.1).collect();
    let same = xbox.len() == seats.len() && xbox.windows(2).all(|w| w[0] == w[1]);
    let mut next_seat = 0;
    let pads = found
        .into_iter()
        .map(|(_, id, path)| {
            let upper = path.to_uppercase();
            // HID over Bluetooth, classic and low-energy
            let bluetooth = upper.contains("00001124-0000-1000-8000-00805F9B34FB") || upper.contains("_00001812") || upper.contains("BTHLE");
            let (name, address) = match names.iter().find(|n| n.0 == path) {
                Some(n) => (n.1.clone(), n.2.clone()),
                None => {
                    let n = known(id).map(String::from).or_else(|| product(&path)).unwrap_or_else(|| "Controller".into());
                    let a = if bluetooth { address(&path) } else { None };
                    names.push((path.clone(), n.clone(), a.clone()));
                    (n, a)
                }
            };
            let seat = if upper.contains("IG_") && same {
                next_seat += 1;
                seats.get(next_seat - 1).copied()
            } else {
                None
            };
            let (seat, battery, wired) = match seat {
                Some((seat, level, wired)) => (Some(seat), Some(level), wired),
                None => (None, None, false),
            };
            Pad { name, id, bluetooth, battery, wired, address, seat }
        })
        .collect();
    (pads, receivers)
}

/// A Bluetooth controller's address. Its HID path does not carry it, but the Bluetooth device
/// above it in Windows' device tree does ("BTHENUM\...\7&1A2B3C4D&0&0123456789AB_C00000000").
fn address(path: &str) -> Option<String> {
    type Locate = unsafe extern "system" fn(*mut u32, *const u16, u32) -> u32;
    type Parent = unsafe extern "system" fn(*mut u32, u32, u32) -> u32;
    type DeviceId = unsafe extern "system" fn(u32, *mut u16, u32, u32) -> u32;
    let (locate, parent, device_id) = unsafe {
        (
            lookup("cfgmgr32.dll", b"CM_Locate_DevNodeW\0"),
            lookup("cfgmgr32.dll", b"CM_Get_Parent\0"),
            lookup("cfgmgr32.dll", b"CM_Get_Device_IDW\0"),
        )
    };
    if locate.is_null() || parent.is_null() || device_id.is_null() {
        return None;
    }
    let (locate, parent, device_id) = unsafe {
        (
            std::mem::transmute::<*const c_void, Locate>(locate),
            std::mem::transmute::<*const c_void, Parent>(parent),
            std::mem::transmute::<*const c_void, DeviceId>(device_id),
        )
    };
    // "\\?\HID#{...}_VID&...#8&1a2b3c4d&3&0000#{interface}" is the device "HID\{...}_VID&...\8&1a2b3c4d&3&0000"
    let inner = path.strip_prefix(r"\\?\").unwrap_or(path);
    let inner = inner.rsplit_once('#').map_or(inner, |(device, _)| device);
    let mut node = 0u32;
    if unsafe { locate(&mut node, wide(&inner.replace('#', "\\")).as_ptr(), 0) } != 0 {
        return None;
    }
    for _ in 0..3 {
        let mut up = 0u32;
        if unsafe { parent(&mut up, node, 0) } != 0 {
            return None;
        }
        node = up;
        let mut id = [0u16; 400];
        if unsafe { device_id(node, id.as_mut_ptr(), 400, 0) } != 0 {
            return None;
        }
        let end = id.iter().position(|&c| c == 0).unwrap_or(id.len());
        let id = String::from_utf16_lossy(&id[..end]).to_uppercase();
        if !id.starts_with("BTH") {
            continue;
        }
        // twelve hex digits standing alone in its last part
        let last = id.rsplit('\\').next().unwrap_or("");
        if let Some(a) = last.split(['&', '_']).find(|t| t.len() == 12 && t.chars().all(|c| c.is_ascii_hexdigit())) {
            return Some(a.to_string());
        }
    }
    None
}

fn device_path(device: usize) -> String {
    let mut length = 0u32;
    unsafe { GetRawInputDeviceInfoW(device, DEVICE_NAME, std::ptr::null_mut(), &mut length) };
    let mut name = vec![0u16; length as usize + 1];
    unsafe { GetRawInputDeviceInfoW(device, DEVICE_NAME, name.as_mut_ptr() as *mut c_void, &mut length) };
    let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
    String::from_utf16_lossy(&name[..end])
}

/// Controllers whose own name says little ("Wireless Controller").
pub fn known((maker, model): (u16, u16)) -> Option<&'static str> {
    Some(match (maker, model) {
        (0x054C, 0x0CE6) => "DualSense",
        (0x054C, 0x0DF2) => "DualSense Edge",
        (0x054C, 0x05C4 | 0x09CC | 0x0BA0) => "DualShock 4",
        (0x057E, 0x2009) => "Switch Pro Controller",
        (0x057E, 0x2006) => "Joy-Con (L)",
        (0x057E, 0x2007) => "Joy-Con (R)",
        (0x045E, _) => "Xbox controller",
        (0x3537, _) => "GameSir controller",
        _ => return None,
    })
}

/// What the controller calls itself, asked through hid.dll.
fn product(path: &str) -> Option<String> {
    type Product = unsafe extern "system" fn(isize, *mut u16, u32) -> u8;
    let address = unsafe { lookup("hid.dll", b"HidD_GetProductString\0") };
    if address.is_null() {
        return None;
    }
    let ask: Product = unsafe { std::mem::transmute::<*const c_void, Product>(address) };
    // no reading or writing: only its name is asked
    let handle = unsafe { CreateFileW(wide(path).as_ptr(), 0, 3, std::ptr::null(), 3, 0, 0) };
    if handle == -1 {
        return None;
    }
    let mut name = [0u16; 127];
    let ok = unsafe { ask(handle, name.as_mut_ptr(), 254) };
    unsafe { CloseHandle(handle) };
    let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
    let text = String::from_utf16_lossy(&name[..end]).trim().to_string();
    (ok != 0 && !text.is_empty()).then_some(text)
}

/// (seat 0..3, battery level 0..3, on a cable) for each Xbox-style pad XInput knows, lowest seat first.
fn xinput_seats() -> Vec<(u8, u8, bool)> {
    type Battery = unsafe extern "system" fn(u32, u8, *mut [u8; 2]) -> u32;
    let address = unsafe { lookup("xinput1_4.dll", b"XInputGetBatteryInformation\0") };
    if address.is_null() {
        return Vec::new();
    }
    let ask: Battery = unsafe { std::mem::transmute::<*const c_void, Battery>(address) };
    (0..4)
        .filter_map(|user| {
            let mut info = [0u8; 2];
            if unsafe { ask(user, 0, &mut info) } != 0 || info[0] == 0 {
                return None; // nobody in this seat
            }
            Some((user as u8, info[1], info[0] == 1))
        })
        .collect()
}

mod mine {
    /// One line per way yours connects: "bt:0123456789AB DualShock 4" or "3537:1141 GameSir controller".
    pub fn read() -> Vec<(String, String)> {
        let Some(text) = super::island_file("controller.txt").and_then(|f| std::fs::read_to_string(f).ok()) else {
            return Vec::new();
        };
        text.lines()
            .filter_map(|line| {
                let line = line.trim();
                let (key, name) = line.split_once(' ').unwrap_or((line, ""));
                if key.is_empty() {
                    return None;
                }
                let name = if name.trim().is_empty() { "Your controller" } else { name.trim() };
                Some((key.to_uppercase().replace("BT:", "bt:"), name.to_string()))
            })
            .collect()
    }

    pub fn write(mine: &[(String, String)]) {
        if let Some(f) = super::island_file("controller.txt") {
            if let Some(parent) = f.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let text: Vec<String> = mine.iter().map(|(key, name)| format!("{key} {name}")).collect();
            let _ = std::fs::write(f, text.join("\n"));
        }
    }
}

/// For --emu-print.
pub fn print() {
    match find_drive() {
        Some(d) => println!("the emulator: {} (drive {}: \"{}\") program: {}", d.folder.display(), d.letter, d.label, d.exe.map_or("none (run from source)".into(), |e| e.display().to_string())),
        None => println!("the emulator: no drive with the emulator plugged in"),
    }
    let mut names = Vec::new();
    let (list, receivers) = pads(&mut names);
    for r in receivers {
        println!("receiver: {r} (no controller on it)");
    }
    if list.is_empty() {
        println!("controllers: none");
    }
    let mine = mine::read();
    for p in list {
        let battery = p.battery.map_or(String::new(), |b| format!(" battery {b}/3")) + &p.seat.map_or(String::new(), |s| format!(" seat {}", s + 1));
        let tag = if mine.iter().any(|m| m.0 == p.key()) { " (yours)" } else { "" };
        println!("controller: {} {}{}{}{tag}", p.name, p.key(), if p.bluetooth { " bluetooth" } else { "" }, battery);
    }
}
