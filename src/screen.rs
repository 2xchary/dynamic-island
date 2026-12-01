// Which programs are running, and whether an AI tool's window shows it writing a reply: while
// it does, the window has a stop button. This counts those buttons through Windows'
// accessibility interface (UI Automation). Only button names are read, never the
// conversation, and only in the windows of tools that are switched on and running.
//
// Calls are made directly on Windows' interfaces, as in media.rs: `slot(object, n)` is
// the n-th function of an interface.

use crate::win::lookup;
use std::ffi::c_void;
use std::mem::transmute_copy;
use std::ptr::null_mut;

type Ptr = *mut c_void;

/// What the button is called while a reply is being written, whichever tool it is. Whole names
/// only: a plain "Stop" is on too many other buttons.
const STOP_BUTTONS: [&str; 6] = ["stop response", "stop generating", "stop generating response", "stop streaming", "stop answering", "stop generation"];
const RUNNING: &str = " running"; // a step still going, e.g. "Compacting conversation history running"

#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);

const AUTOMATION_CLASS: Guid = Guid(0xFF48DBA4, 0x60EF, 0x4201, [0xAA, 0x87, 0x54, 0x10, 0x3E, 0xEF, 0x59, 0x4E]);
const AUTOMATION: Guid = Guid(0x30CBE57D, 0xD9D0, 0x452A, [0xAB, 0x13, 0x7A, 0xC5, 0xAC, 0x48, 0x25, 0xEE]);
const CONTROL_TYPE_PROPERTY: i32 = 30003;
const BUTTON: i32 = 50000;
const DESCENDANTS: i32 = 4;

/// A Windows VARIANT (24 bytes on 64-bit Windows).
#[repr(C)]
struct Variant {
    kind: u16,
    reserved: [u16; 3],
    value: usize,
    extra: usize,
}

#[link(name = "user32")]
extern "system" {
    fn FindWindowExW(parent: isize, after: isize, class: *const u16, title: *const u16) -> isize;
    fn IsWindowVisible(hwnd: isize) -> i32;
    fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
}

#[link(name = "kernel32")]
extern "system" {
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> isize;
    fn Process32FirstW(snapshot: isize, entry: *mut Entry) -> i32;
    fn Process32NextW(snapshot: isize, entry: *mut Entry) -> i32;
    fn CloseHandle(handle: isize) -> i32;
}

/// One program in Windows' list (PROCESSENTRY32W).
#[repr(C)]
struct Entry {
    size: u32,
    usage: u32,
    pid: u32,
    heap: usize,
    module: u32,
    threads: u32,
    parent: u32,
    priority: i32,
    flags: u32,
    file: [u16; 260],
}

/// Every running program: its file name in lower case, and its number.
pub fn processes() -> Vec<(String, u32)> {
    let mut all = Vec::new();
    unsafe {
        let list = CreateToolhelp32Snapshot(2, 0);
        if list == -1 {
            return all;
        }
        let mut entry: Entry = std::mem::zeroed();
        entry.size = std::mem::size_of::<Entry>() as u32;
        let mut more = Process32FirstW(list, &mut entry);
        while more != 0 {
            let end = entry.file.iter().position(|&c| c == 0).unwrap_or(260);
            all.push((String::from_utf16_lossy(&entry.file[..end]).to_lowercase(), entry.pid));
            more = Process32NextW(list, &mut entry);
        }
        CloseHandle(list);
    }
    all
}

unsafe fn slot<F>(object: Ptr, index: usize) -> F {
    let table = *(object as *const *const *const c_void);
    transmute_copy(&*table.add(index))
}

struct Com(Ptr);

impl Drop for Com {
    fn drop(&mut self) {
        unsafe {
            let release: unsafe extern "system" fn(Ptr) -> u32 = slot(self.0, 2);
            release(self.0);
        }
    }
}

fn take(result: i32, object: Ptr) -> Option<Com> {
    (result >= 0 && !object.is_null()).then(|| Com(object))
}

unsafe fn find<F>(library: &str, name: &[u8]) -> Option<F> {
    let address = lookup(library, name);
    (!address.is_null()).then(|| transmute_copy(&address))
}

