// The handful of Windows calls the island needs, declared by hand (no add-on packages).
#![allow(non_snake_case)]

use std::ffi::c_void;
use std::mem::{size_of, zeroed};

pub type Handle = isize;
pub type WndProc = unsafe extern "system" fn(Handle, u32, usize, isize) -> isize;

#[repr(C)]
pub struct WndClass { pub style: u32, pub proc_: WndProc, pub cls_extra: i32, pub wnd_extra: i32, pub instance: Handle, pub icon: Handle, pub cursor: Handle, pub background: Handle, pub menu: *const u16, pub name: *const u16 }
#[repr(C)]
pub struct Msg { pub hwnd: Handle, pub message: u32, pub wparam: usize, pub lparam: isize, pub time: u32, pub x: i32, pub y: i32 }
#[repr(C)]
pub struct Rect { pub l: i32, pub t: i32, pub r: i32, pub b: i32 }
#[repr(C)]
pub struct Point { pub x: i32, pub y: i32 }
#[repr(C)]
pub struct Paint { pub hdc: Handle, pub erase: i32, pub rect: Rect, pub restore: i32, pub inc_update: i32, pub reserved: [u8; 32] }
#[repr(C)]
pub struct BitmapHeader { pub size: u32, pub width: i32, pub height: i32, pub planes: u16, pub bits: u16, pub compression: u32, pub image_size: u32, pub xppm: i32, pub yppm: i32, pub used: u32, pub important: u32 }
#[repr(C)]
pub struct Size { pub cx: i32, pub cy: i32 }
#[repr(C)]
pub struct SystemTime { pub year: u16, pub month: u16, pub day_of_week: u16, pub day: u16, pub hour: u16, pub minute: u16, pub second: u16, pub ms: u16 }
#[repr(C)]
struct AccentPolicy { state: i32, flags: i32, color: u32, animation: i32 }
#[repr(C)]
struct CompositionData { attribute: i32, data: *mut c_void, size: usize }

#[link(name = "user32")]
extern "system" {
    pub fn SetProcessDpiAwarenessContext(context: isize) -> i32;
    pub fn GetDpiForSystem() -> u32;
    pub fn GetSystemMetrics(index: i32) -> i32;
    pub fn RegisterClassW(class: *const WndClass) -> u16;
    pub fn CreateWindowExW(ex: u32, class: *const u16, title: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32, parent: Handle, menu: Handle, instance: Handle, param: *mut c_void) -> Handle;
    pub fn DefWindowProcW(h: Handle, m: u32, w: usize, l: isize) -> isize;
    pub fn SetWindowPos(h: Handle, after: Handle, x: i32, y: i32, w: i32, hh: i32, flags: u32) -> i32;
    pub fn GetMessageW(msg: *mut Msg, h: Handle, min: u32, max: u32) -> i32;
    pub fn DispatchMessageW(msg: *const Msg) -> isize;
    pub fn DestroyWindow(h: Handle) -> i32;
    pub fn PostQuitMessage(code: i32);
    pub fn SetTimer(h: Handle, id: usize, ms: u32, callback: *const c_void) -> usize;
    pub fn BeginPaint(h: Handle, paint: *mut Paint) -> Handle;
    pub fn EndPaint(h: Handle, paint: *const Paint) -> i32;
    pub fn InvalidateRect(h: Handle, rect: *const Rect, erase: i32) -> i32;
    pub fn UpdateWindow(h: Handle) -> i32;
    pub fn LoadCursorW(instance: Handle, name: usize) -> Handle;
    pub fn GetCursorPos(point: *mut Point) -> i32;
    pub fn GetWindowRect(h: Handle, rect: *mut Rect) -> i32;
    pub fn ShowWindow(h: Handle, how: i32) -> i32;
    pub fn GetAsyncKeyState(key: i32) -> i16;
    fn GetCurrentInputMessageSource(source: *mut [u32; 2]) -> i32;
    fn GetForegroundWindow() -> Handle;
    fn IsZoomed(h: Handle) -> i32;
}
#[link(name = "shell32")]
extern "system" {
    fn SHQueryUserNotificationState(state: *mut i32) -> i32;
}
#[link(name = "gdi32")]
extern "system" {
    pub fn CreateCompatibleDC(dc: Handle) -> Handle;
    pub fn CreateDIBSection(dc: Handle, header: *const BitmapHeader, usage: u32, bits: *mut *mut u32, section: Handle, offset: u32) -> Handle;
    pub fn SelectObject(dc: Handle, object: Handle) -> Handle;
    pub fn DeleteObject(object: Handle) -> i32;
    pub fn DeleteDC(dc: Handle) -> i32;
    pub fn CreateFontW(height: i32, width: i32, escapement: i32, orientation: i32, weight: i32, italic: u32, underline: u32, strike: u32, charset: u32, out: u32, clip: u32, quality: u32, pitch: u32, face: *const u16) -> Handle;
    pub fn SetBkMode(dc: Handle, mode: i32) -> i32;
    pub fn SetTextColor(dc: Handle, color: u32) -> u32;
    pub fn TextOutW(dc: Handle, x: i32, y: i32, text: *const u16, len: i32) -> i32;
    pub fn GetTextExtentPoint32W(dc: Handle, text: *const u16, len: i32, size: *mut Size) -> i32;
    pub fn BitBlt(to: Handle, x: i32, y: i32, w: i32, h: i32, from: Handle, fx: i32, fy: i32, op: u32) -> i32;
    pub fn GdiFlush() -> i32;
}
#[link(name = "kernel32")]
extern "system" {
    pub fn GetModuleHandleW(name: *const u16) -> Handle;
    fn LoadLibraryW(name: *const u16) -> Handle;
    fn GetProcAddress(module: Handle, name: *const u8) -> *const c_void;
    pub fn GetLocalTime(time: *mut SystemTime);
}

