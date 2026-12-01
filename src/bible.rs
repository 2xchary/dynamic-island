// The Bible card opens the Life Bible app (by Tecarta).
// The app offers no way to jump to a chapter or to read plan progress from outside,
// so the island only starts it.

const APP: &str = "shell:AppsFolder\\TecartaInc.LifeBible_bgv8qg3v5p2fe!bible";

#[link(name = "shell32")]
extern "system" {
    fn ShellExecuteW(window: isize, verb: *const u16, file: *const u16, parameters: *const u16, folder: *const u16, show: i32) -> isize;
}

/// Asks Explorer to start the app, so this thread needs no COM setup. The result goes to
/// the log: 32 or less means it failed.
pub fn open() {
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (verb, explorer, app) = (wide("open"), wide("explorer.exe"), wide(APP));
    let result = unsafe { ShellExecuteW(0, verb.as_ptr(), explorer.as_ptr(), app.as_ptr(), std::ptr::null(), 1) };
    println!("life bible open: {result}");
}
