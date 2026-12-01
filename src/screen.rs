// Chats that run in the cloud (claude.ai chats, cloud sessions) leave no file on this
// computer, so the island also looks at the Claude app's window: while a reply is being
// written, the window shows a "Stop response" button. This counts those buttons through
// Windows' accessibility interface (UI Automation). Only button names are read, never
// the conversation. It only sees chats that are open in the window.
//
// Calls are made directly on Windows' interfaces, as in media.rs: `slot(object, n)` is
// the n-th function of an interface.

use crate::win::{lookup, wide};
use std::ffi::c_void;
use std::mem::transmute_copy;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Once;
use std::time::Duration;

type Ptr = *mut c_void;

/// The button's name while a reply is being written. One place to change if it is renamed.
const STOP_BUTTON: &str = "Stop response";
const RUNNING: &str = " running"; // a step still going, e.g. "Compacting conversation history running"
const EVERY: Duration = Duration::from_secs(2);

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
    fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
}

#[link(name = "kernel32")]
extern "system" {
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
    fn QueryFullProcessImageNameW(process: isize, flags: u32, name: *mut u16, size: *mut u32) -> i32;
    fn CloseHandle(handle: isize) -> i32;
}

static REPLYING: AtomicUsize = AtomicUsize::new(0);
static START: Once = Once::new();

/// How many chats the Claude window shows writing a reply right now.
pub fn replying() -> usize {
    START.call_once(|| {
        std::thread::spawn(|| unsafe { watch() });
    });
    REPLYING.load(Ordering::Relaxed)
}

/// Looks once, right now (for the --claude-print check).
pub fn look_now() -> Option<usize> {
    unsafe { Probe::new()?.count() }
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

/// Is this window the Claude desktop app (not the island, not a browser)?
unsafe fn is_claude_app(hwnd: isize) -> bool {
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    let process = OpenProcess(0x1000, 0, pid); // only "may ask basic facts"
    if process == 0 {
        return false;
    }
    let mut buffer = [0u16; 1024];
    let mut size = buffer.len() as u32;
    let ok = QueryFullProcessImageNameW(process, 0, buffer.as_mut_ptr(), &mut size) != 0;
    CloseHandle(process);
    let path = String::from_utf16_lossy(&buffer[..size as usize]).to_lowercase();
    ok && path.ends_with("\\claude.exe") && !path.contains("claude-code")
}

/// Every top-level window of the Claude app (Electron windows share one class).
unsafe fn claude_windows() -> Vec<isize> {
    let class = wide("Chrome_WidgetWin_1");
    let mut found = Vec::new();
    let mut hwnd = 0;
    loop {
        hwnd = FindWindowExW(0, hwnd, class.as_ptr(), std::ptr::null());
        if hwnd == 0 {
            return found;
        }
        if is_claude_app(hwnd) {
            found.push(hwnd);
        }
    }
}

struct Probe {
    automation: Com,
    buttons: Com, // "is a button"
    free_text: unsafe extern "system" fn(Ptr),
}

impl Probe {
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
    unsafe fn count_in(&self, hwnd: isize) -> usize {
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
            let name = self.name(button.0);
            if name == STOP_BUTTON {
                stops += 1;
            } else if name.ends_with(RUNNING) {
                running = true;
            }
        }
        stops.max(running as usize)
    }

    /// None if the Claude app is not open.
    unsafe fn count(&self) -> Option<usize> {
        let windows = claude_windows();
        (!windows.is_empty()).then(|| windows.into_iter().map(|w| self.count_in(w)).sum())
    }
}

unsafe fn watch() {
    let Some(probe) = Probe::new() else { return };
    loop {
        let n = probe.count();
        REPLYING.store(n.unwrap_or(0), Ordering::Relaxed);
        // With the app closed, look less often.
        std::thread::sleep(if n.is_some() { EVERY } else { EVERY * 3 });
    }
}
