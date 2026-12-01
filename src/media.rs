// The real music and volume. Everything that talks to Windows' media and sound
// services lives on its own thread, so the island never freezes while waiting.
//
// The calls are made directly on Windows' interfaces (no add-on libraries):
// `slot(object, n)` is the n-th function of an interface.

use crate::win::lookup;
use std::ffi::c_void;
use std::mem::transmute_copy;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};

type Ptr = *mut c_void;

#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);

const SESSION_MANAGER_STATICS: Guid = Guid(542164206, 4512, 22494, [174, 215, 201, 124, 112, 51, 130, 69]);
const ASYNC_INFO: Guid = Guid(0x36, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
const DEVICE_ENUMERATOR_CLASS: Guid = Guid(0xBCDE0395, 0xE52F, 0x467C, [0x8E, 0x3D, 0xC4, 0x57, 0x92, 0x91, 0x69, 0x2E]);
const DEVICE_ENUMERATOR: Guid = Guid(0xA95664D2, 0x9614, 0x4F35, [0xA7, 0x46, 0xDE, 0x8D, 0xB6, 0x36, 0x17, 0xE6]);
const ENDPOINT_VOLUME: Guid = Guid(0x5CDF2C82, 0x841E, 0x4546, [0x97, 0x22, 0x0C, 0xF7, 0x40, 0x78, 0x22, 0x9A]);
const METER: Guid = Guid(0xC02216F6, 0x8C67, 0x4B5B, [0x9D, 0x00, 0xD0, 0x08, 0xE7, 0x3E, 0x00, 0x64]);
const IMAGING_CLASS: Guid = Guid(0xCACAF262, 0x9370, 0x4615, [0xA1, 0x3B, 0x9F, 0x55, 0x39, 0xDA, 0x4C, 0x0A]);
const IMAGING: Guid = Guid(0xEC5EC8A9, 0xC395, 0x4314, [0x9C, 0x77, 0x54, 0xD7, 0xA9, 0x35, 0xFF, 0x70]);
const PIXELS_PBGRA: Guid = Guid(0x6FDDC324, 0x4E03, 0x4BFE, [0xB1, 0x85, 0x3D, 0x77, 0x76, 0x8D, 0xC9, 0x10]);
const STREAM: Guid = Guid(0x0C, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);

/// An album picture: blue-green-red-alpha pixels, already multiplied by alpha.
#[derive(PartialEq)]
pub struct Art {
    pub w: usize,
    pub h: usize,
    pub pixels: Vec<u32>,
}

/// Where a song is, as its app last said it. Times are Windows ticks (ten million a second).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Timeline {
    pub start: i64,
    pub end: i64,
    pub position: i64,
    pub updated: i64, // when the app said so, counted from 1601
    pub rate: f64,
    pub can_seek: bool,
}

/// The time now, counted like `Timeline::updated`.
pub fn ticks_now() -> i64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    (since.as_nanos() / 100) as i64 + 116_444_736_000_000_000
}

impl Timeline {
    /// Seconds into the song at `now`. Apps only say where they are now and then, so while it plays
    /// the time since then is added.
    pub fn seconds(&self, now: i64, playing: bool) -> f64 {
        let since = now.saturating_sub(self.updated);
        // an app that never gives the time says 1601, and nothing can be added to that
        let passed = if playing && (0..24 * 3600 * 10_000_000).contains(&since) { (since as f64 * self.rate) as i64 } else { 0 };
        let at = self.position.saturating_add(passed).clamp(self.start, self.end);
        (at - self.start) as f64 / 1e7
    }

    pub fn length(&self) -> f64 {
        (self.end - self.start) as f64 / 1e7
    }
}

#[derive(Clone, Default, PartialEq)]
pub struct Now {
    pub timeline: Option<Timeline>,
    pub has_media: bool,
    pub title: String,
    pub artist: String,
    pub app: String,
    pub playing: bool,
    pub art: Option<Arc<Art>>,
    pub volume: Option<f32>, // 0..1, None if there is no sound device
    pub muted: bool,
}

pub enum Command {
    Wake,
    Toggle,
    Next,
    Previous,
    Seek(i64),
    Volume(f32),
    VolumeBy(f32),
    Mute,
}

#[derive(Default)]
pub struct Shared {
    now: Mutex<Now>,
    version: AtomicU32,
    peak: AtomicU32,
    open: AtomicBool,
}

