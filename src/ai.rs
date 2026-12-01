// Which AI tools are there and what are they doing? No tool is special: each is a name and the
// programs it runs as. The common ones are listed here, and Documents\Island\ai-tools.txt can
// add any other. Three signals say what a tool is doing, whichever it offers:
//   - its program is running (Open),
//   - its window shows a stop button, so it is writing a reply (Working); see screen.rs,
//   - it reports by itself: "island.exe --ai-report NAME working|needs|done|closed", which any
//     tool with hooks can call. Claude Code's own session files count as reports too.
// Only program names, button names and those words are read, never conversations. (Claude Code can
// also be asked to tell the tools and commands it uses: ask.rs.)

use crate::canvas::Rgb;
use crate::claude;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, Once};
use std::time::Duration;

/// Ordered so that the most important state of several tools wins.
#[derive(Clone, Copy, PartialEq, PartialOrd, Debug, Default)]
pub enum Status {
    #[default]
    Closed,
    Open, // running, and nothing more is known
    Done,
    Working,
    NeedsYou,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Tool {
    pub name: String,
    pub tone: Rgb,
    pub programs: Vec<String>, // lower case
    pub stop: Option<String>,  // its stop button's own name, if it is an unusual one
    pub window: bool,          // look in its window for a stop button
    pub on: bool,
    pub status: Status,
    pub counts: [usize; 3], // working, needing you, done
}

impl Tool {
    pub fn is_claude(&self) -> bool {
        self.name == "Claude"
    }
}

/// name, colour, programs, whether its window is looked into. Code editors are not: they
/// switch to a slower screen-reader mode when something reads their windows.
const KNOWN: [(&str, Rgb, &[&str], bool); 9] = [
    ("Claude", (0xD9, 0x77, 0x57), &["claude.exe"], true),
    ("ChatGPT", (0x4F, 0xC9, 0xA4), &["chatgpt.exe"], true),
    ("Codex", (0xA9, 0xB8, 0xFF), &["codex.exe"], false),
    ("Copilot", (0x7F, 0xB2, 0xFF), &["copilot.exe", "m365copilot.exe"], true),
    ("Cursor", (0xE0, 0xC0, 0x8A), &["cursor.exe"], false),
    ("Gemini", (0x8A, 0xA8, 0xFF), &["gemini.exe"], true),
    ("LM Studio", (0xB0, 0x8C, 0xFF), &["lm studio.exe"], true),
    ("Perplexity", (0x5F, 0xD0, 0xDC), &["perplexity.exe"], true),
    ("Windsurf", (0x5C, 0xE0, 0xC0), &["windsurf.exe"], false),
];
/// For tools added by hand.
const TONES: [Rgb; 4] = [(0xFF, 0xA8, 0xC8), (0x9A, 0xD8, 0x8F), (0xF0, 0xB8, 0x6A), (0x9C, 0xC8, 0xFF)];
const EVERY: Duration = Duration::from_secs(2);
/// A tool that crashed cannot say so: "working" and "needs" reports lapse after this long.
const REPORT_LASTS: Duration = Duration::from_secs(30 * 60);
const HELP: &str = "# Other AI tools for the island to detect, one a line. Saved changes show within seconds.\r\n\
# Name | its program (several with commas) | its stop button's name (optional)\r\n\
# The program is the name in Task Manager > Details. Example, without the #:\r\n\
# My Tool | mytool.exe | Stop generating\r\n";

static FOUND: Mutex<Vec<Tool>> = Mutex::new(Vec::new());
static START: Once = Once::new();

fn folder() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("Documents").join("Island"))
}

fn text(file: &str) -> String {
    let text = folder().and_then(|f| std::fs::read_to_string(f.join(file)).ok()).unwrap_or_default();
    text.trim_start_matches('\u{FEFF}').to_string()
}

fn save(file: &str, text: &str) -> bool {
    let Some(path) = folder().map(|f| f.join(file)) else { return false };
    path.parent().is_some_and(|p| std::fs::create_dir_all(p).is_ok()) && std::fs::write(path, text).is_ok()
}

fn off(list: &str, name: &str) -> bool {
    list.lines().any(|l| l.trim().eq_ignore_ascii_case(name))
}

/// The tools the island knows, then the added ones (which may also redefine a known one).
fn tools(added: &str, off_list: &str) -> Vec<Tool> {
    let mut all: Vec<Tool> = KNOWN
        .iter()
        .map(|&(name, tone, programs, window)| Tool {
            name: name.into(), tone, programs: programs.iter().map(|p| p.to_string()).collect(),
            stop: None, window, on: true, status: Status::Closed, counts: [0; 3],
        })
        .collect();
    for line in added.lines().map(str::trim).filter(|l| !l.starts_with('#')) {
        let mut parts = line.split('|').map(str::trim);
        let name: String = parts.next().unwrap_or("").chars().take(40).collect();
        let programs: Vec<String> = parts.next().unwrap_or("").split(',').map(|p| p.trim().to_lowercase()).filter(|p| !p.is_empty()).collect();
        if name.is_empty() || programs.is_empty() {
            continue;
        }
        let stop = parts.next().filter(|s| !s.is_empty()).map(str::to_lowercase);
        let window = stop.is_some();
        match all.iter_mut().find(|t| t.name.eq_ignore_ascii_case(&name)) {
            Some(tool) => (tool.programs, tool.stop, tool.window) = (programs, stop, tool.window || window),
            None => {
                let tone = TONES[all.len() % TONES.len()];
                all.push(Tool { name, tone, programs, stop, window, on: true, status: Status::Closed, counts: [0; 3] });
            }
        }
    }
    for tool in &mut all {
        tool.on = !off(off_list, &tool.name);
    }
    all
}

