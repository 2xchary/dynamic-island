// Is Claude working or done? Claude Code keeps one small file per running session in
// ~/.claude/sessions with its process number and a status. The island only reads
// those two things (never conversations) and changes nothing.

use std::time::Instant;

#[link(name = "kernel32")]
extern "system" {
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
    fn GetExitCodeProcess(process: isize, code: *mut u32) -> i32;
    fn CloseHandle(handle: isize) -> i32;
}

/// Ordered so that the most important state of several sessions wins.
#[derive(Clone, Copy, PartialEq, PartialOrd, Debug, Default)]
pub enum Status {
    #[default]
    Closed, // no Claude session is running
    Done,
    Working,
    NeedsYou,
}

#[derive(Default)]
pub struct Watch {
    pub status: Status,
    pub counts: [usize; 3], // sessions working, needing you, done
    read_at: Option<Instant>,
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
pub fn words() -> Vec<String> {
    let folder = std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("USERPROFILE").map(|home| std::path::Path::new(&home).join(".claude")));
    let Some(Ok(files)) = folder.map(|f| std::fs::read_dir(f.join("sessions"))) else { return Vec::new() };
    files
        .flatten()
        .map(|file| file.path())
        .filter(|path| path.extension().is_some_and(|e| e == "json"))
        .filter_map(|path| std::fs::read_to_string(path).ok())
        .filter_map(|text| read_one(&text).map(str::to_owned))
        .collect()
}

fn best(words: &[String], replying: usize) -> Status {
    // A chat writing a reply in the Claude window counts as working (cloud chats leave no file).
    let window = if replying > 0 { Status::Working } else { Status::Closed };
    words.iter().map(|w| meaning(w)).fold(window, |best, s| if s > best { s } else { best })
}

pub fn read() -> Status {
    best(&words(), crate::screen::look_now().unwrap_or(0))
}

impl Watch {
    /// Looks again if a second has passed. Returns true if the answer changed.
    pub fn update(&mut self) -> bool {
        if self.read_at.is_some_and(|t| t.elapsed().as_secs_f32() < 1.0) {
            return false;
        }
        self.read_at = Some(Instant::now());
        let words = words();
        let replying = crate::screen::replying();
        self.counts = [Status::Working, Status::NeedsYou, Status::Done].map(|s| words.iter().filter(|w| meaning(w) == s).count());
        // A Code session on screen shows the same button, so take the larger count, not the sum.
        self.counts[0] = self.counts[0].max(replying);
        let now = best(&words, replying);
        let changed = now != self.status;
        self.status = now;
        changed
    }
}