/// The island's side of the connection.
pub struct Link {
    shared: Arc<Shared>,
    commands: Sender<Command>,
    seen: u32,
}

impl Link {
    pub fn start() -> Link {
        let shared = Arc::new(Shared::default());
        let (commands, receiver) = channel();
        let theirs = shared.clone();
        std::thread::spawn(move || unsafe { work(theirs, receiver) });
        Link { shared, commands, seen: 0 }
    }

    pub fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }

    /// The newest information, only if it changed since the last call.
    pub fn news(&mut self) -> Option<Now> {
        let version = self.shared.version.load(Ordering::Acquire);
        if version == self.seen {
            return None;
        }
        self.seen = version;
        self.shared.now.lock().ok().map(|now| now.clone())
    }

    /// How loud the speakers are right now, 0..1 (only measured while open and playing).
    pub fn peak(&self) -> f32 {
        f32::from_bits(self.shared.peak.load(Ordering::Relaxed))
    }

    /// Open islands get fresher information.
    pub fn set_open(&self, open: bool) {
        if self.shared.open.swap(open, Ordering::Relaxed) != open && open {
            self.send(Command::Wake);
        }
    }
}

// ---------------------------------------------------------------- plumbing

unsafe fn slot<F>(object: Ptr, index: usize) -> F {
    let table = *(object as *const *const *const c_void);
    transmute_copy(&*table.add(index))
}

/// A reference to a Windows object, released when dropped.
struct Com(Ptr);

impl Drop for Com {
    fn drop(&mut self) {
        unsafe {
            let release: unsafe extern "system" fn(Ptr) -> u32 = slot(self.0, 2);
            release(self.0);
        }
    }
}

impl Com {
    /// Wraps an object a call handed back, if the call worked and gave one.
    fn take(result: i32, object: Ptr) -> Option<Com> {
        (result >= 0 && !object.is_null()).then(|| Com(object))
    }

    unsafe fn query(&self, iid: &Guid) -> Option<Com> {
        let f: unsafe extern "system" fn(Ptr, *const Guid, *mut Ptr) -> i32 = slot(self.0, 0);
        let mut out = null_mut();
        let result = f(self.0, iid, &mut out);
        Com::take(result, out)
    }

    /// Calls a function that hands back another object.
    unsafe fn get(&self, index: usize) -> Option<Com> {
        let f: unsafe extern "system" fn(Ptr, *mut Ptr) -> i32 = slot(self.0, index);
        let mut out = null_mut();
        let result = f(self.0, &mut out);
        Com::take(result, out)
    }

    /// Calls a function that fills in a plain value.
    unsafe fn value<T: Default>(&self, index: usize) -> Option<T> {
        let f: unsafe extern "system" fn(Ptr, *mut T) -> i32 = slot(self.0, index);
        let mut out = T::default();
        (f(self.0, &mut out) >= 0).then_some(out)
    }
}

struct Api {
    initialize: unsafe extern "system" fn(u32) -> i32,
    factory: unsafe extern "system" fn(isize, *const Guid, *mut Ptr) -> i32,
    new_string: unsafe extern "system" fn(*const u16, u32, *mut isize) -> i32,
    delete_string: unsafe extern "system" fn(isize) -> i32,
    string_text: unsafe extern "system" fn(isize, *mut u32) -> *const u16,
    create: unsafe extern "system" fn(*const Guid, Ptr, u32, *const Guid, *mut Ptr) -> i32,
    stream: unsafe extern "system" fn(Ptr, *const Guid, *mut Ptr) -> i32,
}

impl Api {
    unsafe fn load() -> Option<Api> {
        unsafe fn find<F>(library: &str, name: &[u8]) -> Option<F> {
            let address = lookup(library, name);
            (!address.is_null()).then(|| transmute_copy(&address))
        }
        Some(Api {
            initialize: find("combase.dll", b"RoInitialize\0")?,
            factory: find("combase.dll", b"RoGetActivationFactory\0")?,
            new_string: find("combase.dll", b"WindowsCreateString\0")?,
            delete_string: find("combase.dll", b"WindowsDeleteString\0")?,
            string_text: find("combase.dll", b"WindowsGetStringRawBuffer\0")?,
            create: find("ole32.dll", b"CoCreateInstance\0")?,
            stream: find("shcore.dll", b"CreateStreamOverRandomAccessStream\0")?,
        })
    }