/// The word a tool last reported about itself.
fn report(name: &str) -> Option<Status> {
    let path = folder()?.join("ai-status").join(format!("{}.txt", file_name(name)));
    let word = std::fs::read_to_string(&path).ok()?;
    let fresh = path.metadata().ok()?.modified().ok()?.elapsed().is_ok_and(|age| age < REPORT_LASTS);
    let status = word_means(word.trim())?;
    (fresh || status == Status::Closed).then_some(status)
}

fn word_means(word: &str) -> Option<Status> {
    Some(match word {
        "working" => Status::Working,
        "needs" => Status::NeedsYou,
        "done" => Status::Done,
        "closed" => Status::Closed,
        _ => return None,
    })
}

/// A name made safe to be a file name.
fn file_name(name: &str) -> String {
    name.chars().take(40).map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect()
}

/// "island.exe --ai-report NAME WORD"
pub fn write_report(name: &str, word: &str) -> bool {
    !name.is_empty() && word_means(word).is_some() && save(&format!("ai-status/{}.txt", file_name(name)), word)
}

/// Looks at everything once. Off tools are never looked into.
fn look(probe: Option<&crate::screen::Probe>) -> Vec<Tool> {
    let mut all = tools(&text("ai-tools.txt"), &text("ai-off.txt"));
    let mut running: HashMap<String, Vec<u32>> = HashMap::new();
    for (name, pid) in crate::screen::processes() {
        running.entry(name).or_default().push(pid);
    }
    for tool in all.iter_mut().filter(|t| t.on) {
        let pids: Vec<u32> = tool.programs.iter().filter_map(|p| running.get(p)).flatten().copied().collect();
        let mut seen = Vec::new();
        if tool.is_claude() {
            seen.extend(claude::sessions());
        }
        seen.extend(report(&tool.name));
        tool.counts = [Status::Working, Status::NeedsYou, Status::Done].map(|s| seen.iter().filter(|&&x| x == s).count());
        if !pids.is_empty() {
            seen.push(Status::Open);
            if let Some(probe) = probe.filter(|_| tool.window) {
                let replying = probe.replying(&pids, tool.stop.as_deref());
                // a session on screen shows the same button, so take the larger count, not the sum
                tool.counts[0] = tool.counts[0].max(replying);
                if replying > 0 {
                    seen.push(Status::Working);
                }
            }
        }
        tool.status = seen.into_iter().fold(Status::Closed, |a, b| if b > a { b } else { a });
    }
    all
}

/// Looks once, right now (for the checks).
pub fn look_now() -> Vec<Tool> {
    look(crate::screen::Probe::start().as_ref())
}

/// The newest answer, or None while it is being replaced. Looking goes on on its own thread.
pub fn newest() -> Option<Vec<Tool>> {
    START.call_once(|| {
        std::thread::spawn(|| {
            let probe = crate::screen::Probe::start();
            loop {
                let now = look(probe.as_ref());
                if let Ok(mut found) = FOUND.lock() {
                    *found = now;
                }
                std::thread::sleep(EVERY);
            }
        });
    });
    FOUND.try_lock().ok().map(|f| f.clone()).filter(|f| !f.is_empty())
}

/// The tool the bar shows: the one whose state matters most, the first of equals.
pub fn lead(tools: &[Tool]) -> Option<&Tool> {
    tools.iter().filter(|t| t.on).fold(None, |best: Option<&Tool>, t| match best {
        Some(b) if b.status >= t.status => Some(b),
        _ => Some(t),
    })
}

/// Switches a tool on or off and remembers it. A look already under way may put the old
/// answer back for a moment, so the caller applies `is_off` to what it receives.
pub fn switch(name: &str, on: bool) {
    let list = text("ai-off.txt");
    let mut names: Vec<&str> = list.lines().map(str::trim).filter(|l| !l.is_empty() && !l.eq_ignore_ascii_case(name)).collect();
    if !on {
        names.push(name);
    }
    save("ai-off.txt", &names.join("\r\n"));
}

/// Opens the list of added tools in Notepad, with an explanation the first time.
pub fn edit() {
    let Some(path) = folder().map(|f| f.join("ai-tools.txt")) else { return };
    if !path.exists() {
        save("ai-tools.txt", HELP);
    }
    let _ = std::process::Command::new("notepad.exe").arg(path).spawn();
}

pub fn print() {
    for t in look_now() {
        println!("{:<14} {:<4} {:?} {:?}", t.name, if t.on { "on" } else { "off" }, t.status, t.counts);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn added_tools_and_switches() {
        let all = tools("# note\r\nMy Tool | MyTool.exe, other.exe | Halt\r\nbroken\r\n| x.exe\r\ncursor | c2.exe", "my tool\r\nGemini");
        assert_eq!(all.len(), KNOWN.len() + 1);
        let mine = all.last().unwrap();
        assert_eq!((mine.programs.len(), mine.stop.as_deref(), mine.on, mine.window), (2, Some("halt"), false, true));
        assert!(all.iter().any(|t| t.name == "Cursor" && t.programs == ["c2.exe"] && t.on));
        assert!(all.iter().any(|t| t.name == "Gemini" && !t.on));
        assert!(HELP.lines().all(|l| l.starts_with('#')));
    }

    #[test]
    fn most_important_leads_and_off_never_does() {
        let mut all = tools("", "");
        all[3].status = Status::Working;
        all[5].status = Status::NeedsYou;
        all[5].on = false;
        assert_eq!(lead(&all).unwrap().name, all[3].name);
        all.iter_mut().for_each(|t| t.on = false);
        assert!(lead(&all).is_none());
    }

    #[test]
    fn names_are_safe_files() {
        assert_eq!(file_name("..\\A b"), "---a-b");
    }
}
