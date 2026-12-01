// Starting with Windows. Each normal run makes sure the island is listed in the user's
// sign-in programs (HKCU\...\Run), pointing at wherever this copy lives. It can be switched
// off in Settings > Apps > Startup, which Windows remembers separately.

#[link(name = "advapi32")]
extern "system" {
    fn RegSetKeyValueW(key: isize, subkey: *const u16, name: *const u16, kind: u32, data: *const u8, size: u32) -> i32;
}

const CURRENT_USER: isize = 0x8000_0001u32 as i32 as isize;
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

pub fn register() {
    let Ok(exe) = std::env::current_exe() else { return };
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (subkey, name, command) = (wide(RUN), wide("Dynamic Island"), wide(&format!("\"{}\"", exe.display())));
    let result = unsafe { RegSetKeyValueW(CURRENT_USER, subkey.as_ptr(), name.as_ptr(), 1, command.as_ptr() as *const u8, (command.len() * 2) as u32) };
    println!("start with windows: {}", if result == 0 { "on" } else { "could not set" });
}