    unsafe fn text(&self, object: &Com, index: usize) -> String {
        let Some(handle) = object.value::<isize>(index) else { return String::new() };
        let mut length = 0;
        let start = (self.string_text)(handle, &mut length);
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(start, length as usize));
        (self.delete_string)(handle);
        text
    }

    unsafe fn instance(&self, class: &Guid, iid: &Guid) -> Option<Com> {
        let mut out = null_mut();
        let result = (self.create)(class, null_mut(), 23, iid, &mut out);
        Com::take(result, out)
    }
}

/// Waits (at most two seconds) for a Windows "async" operation to finish.
unsafe fn finish(operation: &Com) -> bool {
    let Some(info) = operation.query(&ASYNC_INFO) else { return false };
    let started = Instant::now();
    loop {
        match info.value::<i32>(7) {
            Some(0) if started.elapsed() < Duration::from_secs(2) => sleep(Duration::from_millis(5)),
            Some(1) => return true,
            _ => {
                let cancel: unsafe extern "system" fn(Ptr) -> i32 = slot(info.0, 9);
                cancel(info.0);
                return false;
            }
        }
    }
}

unsafe fn result_object(operation: Option<Com>) -> Option<Com> {
    let operation = operation?;
    if !finish(&operation) {
        return None;
    }
    operation.get(8)
}

// ---------------------------------------------------------------- the worker

struct Worker {
    api: Api,
    manager: Option<Com>,
    session: Option<Com>, // the app shown, and so the one the buttons control
    devices: Option<Com>,
    volume: Option<Com>,
    meter: Option<Com>,
    now: Now,
    art_checks: u8, // the picture often arrives a moment after the title
}

impl Worker {
    unsafe fn session_manager(&self) -> Option<Com> {
        let name: Vec<u16> = "Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager".encode_utf16().chain(Some(0)).collect();
        let mut string = 0;
        (self.api.new_string)(name.as_ptr(), name.len() as u32 - 1, &mut string);
        let mut out = null_mut();
        let result = (self.api.factory)(string, &SESSION_MANAGER_STATICS, &mut out);
        (self.api.delete_string)(string);
        result_object(Com::take(result, out)?.get(6))
    }

    /// The app to show: one that is really playing, then the one shown before, then Windows' choice.
    unsafe fn choose(&self) -> Option<Com> {
        let manager = self.manager.as_ref()?;
        let mut sessions: Vec<Com> = manager.get(6).into_iter().collect(); // Windows' choice first
        if let Some(list) = manager.get(7) {
            let at: unsafe extern "system" fn(Ptr, u32, *mut Ptr) -> i32 = slot(list.0, 6);
            for i in 0..list.value::<u32>(7).unwrap_or(0).min(16) {
                let mut out = null_mut();
                let result = at(list.0, i, &mut out);
                sessions.extend(Com::take(result, out));
            }
        }
        // the one shown before goes first among those playing too, so two players never flip back and forth
        let shown = |s: &Com| self.api.text(s, 6) == self.now.app;
        let best = sessions
            .iter()
            .position(|s| playing(s) && shown(s))
            .or_else(|| sessions.iter().position(|s| playing(s)))
            .or_else(|| sessions.iter().position(|s| shown(s)));
        (!sessions.is_empty()).then(|| sessions.swap_remove(best.unwrap_or(0)))
    }

    unsafe fn read_media(&mut self) {
        if self.manager.is_none() {
            self.manager = self.session_manager();
        }
        self.session = self.choose();
        let Some(session) = &self.session else {
            let keep = (self.now.volume, self.now.muted);
            self.now = Now { volume: keep.0, muted: keep.1, ..Now::default() };
            return;
        };
        let app = self.api.text(session, 6);
        let playing = playing(session);
        let timeline = timeline(session);
        let Some(media) = result_object(session.get(7)) else { return };
        let title = self.api.text(&media, 6);
        let artist = self.api.text(&media, 9);
        if title != self.now.title || artist != self.now.artist || app != self.now.app {
            self.now.art = None;
            self.art_checks = 3;
        }
        self.now.has_media = !title.is_empty();
        self.now.title = title;
        self.now.artist = artist;
        self.now.app = app;
        self.now.playing = playing;
        self.now.timeline = timeline;
        if self.art_checks > 0 {
            self.art_checks -= 1;
            if let Some(art) = self.read_art(&media) {
                self.now.art = Some(Arc::new(art));
            }
        }
    }

