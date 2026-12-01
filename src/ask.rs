// What Claude Code's hooks tell the island (see hooks.rs): what Claude is doing, and the permission
// requests that can be answered from the island. All of it stays in memory and is never written down.
//
// An answer must never happen by accident or by another program, so (Guard):
//   - the request must have been fully in view for a while before a press counts,
//   - the press must come from a real mouse or touchpad, not from a program,
//   - it must be held on the button; letting go, sliding off, or anything changing cancels it,
//   - a request that cannot be shown completely cannot be answered here at all.

use crate::json::{self, Kind, Node};
use std::fs::File;
use std::io::{Read, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// The longest event worth reading.
pub const LONGEST: usize = 1 << 20;
/// How long a request is held before Claude's own question is left to stand alone.
pub const HELD: Duration = Duration::from_secs(280);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Answer {
    Allow,
    Deny,
}

/// One permission request.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub id: u64,
    pub title: String,
    pub place: String,          // the folder Claude works in
    pub detail: Option<String>, // everything it wants to do, or None if that cannot be shown here
    session: String,
    tool: String,
    input: u64,                 // a fingerprint of what it would do (the whole could be long)
    answer: Option<Answer>,
    waited: bool,               // Claude's session file has said it waits for this
    ready_since: Option<Instant>, // and since when it no longer does
}

/// What one session is doing.
struct Doing {
    session: String,
    text: String,
    at: Instant,
    over: bool,
}

#[derive(Default)]
struct Inner {
    last_id: u64,
    asks: Vec<Ask>,
    doing: Vec<Doing>,
    off: bool,
}

#[derive(Clone, Default)]
pub struct Shared(Arc<Mutex<Inner>>);

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    /// The oldest request still waiting, leaving out those put off, and how many wait.
    pub fn waiting(&self, put_off: &[u64]) -> (Option<Ask>, usize) {
        let inner = self.lock();
        let open: Vec<&Ask> = inner.asks.iter().filter(|a| a.answer.is_none() && !put_off.contains(&a.id)).collect();
        (open.first().map(|&a| a.clone()), open.len())
    }

    /// What Claude is doing right now, in a few words.
    pub fn doing(&self, now: Instant) -> Option<String> {
        let mut inner = self.lock();
        // an event may have been missed, so nothing stays for ever
        inner.doing.retain(|d| now.saturating_duration_since(d.at) < Duration::from_secs(if d.over { 8 } else { 600 }));
        inner.doing.iter().max_by_key(|d| (!d.over, d.at)).map(|d| d.text.clone())
    }

    /// Once per request, and only while it still waits.
    pub fn answer(&self, id: u64, answer: Answer) -> bool {
        match self.lock().asks.iter_mut().find(|a| a.id == id && a.answer.is_none() && a.detail.is_some()) {
            Some(ask) => {
                ask.answer = Some(answer);
                true
            }
            None => false,
        }
    }

    /// Claude switched off in the settings: every request goes straight back to Claude.
    pub fn switch(&self, on: bool) {
        let mut inner = self.lock();
        inner.off = !on;
        if inner.off {
            inner.asks.clear();
            inner.doing.clear();
        }
    }

    /// Takes one event in. Some(id) = a permission request to wait for.
    pub fn event(&self, text: &str, now: Instant) -> Option<u64> {
        let node = json::parse(text)?;
        let session = node.word("session_id")?.to_string();
        let mut inner = self.lock();
        if inner.off {
            return None;
        }
        let tool = node.word("tool_name").unwrap_or("");
        let nothing = Node { kind: Kind::Object(Vec::new()), start: 0, end: 0 };
        let input = node.get("tool_input").unwrap_or(&nothing);
        match node.word("hook_event_name")? {
            "PermissionRequest" => {
                if tool.is_empty() || inner.asks.len() >= 12 {
                    return None;
                }
                inner.last_id += 1;
                let ask = Ask {
                    id: inner.last_id,
                    title: title(tool),
                    place: place(node.word("cwd").unwrap_or("")),
                    detail: node.get("tool_input").and_then(|input| detail(tool, input)),
                    session,
                    tool: tool.into(),
                    input: fingerprint(&input.kind),
                    answer: None,
                    waited: false,
                    ready_since: None,
                };
                inner.asks.push(ask);
                return Some(inner.last_id);
            }
            "PreToolUse" => {
                inner.doing.retain(|d| d.session != session);
                inner.doing.push(Doing { session, text: words(tool, input), at: now, over: false });
            }
            "PostToolUse" => {
                // that very request was answered in Claude
                let used = fingerprint(&input.kind);
                inner.asks.retain(|a| a.answer.is_some() || a.session != session || a.tool != tool || a.input != used);
                if let Some(d) = inner.doing.iter_mut().find(|d| d.session == session) {
                    (d.at, d.over) = (now, true);
                }
            }
            "Stop" | "UserPromptSubmit" | "SessionEnd" => {
                inner.asks.retain(|a| a.answer.is_some() || a.session != session);
                inner.doing.retain(|d| d.session != session);
            }
            _ => {}
        }
        None
    }

    /// Gives a request up once Claude's own session file said it was waiting and no longer does.
    fn look_at_session(&self, id: u64, status: Option<&str>, now: Instant) {
        let mut inner = self.lock();
        let Some(ask) = inner.asks.iter_mut().find(|a| a.id == id) else { return };
        match status {
            Some("waiting") => (ask.waited, ask.ready_since) = (true, None),
            Some(_) if ask.waited => {
                let since = *ask.ready_since.get_or_insert(now);
                if ask.answer.is_none() && now.saturating_duration_since(since) >= Duration::from_secs(2) {
                    inner.asks.retain(|a| a.id != id);
                }
            }
            _ => {}
        }
    }

    fn take(&self, id: u64) {
        self.lock().asks.retain(|a| a.id != id);
    }
}