/// Windows' own answer to "what is filling the screen?":
/// 2 = a full-screen app or video, 3 = a full-screen game, 4 = presenting, 5 = nothing.
pub fn screen_state() -> i32 {
    let mut state = 0;
    if unsafe { SHQueryUserNotificationState(&mut state) } == 0 { state } else { 0 }
}

/// Whether the mouse message being handled came from a real device, not from a program.
pub fn by_hand() -> bool {
    let mut source = [0u32; 2]; // device, origin
    unsafe { GetCurrentInputMessageSource(&mut source) != 0 && source[1] == 1 }
}

/// Whether the main mouse button is down right now.
pub fn button_down() -> bool {
    unsafe { GetAsyncKeyState(if GetSystemMetrics(23) != 0 { 2 } else { 1 }) < 0 }
}

/// Whether the window in front is maximized on the main screen.
pub fn maximized_in_front() -> bool {
    unsafe {
        let front = GetForegroundWindow();
        if front == 0 || IsZoomed(front) == 0 {
            return false;
        }
        let mut r: Rect = zeroed();
        GetWindowRect(front, &mut r);
        let (x, y) = ((r.l + r.r) / 2, (r.t + r.b) / 2);
        x >= 0 && x < GetSystemMetrics(0) && y >= 0 && y < GetSystemMetrics(1)
    }
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

pub fn local_time() -> SystemTime {
    unsafe {
        let mut now: SystemTime = zeroed();
        GetLocalTime(&mut now);
        now
    }
}

pub unsafe fn lookup(library: &str, function: &[u8]) -> *const c_void {
    GetProcAddress(LoadLibraryW(wide(library).as_ptr()), function.as_ptr())
}

/// Windows' own softly rounded corners.
pub unsafe fn round_corners(hwnd: Handle) {
    type Set = unsafe extern "system" fn(Handle, u32, *const c_void, u32) -> i32;
    let address = lookup("dwmapi.dll", b"DwmSetWindowAttribute\0");
    if !address.is_null() {
        let set: Set = std::mem::transmute(address);
        let round: i32 = 2;
        set(hwnd, 33, &round as *const i32 as *const c_void, 4);
    }
}

/// The acrylic frost (an undocumented Windows call, so it is looked up by name).
pub unsafe fn frost(hwnd: Handle) {
    type Set = unsafe extern "system" fn(Handle, *mut CompositionData) -> i32;
    let address = lookup("user32.dll", b"SetWindowCompositionAttribute\0");
    if !address.is_null() {
        let set: Set = std::mem::transmute(address);
        // plain blur (3), not acrylic (4): acrylic adds Windows' own dark layer, which hid the
        // page behind almost completely; the island paints its own lighter tint instead
        // (Windows' energy saver switches every blur off; then the tint lies over black)
        let mut policy = AccentPolicy { state: 3, flags: 0, color: 0, animation: 0 };
        let mut data = CompositionData { attribute: 19, data: &mut policy as *mut _ as *mut c_void, size: size_of::<AccentPolicy>() };
        set(hwnd, &mut data);
    }
}