    /// Decodes the album picture and shrinks it so its short side is 128 pixels.
    unsafe fn read_art(&self, media: &Com) -> Option<Art> {
        let reference = media.get(15)?;
        let random = result_object(reference.get(6))?;
        let mut out = null_mut();
        let result = (self.api.stream)(random.0, &STREAM, &mut out);
        let stream = Com::take(result, out)?;
        let imaging = self.api.instance(&IMAGING_CLASS, &IMAGING)?;

        let decode: unsafe extern "system" fn(Ptr, Ptr, *const Guid, u32, *mut Ptr) -> i32 = slot(imaging.0, 4);
        let mut out = null_mut();
        let result = decode(imaging.0, stream.0, null(), 0, &mut out);
        let decoder = Com::take(result, out)?;

        let frame_at: unsafe extern "system" fn(Ptr, u32, *mut Ptr) -> i32 = slot(decoder.0, 13);
        let mut out = null_mut();
        let result = frame_at(decoder.0, 0, &mut out);
        let frame = Com::take(result, out)?;

        let size: unsafe extern "system" fn(Ptr, *mut u32, *mut u32) -> i32 = slot(frame.0, 3);
        let (mut w, mut h) = (0u32, 0u32);
        if size(frame.0, &mut w, &mut h) < 0 || w == 0 || h == 0 {
            return None;
        }
        let shrink = 128.0 / w.min(h) as f32;
        let w = ((w as f32 * shrink).round() as u32).clamp(1, 512);
        let h = ((h as f32 * shrink).round() as u32).clamp(1, 512);

        let scaler = imaging.get(11)?;
        let scale: unsafe extern "system" fn(Ptr, Ptr, u32, u32, u32) -> i32 = slot(scaler.0, 8);
        if scale(scaler.0, frame.0, w, h, 3) < 0 {
            return None;
        }
        let converter = imaging.get(10)?;
        let convert: unsafe extern "system" fn(Ptr, Ptr, *const Guid, u32, Ptr, f64, u32) -> i32 = slot(converter.0, 8);
        if convert(converter.0, scaler.0, &PIXELS_PBGRA, 0, null_mut(), 0.0, 0) < 0 {
            return None;
        }
        let copy: unsafe extern "system" fn(Ptr, *const c_void, u32, u32, *mut u8) -> i32 = slot(converter.0, 7);
        let mut pixels = vec![0u32; (w * h) as usize];
        if copy(converter.0, null(), w * 4, w * h * 4, pixels.as_mut_ptr().cast()) < 0 {
            return None;
        }
        Some(Art { w: w as usize, h: h as usize, pixels })
    }

    /// Asks for the current speakers again, so switching to headphones is noticed.
    unsafe fn find_speakers(&mut self) {
        self.volume = None;
        self.meter = None;
        if self.devices.is_none() {
            self.devices = self.api.instance(&DEVICE_ENUMERATOR_CLASS, &DEVICE_ENUMERATOR);
        }
        let Some(devices) = &self.devices else { return };
        let default: unsafe extern "system" fn(Ptr, i32, i32, *mut Ptr) -> i32 = slot(devices.0, 4);
        let mut out = null_mut();
        let result = default(devices.0, 0, 1, &mut out);
        let Some(device) = Com::take(result, out) else { return };
        let activate = |iid: &Guid| {
            let f: unsafe extern "system" fn(Ptr, *const Guid, u32, Ptr, *mut Ptr) -> i32 = slot(device.0, 3);
            let mut out = null_mut();
            let result = f(device.0, iid, 23, null_mut(), &mut out);
            Com::take(result, out)
        };
        self.volume = activate(&ENDPOINT_VOLUME);
        self.meter = activate(&METER);
    }

    unsafe fn read_volume(&mut self) {
        self.now.volume = self.volume.as_ref().and_then(|v| v.value::<f32>(9));
        self.now.muted = self.volume.as_ref().and_then(|v| v.value::<i32>(15)).unwrap_or(0) != 0;
    }

    unsafe fn set_volume(&mut self, level: f32) {
        let Some(volume) = &self.volume else { return };
        let set: unsafe extern "system" fn(Ptr, f32, *const Guid) -> i32 = slot(volume.0, 7);
        set(volume.0, level.clamp(0.0, 1.0), null());
        if self.now.muted {
            self.set_mute(false);
        }
    }