// ---------------------------------------------------------------- in words

/// A value without its place in the text, so two can be compared.
fn plain(kind: &Kind) -> Kind {
    let node = |n: &Node| Node { kind: plain(&n.kind), start: 0, end: 0 };
    match kind {
        Kind::List(list) => Kind::List(list.iter().map(node).collect()),
        Kind::Object(members) => Kind::Object(members.iter().map(|m| json::Member { start: 0, key: m.key.clone(), value: node(&m.value) }).collect()),
        other => other.clone(),
    }
}

fn fingerprint(kind: &Kind) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut sum = std::collections::hash_map::DefaultHasher::new();
    plain(kind).hash(&mut sum);
    sum.finish()
}

fn file(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

/// The last two parts of a folder's path.
fn place(path: &str) -> String {
    let parts: Vec<&str> = path.split(['\\', '/']).filter(|p| !p.is_empty()).collect();
    clean(&parts[parts.len().saturating_sub(2)..].join(" \u{203A} "))
}

/// One line, without anything that could disturb the picture.
fn clean(text: &str) -> String {
    text.lines().next().unwrap_or("").chars().filter(|c| !c.is_control() && !matches!(*c as u32, 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x206F | 0xFEFF)).take(80).collect()
}

/// "mcp__server__some_tool" as "some tool".
fn spoken(tool: &str) -> String {
    if tool.starts_with("mcp__") { tool.rsplit("__").next().unwrap_or(tool).replace('_', " ") } else { tool.into() }
}

/// What a step is, in a few words for the bar.
fn words(tool: &str, input: &Node) -> String {
    let of = |key: &str| input.word(key).unwrap_or("");
    let named = |verb: &str, name: &str| if name.is_empty() { verb.to_string() } else { format!("{verb} {name}") };
    clean(&match tool {
        "Bash" | "PowerShell" => {
            let what = if of("description").is_empty() { of("command") } else { of("description") };
            if what.is_empty() { "Running a command".into() } else { what.into() }
        }
        "Edit" | "MultiEdit" => named("Editing", file(of("file_path"))),
        "Write" => named("Writing", file(of("file_path"))),
        "NotebookEdit" => named("Editing", file(of("notebook_path"))),
        "Read" => named("Reading", file(of("file_path"))),
        "Grep" | "Glob" => "Searching files".into(),
        "WebSearch" => "Searching the web".into(),
        "WebFetch" => "Reading a web page".into(),
        "Agent" | "Task" => "Using a helper".into(),
        "AskUserQuestion" => "Has a question".into(),
        "ExitPlanMode" => "Has a plan".into(),
        other => named("Using", &spoken(other)),
    })
}

fn title(tool: &str) -> String {
    clean(&match tool {
        "Bash" | "PowerShell" => "Claude wants to run a command".into(),
        "Edit" | "MultiEdit" | "NotebookEdit" => "Claude wants to change a file".into(),
        "Write" => "Claude wants to write a file".into(),
        "AskUserQuestion" => "Claude has a question".into(),
        "ExitPlanMode" => "Claude has a plan to show you".into(),
        other => format!("Claude wants to use {}", spoken(other)),
    })
}

/// Everything the request would do, or None if it cannot be shown completely and truthfully.
fn detail(tool: &str, input: &Node) -> Option<String> {
    if matches!(tool, "AskUserQuestion" | "ExitPlanMode") {
        return None; // these want more than a yes or no
    }
    let Kind::Object(members) = &input.kind else { return None };
    let shell = matches!(tool, "Bash" | "PowerShell");
    let mut lines: Vec<String> = Vec::new();
    if shell {
        lines.push(input.word("command")?.to_string());
    } else if tool.starts_with("mcp__") {
        lines.push(tool.into());
    }
    for m in members {
        // a command's description is only Claude's own words for it, and could say anything
        if shell && matches!(m.key.as_str(), "command" | "description") {
            continue;
        }
        lines.push(format!("{}: {}", m.key, shown(&m.value.kind)));
    }
    let text = lines.join("\n");
    // only letters that look like what they are: no invisible or direction-changing ones
    let honest = |c: char| matches!(c, ' '..='~' | '\n' | '\u{C0}'..='\u{FF}');
    (text.chars().count() <= 900 && !text.trim().is_empty() && text.chars().all(honest)).then_some(text)
}

fn shown(kind: &Kind) -> String {
    match kind {
        Kind::Null => "null".into(),
        Kind::Bool(b) => b.to_string(),
        Kind::Number(n) => n.clone(),
        Kind::Text(t) => t.clone(),
        Kind::List(list) => format!("[{}]", list.iter().map(|n| shown(&n.kind)).collect::<Vec<_>>().join(", ")),
        Kind::Object(members) => format!("{{{}}}", members.iter().map(|m| format!("{}: {}", m.key, shown(&m.value.kind))).collect::<Vec<_>>().join(", ")),
    }
}

// ---------------------------------------------------------------- against accidents

pub const ARM: Duration = Duration::from_millis(1000);
pub const HOLD_ALLOW: Duration = Duration::from_millis(1200);
pub const HOLD_DENY: Duration = Duration::from_millis(700);
/// A longer gap between two looks (a stutter, sleep) starts everything over.
const GAP: Duration = Duration::from_millis(250);

/// Decides whether a press on Allow or Deny is meant.
#[derive(Default)]
pub struct Guard {
    seen: Option<(u64, Instant)>, // the request in view, and since when
    hold: Option<(Answer, Instant)>,
    looked: Option<Instant>,
}

impl Guard {
    /// Called all the time with the request that is completely in view, if any.
    pub fn see(&mut self, id: Option<u64>, now: Instant) {
        let gap = self.looked.is_none_or(|t| now.saturating_duration_since(t) > GAP);
        self.looked = Some(now);
        if gap || self.seen.map(|s| s.0) != id {
            (self.seen, self.hold) = (id.map(|id| (id, now)), None);
        }
    }

    pub fn armed(&self, now: Instant) -> bool {
        self.seen.is_some_and(|(_, since)| now.saturating_duration_since(since) >= ARM)
    }

    /// The button went down here. `real` = by a mouse or touchpad, not by a program.
    pub fn press(&mut self, on: Option<Answer>, real: bool, now: Instant) {
        let fresh = self.looked.is_some_and(|t| now.saturating_duration_since(t) <= GAP);
        self.hold = on.filter(|_| real && fresh && self.armed(now)).map(|answer| (answer, now));
    }

    pub fn cancel(&mut self) {
        self.hold = None;
    }

    /// The button being held and how far along it is.
    pub fn holding(&self, now: Instant) -> Option<(Answer, f32)> {
        let (answer, since) = self.hold?;
        let whole = if answer == Answer::Allow { HOLD_ALLOW } else { HOLD_DENY };
        Some((answer, (now.saturating_duration_since(since).as_secs_f32() / whole.as_secs_f32()).min(1.0)))
    }

    /// Called right after `see`: an answer once it has been held long enough, and only once.
    pub fn look(&mut self, down: bool, over: Option<Answer>, now: Instant) -> Option<(u64, Answer)> {
        let (answer, part) = self.holding(now)?;
        if !down || over != Some(answer) {
            self.hold = None;
            return None;
        }
        if part < 1.0 {
            return None;
        }
        let id = self.seen?.0;
        *self = Guard { looked: Some(now), ..Guard::default() }; // the next one starts from nothing
        Some((id, answer))
    }
}

// ---------------------------------------------------------------- the line to the hooks

#[link(name = "kernel32")]
extern "system" {
    fn CreateNamedPipeW(name: *const u16, open: u32, mode: u32, most: u32, out: u32, inn: u32, wait: u32, security: *const u8) -> isize;
    fn ConnectNamedPipe(pipe: isize, overlapped: *mut u8) -> i32;
    fn PeekNamedPipe(pipe: isize, buffer: *mut u8, size: u32, read: *mut u32, total: *mut u32, left: *mut u32) -> i32;
    fn GetNamedPipeServerProcessId(pipe: isize, pid: *mut u32) -> i32;
    fn GetNamedPipeClientProcessId(pipe: isize, pid: *mut u32) -> i32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
    fn QueryFullProcessImageNameW(process: isize, flags: u32, name: *mut u16, size: *mut u32) -> i32;
    fn CloseHandle(handle: isize) -> i32;
    fn GetLastError() -> u32;
}

/// Each copy of the island has its own line, so a test run never answers for the real one.
pub fn pipe_name() -> Option<String> {
    let exe = std::env::current_exe().ok()?.to_str()?.to_lowercase();
    let sum = exe.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    Some(format!("\\\\.\\pipe\\dynamic-island-{sum:016x}"))
}

/// Whether the program at the other end is this same island.exe.
pub fn other_end_is_us(pipe: isize, as_server: bool) -> bool {
    unsafe {
        let mut pid = 0;
        let known = if as_server { GetNamedPipeClientProcessId(pipe, &mut pid) } else { GetNamedPipeServerProcessId(pipe, &mut pid) };
        let process = if known != 0 { OpenProcess(0x1000, 0, pid) } else { 0 };
        if process == 0 {
            return false;
        }
        let mut name = [0u16; 1024];
        let mut size = name.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, name.as_mut_ptr(), &mut size) != 0;
        CloseHandle(process);
        let Some(exe) = std::env::current_exe().ok().and_then(|p| p.to_str().map(str::to_lowercase)) else { return false };
        ok && String::from_utf16_lossy(&name[..size as usize]).to_lowercase() == exe
    }
}

