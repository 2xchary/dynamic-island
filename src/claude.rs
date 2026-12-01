// What Claude Code's sessions report (one of the signals in ai.rs). Claude Code keeps one small file per running session in
// ~/.claude/sessions with its process number and a status. The island only reads
// those two things (never conversations) and changes nothing. Only when its hooks are switched on
// (hooks.rs) does Claude Code also hand it the tools and commands it uses; see ask.rs.

use crate::ai::Status;

#[link(name = "kernel32")]
extern "system" {
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
    fn GetExitCodeProcess(process: isize, code: *mut u32) -> i32;
    fn CloseHandle(handle: isize) -> i32;
}

fn running(pid: u32) -> bool {
    unsafe {
        let process = OpenProcess(0x1000, 0, pid); // only "may ask basic facts"
        if process == 0 {
            return false;
        }
        let mut code = 0;
        let ok = GetExitCodeProcess(process, &mut code) != 0;
        CloseHandle(process);
        ok && code == 259 // still active
    }
}

fn after<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.find(key).map(|i| &text[i + key.len()..])
}

// Claude Code writes one of four words: busy, waiting (for you), idle, or shell
// (reply finished, a background command still going). Anything else counts as done.
fn meaning(word: &str) -> Status {
    match word {
        "busy" => Status::Working,
        "waiting" => Status::NeedsYou,
        _ => Status::Done,
    }
}

/// The raw word of one session that is still running.
fn read_one(text: &str) -> Option<&str> {
    let pid: u32 = after(text, "\"pid\":")?.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()?;
    let word = after(text, "\"status\":\"")?.split('"').next()?;
    if !running(pid) {
        return None;
    }
    Some(word)
}

/// The raw words of every running session.
fn words() -> Vec<String> {
    texts().iter().filter_map(|text| read_one(text).map(str::to_owned)).collect()
}

/// The raw word of one session, if it is still running.
pub fn status_of(session: &str) -> Option<String> {
    let mine = |text: &str| crate::json::parse(text).is_some_and(|n| n.word("sessionId") == Some(session));
    texts().iter().filter(|text| mine(text)).find_map(|text| read_one(text).map(str::to_owned))
}

fn texts() -> Vec<String> {
    let folder = std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("USERPROFILE").map(|home| std::path::Path::new(&home).join(".claude")));
    let Some(Ok(files)) = folder.map(|f| std::fs::read_dir(f.join("sessions"))) else { return Vec::new() };
    files
        .flatten()
        .map(|file| file.path())
        .filter(|path| path.extension().is_some_and(|e| e == "json"))
        .filter_map(|path| std::fs::read_to_string(path).ok())
        .collect()
}

/// What each running session is doing.
pub fn sessions() -> Vec<Status> {
    words().iter().map(|w| meaning(w)).collect()
}