    unsafe fn set_mute(&mut self, mute: bool) {
        let Some(volume) = &self.volume else { return };
        let set: unsafe extern "system" fn(Ptr, i32, *const Guid) -> i32 = slot(volume.0, 14);
        set(volume.0, mute as i32, null());
        self.now.muted = mute;
    }

    unsafe fn press(&self, index: usize) {
        let Some(session) = &self.session else { return };
        if let Some(operation) = session.get(index) {
            finish(&operation);
        }
    }

    unsafe fn seek(&self, ticks: i64) {
        let Some(session) = &self.session else { return };
        let change: unsafe extern "system" fn(Ptr, i64, *mut Ptr) -> i32 = slot(session.0, 24);
        let mut out = null_mut();
        let result = change(session.0, ticks, &mut out);
        if let Some(operation) = Com::take(result, out) {
            finish(&operation);
        }
    }

    unsafe fn peak(&self) -> f32 {
        self.meter.as_ref().and_then(|m| m.value::<f32>(3)).unwrap_or(0.0)
    }
}

unsafe fn playing(session: &Com) -> bool {
    session.get(9).and_then(|info| info.value::<i32>(7)) == Some(4)
}

/// None for anything without a length (radio, live video) or one that makes no sense.
unsafe fn timeline(session: &Com) -> Option<Timeline> {
    let times = session.get(8)?;
    let info = session.get(9);
    let can_seek = info.as_ref().and_then(|i| i.get(6)).and_then(|c| c.value::<u8>(20)) == Some(1);
    // the speed is an optional value: an object holding a number, or nothing
    let rate = info.and_then(|i| i.get(10)).and_then(|r| r.value::<f64>(6)).filter(|r| (0.1..=8.0).contains(r)).unwrap_or(1.0);
    let t = Timeline { start: times.value(6)?, end: times.value(7)?, position: times.value(10)?, updated: times.value(11)?, rate, can_seek };
    (t.start >= 0 && t.end > t.start && t.length() < 24.0 * 3600.0).then_some(t)
}

fn publish(shared: &Shared, now: &Now) {
    let Ok(mut current) = shared.now.lock() else { return };
    if *current != *now || shared.version.load(Ordering::Relaxed) == 0 {
        *current = now.clone();
        shared.version.fetch_add(1, Ordering::Release);
    }
}

unsafe fn work(shared: Arc<Shared>, commands: Receiver<Command>) {
    let Some(api) = Api::load() else { return };
    (api.initialize)(1);
    let mut w = Worker { api, manager: None, session: None, devices: None, volume: None, meter: None, now: Now::default(), art_checks: 0 };
    let mut next_look = Instant::now();
    loop {
        let open = shared.open.load(Ordering::Relaxed);
        if Instant::now() >= next_look {
            w.find_speakers();
            w.read_volume();
            w.read_media();
            publish(&shared, &w.now);
            next_look = Instant::now() + Duration::from_millis(if shared.open.load(Ordering::Relaxed) { 1000 } else { 3000 });
        }
        // the loudness meter only runs while there are bars to move
        let metering = open && w.now.playing;
        let mut wait = next_look.saturating_duration_since(Instant::now());
        if metering {
            wait = wait.min(Duration::from_millis(66));
        }
        match commands.recv_timeout(wait) {
            Ok(command) => {
                match command {
                    Command::Wake => next_look = Instant::now(),
                    Command::Volume(level) => w.set_volume(level),
                    Command::VolumeBy(step) => {
                        w.read_volume();
                        if let Some(level) = w.now.volume {
                            w.set_volume(level + step);
                        }
                    }
                    Command::Mute => w.set_mute(!w.now.muted),
                    Command::Seek(ticks) => {
                        w.seek(ticks);
                        sleep(Duration::from_millis(200));
                        next_look = Instant::now();
                    }
                    Command::Toggle | Command::Next | Command::Previous => {
                        w.press(match command { Command::Next => 16, Command::Previous => 17, _ => 20 });
                        sleep(Duration::from_millis(200)); // give the music app a moment
                        next_look = Instant::now();
                    }
                }
                w.read_volume();
                publish(&shared, &w.now);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        let peak = if metering { w.peak() } else { 0.0 };
        shared.peak.store(peak.to_bits(), Ordering::Relaxed);
    }
}