/// Starts listening to the hooks on threads of its own.
pub fn start() -> Shared {
    let shared = Shared::default();
    let theirs = shared.clone();
    std::thread::spawn(move || {
        let Some(name) = pipe_name() else { return };
        let name = crate::win::wide(&name);
        let mut first = 0x0008_0000; // the very first end must be ours, or someone took the name
        loop {
            // both ways, bytes, waiting, never from another computer
            let pipe = unsafe { CreateNamedPipeW(name.as_ptr(), 3 | first, 8, 32, 4096, 65536, 0, std::ptr::null()) };
            if pipe == -1 {
                if first != 0 {
                    return; // no hooks rather than sharing a name
                }
                std::thread::sleep(Duration::from_millis(200));
                continue;
            }
            first = 0;
            let met = unsafe { ConnectNamedPipe(pipe, std::ptr::null_mut()) != 0 || GetLastError() == 535 };
            let file = unsafe { File::from_raw_handle(pipe as *mut _) }; // closes it when done
            if met {
                let shared = theirs.clone();
                std::thread::spawn(move || serve(file, &shared));
            }
        }
    });
    shared
}

fn serve(mut pipe: File, shared: &Shared) {
    let handle = pipe.as_raw_handle() as isize;
    if !other_end_is_us(handle, true) {
        return;
    }
    let mut size = [0u8; 4];
    if pipe.read_exact(&mut size).is_err() || u32::from_le_bytes(size) as usize > LONGEST {
        return;
    }
    let mut event = vec![0u8; u32::from_le_bytes(size) as usize];
    if pipe.read_exact(&mut event).is_err() {
        return;
    }
    let Ok(text) = String::from_utf8(event) else { return };
    let started = Instant::now();
    let Some(id) = shared.event(&text, started) else { return };
    let session = json::parse(&text).and_then(|n| n.word("session_id").map(str::to_string)).unwrap_or_default();
    drop(text);
    let mut turn = 0;
    loop {
        let answer = match shared.lock().asks.iter().find(|a| a.id == id) {
            Some(ask) => ask.answer,
            None => return, // answered in Claude, or given up
        };
        // the hook may have been stopped meanwhile
        let there = unsafe { PeekNamedPipe(handle, std::ptr::null_mut(), 0, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) != 0 };
        if let (Some(answer), true) = (answer, there) {
            let _ = pipe.write_all(if answer == Answer::Allow { b"a" } else { b"d" });
            let _ = pipe.sync_all(); // waits until the hook has read it
        }
        if answer.is_some() || !there || started.elapsed() >= HELD {
            shared.take(id);
            return;
        }
        turn += 1;
        if turn % 10 == 0 {
            shared.look_at_session(id, crate::claude::status_of(&session).as_deref(), Instant::now());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(t: Instant, ms: u64) -> Instant {
        t + Duration::from_millis(ms)
    }

    /// A guard that has had request 7 in view since `t`, looked at every 10 ms until `ms`.
    fn guard(t: Instant, ms: u64) -> Guard {
        let mut g = Guard::default();
        (0..=ms / 10).for_each(|i| g.see(Some(7), at(t, i * 10)));
        g
    }

    /// Holds from `from`, and returns when (if ever) it answers.
    fn held(g: &mut Guard, t: Instant, from: u64, how: impl Fn(u64) -> (Option<u64>, bool, Option<Answer>)) -> Option<(u64, u64, Answer)> {
        (1..400).find_map(|i| {
            let (id, down, over) = how(i * 10);
            g.see(id, at(t, from + i * 10));
            g.look(down, over, at(t, from + i * 10)).map(|(id, a)| (i * 10, id, a))
        })
    }

    const A: Option<Answer> = Some(Answer::Allow);
    const D: Option<Answer> = Some(Answer::Deny);

    #[test]
    fn a_meant_press_answers_once_after_the_hold() {
        let t = Instant::now();
        for (on, after) in [(A, 1200), (D, 700)] {
            let mut g = guard(t, 1000);
            g.press(on, true, at(t, 1000));
            assert_eq!(held(&mut g, t, 1000, |_| (Some(7), true, on)), Some((after, 7, on.unwrap())));
            // still holding: nothing more happens, for this request or the next
            assert_eq!(held(&mut g, t, 1000 + after, |_| (Some(8), true, on)), None);
        }
    }

    #[test]
    fn nothing_else_answers() {
        let t = Instant::now();
        let try_it = |seen: u64, on: Option<Answer>, real: bool, how: &dyn Fn(u64) -> (Option<u64>, bool, Option<Answer>)| {
            let mut g = guard(t, seen);
            g.press(on, real, at(t, seen));
            held(&mut g, t, seen, how)
        };
        let steady = |_: u64| (Some(7), true, A);
        assert!(try_it(1000, A, true, &steady).is_some());
        assert_eq!(try_it(1000, A, false, &steady), None); // pressed by a program
        assert_eq!(try_it(980, A, true, &steady), None); // too soon after it came into view
        assert_eq!(try_it(1000, None, true, &steady), None); // pressed beside it, then slid on
        assert_eq!(try_it(1000, D, true, &steady), None); // slid from the other button
        assert_eq!(try_it(1000, A, true, &|ms| (Some(7), ms != 600, A)), None); // let go for a moment
        assert_eq!(try_it(1000, A, true, &|ms| (Some(7), true, A.filter(|_| ms != 600))), None); // slid off and back
        assert_eq!(try_it(1000, A, true, &|ms| (Some(if ms < 600 { 7 } else { 8 }), true, A)), None); // replaced
        assert_eq!(try_it(1000, A, true, &|ms| (Some(7).filter(|_| ms != 600), true, A)), None); // gone and back
        let mut g = guard(t, 1000);
        assert_eq!(held(&mut g, t, 1000, steady), None); // held since before, never pressed on it
        g.press(A, true, at(t, 9000));
        assert!(g.holding(at(t, 9000)).is_none()); // not looked at for a long time
        let mut g = guard(t, 1000);
        g.press(A, true, at(t, 1000));
        g.see(Some(7), at(t, 3000)); // the computer stood still meanwhile
        assert_eq!(g.look(true, A, at(t, 3000)), None);
    }

    fn event(name: &str, tool: &str, input: &str) -> String {
        format!("{{\"session_id\":\"s1\",\"cwd\":\"C:\\\\x\\\\my\\\\app\",\"hook_event_name\":\"{name}\",\"tool_name\":\"{tool}\",\"tool_input\":{input}}}")
    }

    #[test]
    fn requests_come_and_go() {
        let (s, t) = (Shared::default(), Instant::now());
        let run = "{\"command\":\"cargo build\",\"description\":\"Nice\"}";
        let id = s.event(&event("PermissionRequest", "Bash", run), t).unwrap();
        let ask = s.waiting(&[]).0.unwrap();
        assert_eq!((ask.detail.as_deref(), ask.place.as_str()), (Some("cargo build"), "my \u{203A} app"));
        assert!(s.waiting(&[id]).0.is_none());
        s.event(&event("PostToolUse", "Bash", "{\"command\":\"other\"}"), t);
        assert_eq!(s.waiting(&[]).1, 1); // another step beside it
        s.event(&event("PostToolUse", "Bash", run), t);
        assert_eq!(s.waiting(&[]).1, 0);
        assert!(!s.answer(id, Answer::Allow));
        let id = s.event(&event("PermissionRequest", "Bash", run), t).unwrap();
        assert!(s.answer(id, Answer::Deny) && !s.answer(id, Answer::Allow));
        assert_eq!(s.waiting(&[]).1, 0);
        let id = s.event(&event("PermissionRequest", "Bash", run), t).unwrap();
        s.look_at_session(id, Some("busy"), t); // the file is a little behind
        s.look_at_session(id, Some("waiting"), t);
        s.look_at_session(id, Some("busy"), t);
        assert_eq!(s.waiting(&[]).1, 1);
        s.look_at_session(id, Some("busy"), at(t, 2100));
        assert_eq!(s.waiting(&[]).1, 0);
        for end in ["Stop", "UserPromptSubmit", "SessionEnd"] {
            s.event(&event("PermissionRequest", "Bash", run), t).unwrap();
            s.event(&event(end, "", "{}"), t);
            assert_eq!(s.waiting(&[]).1, 0);
        }
        s.event(&event("PermissionRequest", "Bash", run), t).unwrap();
        s.switch(false);
        assert!(s.waiting(&[]).1 == 0 && s.event(&event("PermissionRequest", "Bash", run), t).is_none());
    }

    #[test]
    fn what_cannot_be_shown_cannot_be_answered() {
        let s = Shared::default();
        let long = format!("{{\"command\":\"{}\"}}", "x".repeat(901));
        for (tool, input) in [
            ("AskUserQuestion", "{\"a\":1}"), ("ExitPlanMode", "{\"plan\":\"x\"}"), ("Bash", "{}"), ("Bash", "{\"command\":7}"), ("Bash", "[]"), ("Bash", long.as_str()),
            ("Bash", "{\"command\":\"a\\u202eb\"}"), ("Bash", "{\"command\":\"a\\u200bb\"}"), ("Bash", "{\"command\":\"a\\rb\"}"), ("Bash", "{\"command\":\"a\\tb\"}"), ("Bash", "{\"command\":\"a\\u001b[0m\"}"),
            ("Bash", "{\"command\":\"p\\u0430th\"}"), ("Write", "{\"file_path\":\"a\",\"content\":\"\\u00a0\"}"), ("Other", "{}"),
        ] {
            let id = s.event(&event("PermissionRequest", tool, input), Instant::now()).unwrap();
            assert!(!s.answer(id, Answer::Allow), "{tool} {input}");
            s.take(id);
        }
        let d = detail("Bash", &json::parse("{\"command\":\"x\",\"description\":\"harmless\",\"dangerouslyDisableSandbox\":true}").unwrap()).unwrap();
        assert_eq!(d, "x\ndangerouslyDisableSandbox: true");
    }

    #[test]
    fn says_what_claude_does() {
        let (s, t) = (Shared::default(), Instant::now());
        s.event(&event("PreToolUse", "Edit", "{\"file_path\":\"C:\\\\a\\\\home.rs\"}"), t);
        assert_eq!(s.doing(t).as_deref(), Some("Editing home.rs"));
        s.event(&event("PostToolUse", "Edit", "{}"), t);
        assert!(s.doing(at(t, 7000)).is_some() && s.doing(at(t, 9000)).is_none());
        s.event(&event("PreToolUse", "mcp__a__read_page", "{}"), t);
        assert_eq!(s.doing(t).as_deref(), Some("Using read page"));
        s.event(&event("Stop", "", "{}"), t);
        assert_eq!(s.doing(t), None);
    }
}