/// Every visible top-level window of these programs.
unsafe fn windows(pids: &[u32]) -> Vec<isize> {
    let mut found = Vec::new();
    let mut hwnd = 0;
    loop {
        hwnd = FindWindowExW(0, hwnd, std::ptr::null(), std::ptr::null());
        if hwnd == 0 {
            return found;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pids.contains(&pid) && IsWindowVisible(hwnd) != 0 {
            found.push(hwnd);
        }
    }
}

pub struct Probe {
    automation: Com,
    buttons: Com, // "is a button"
    free_text: unsafe extern "system" fn(Ptr),
}

impl Probe {
    /// Made and used on one thread only.
    pub fn start() -> Option<Probe> {
        unsafe { Probe::new() }
    }

    /// How many replies these programs' windows show being written right now.
    pub fn replying(&self, pids: &[u32], stop: Option<&str>) -> usize {
        unsafe { windows(pids).into_iter().map(|w| self.count_in(w, stop)).sum() }
    }

    unsafe fn new() -> Option<Probe> {
        let initialize: unsafe extern "system" fn(Ptr, u32) -> i32 = find("ole32.dll", b"CoInitializeEx\0")?;
        let create: unsafe extern "system" fn(*const Guid, Ptr, u32, *const Guid, *mut Ptr) -> i32 =
            find("ole32.dll", b"CoCreateInstance\0")?;
        let free_text = find("oleaut32.dll", b"SysFreeString\0")?;
        initialize(null_mut(), 0); // this thread only

        let mut out = null_mut();
        let automation = take(create(&AUTOMATION_CLASS, null_mut(), 1, &AUTOMATION, &mut out), out)?;
        let property: unsafe extern "system" fn(Ptr, i32, Variant, *mut Ptr) -> i32 = slot(automation.0, 23);
        let mut out = null_mut();
        let kind = Variant { kind: 3, reserved: [0; 3], value: BUTTON as usize, extra: 0 };
        let buttons = take(property(automation.0, CONTROL_TYPE_PROPERTY, kind, &mut out), out)?;
        Some(Probe { automation, buttons, free_text })
    }

    /// One element's name.
    unsafe fn name(&self, element: Ptr) -> String {
        let get: unsafe extern "system" fn(Ptr, *mut Ptr) -> i32 = slot(element, 23);
        let mut text = null_mut();
        if get(element, &mut text) < 0 || text.is_null() {
            return String::new();
        }
        let length = *(text as *const u32).sub(1) as usize / 2; // a BSTR keeps its byte length just before it
        let name = String::from_utf16_lossy(std::slice::from_raw_parts(text as *const u16, length));
        (self.free_text)(text);
        name
    }

    /// Chats writing a reply in one window: each shows a stop button. A chat that is
    /// compacting has no stop button but shows a step named "... running".
    unsafe fn count_in(&self, hwnd: isize, stop: Option<&str>) -> usize {
        let from_window: unsafe extern "system" fn(Ptr, isize, *mut Ptr) -> i32 = slot(self.automation.0, 6);
        let mut out = null_mut();
        let Some(window) = take(from_window(self.automation.0, hwnd, &mut out), out) else { return 0 };
        let find_all: unsafe extern "system" fn(Ptr, i32, Ptr, *mut Ptr) -> i32 = slot(window.0, 6);
        let mut out = null_mut();
        let Some(list) = take(find_all(window.0, DESCENDANTS, self.buttons.0, &mut out), out) else { return 0 };
        let length: unsafe extern "system" fn(Ptr, *mut i32) -> i32 = slot(list.0, 3);
        let element: unsafe extern "system" fn(Ptr, i32, *mut Ptr) -> i32 = slot(list.0, 4);
        let mut n = 0;
        length(list.0, &mut n);
        let (mut stops, mut running) = (0, false);
        for i in 0..n {
            let mut out = null_mut();
            let Some(button) = take(element(list.0, i, &mut out), out) else { continue };
            let name = self.name(button.0).to_lowercase();
            if STOP_BUTTONS.contains(&name.as_str()) || stop == Some(name.as_str()) {
                stops += 1;
            } else if name.ends_with(RUNNING) {
                running = true;
            }
        }
        stops.max(running as usize)
    }

}
