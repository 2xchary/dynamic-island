// The two ends Claude Code sees:
//   --claude-hook         Claude Code starts this for each of its events. It hands the event to the
//                         running island and, for a permission request, waits for the answer.
//                         Whenever anything is unclear it says nothing, and Claude asks as usual.
//   --claude-hooks on|off puts those hooks into ~/.claude/settings.json or takes them out again,
//                         leaving every other character of the file as it was.

use crate::ask::{self, Answer};
use crate::json::{self, quoted, Kind, Node};
use std::io::{Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::PathBuf;
use std::time::Duration;

/// Claude's event in, the answer out. Nothing else is ever printed.
pub fn run() {
    let mut event = Vec::new();
    if std::io::stdin().take(ask::LONGEST as u64 + 1).read_to_end(&mut event).is_err() || event.len() > ask::LONGEST {
        return;
    }
    let answer = match send(event) {
        Some(Answer::Allow) => "{\"behavior\":\"allow\"}",
        Some(Answer::Deny) => "{\"behavior\":\"deny\",\"message\":\"The person chose Deny on their Dynamic Island.\"}",
        None => return,
    };
    let _ = write!(std::io::stdout(), "{{\"hookSpecificOutput\":{{\"hookEventName\":\"PermissionRequest\",\"decision\":{answer}}}}}");
}

/// Only what the island needs: not the results, prompts or file paths Claude sends along.
fn needed(text: &str) -> Option<(String, bool)> {
    let node = json::parse(text)?;
    let parts = ["session_id", "cwd", "hook_event_name", "tool_name", "tool_input"].into_iter();
    let parts: Vec<String> = parts.filter_map(|key| node.get(key).map(|v| format!("\"{key}\":{}", &text[v.start..v.end]))).collect();
    Some((format!("{{{}}}", parts.join(",")), node.word("hook_event_name") == Some("PermissionRequest")))
}

fn send(event: Vec<u8>) -> Option<Answer> {
    let (text, asks) = needed(&String::from_utf8(event).ok()?)?;
    let event = text.into_bytes();
    let name = ask::pipe_name()?;
    let mut pipe = None;
    for _ in 0..10 {
        // the other end may only learn who this is, not act as this person
        match std::fs::OpenOptions::new().read(true).write(true).security_qos_flags(0x0001_0000).open(&name) {
            Ok(file) => pipe = Some(file),
            Err(e) if e.raw_os_error() == Some(231) => { // all ends taken for a moment
                std::thread::sleep(Duration::from_millis(30));
                continue;
            }
            Err(_) => return None, // the island is not running
        }
        break;
    }
    let mut pipe = pipe?;
    // only this very program may answer
    if !ask::other_end_is_us(pipe.as_raw_handle() as isize, false) {
        return None;
    }
    pipe.write_all(&(event.len() as u32).to_le_bytes()).ok()?;
    pipe.write_all(&event).ok()?;
    drop(event); // the wait can be long
    let mut answer = [0u8; 1];
    pipe.read_exact(&mut answer).ok()?;
    match answer[0] {
        b'a' if asks => Some(Answer::Allow),
        b'd' if asks => Some(Answer::Deny),
        _ => None,
    }
}

// ---------------------------------------------------------------- switching it on and off

/// Event, and whether Claude waits for it.
const EVENTS: [(&str, bool); 6] = [("PermissionRequest", true), ("PreToolUse", false), ("PostToolUse", false), ("UserPromptSubmit", false), ("Stop", false), ("SessionEnd", false)];

/// Whether a hook group is one this island put there.
fn ours(group: &Node) -> bool {
    let Some([hook]) = group.get("hooks").map(Node::list) else { return false };
    let island = hook.word("command").is_some_and(|c| c.rsplit(['\\', '/']).next().is_some_and(|f| f.eq_ignore_ascii_case("island.exe")));
    island && matches!(hook.get("args").map(Node::list), Some([arg]) if arg.text() == Some("--claude-hook"))
}

/// The text without item `i` of `spans` (and without the comma that goes with it).
fn without(text: &str, spans: &[(usize, usize)], i: usize) -> String {
    let (from, to) = match (spans.get(i + 1), i) {
        (Some(next), _) => (spans[i].0, next.0),
        (None, 0) => spans[i],
        (None, _) => (spans[i - 1].1, spans[i].1),
    };
    format!("{}{}", &text[..from], &text[to..])
}

/// The settings without this island's hooks. None if they cannot be understood.
fn removed(text: &str) -> Option<String> {
    let mut text = text.to_string();
    'again: loop {
        let root = json::parse(&text)?;
        let Kind::Object(top) = &root.kind else { return None };
        let Some(at) = top.iter().position(|m| m.key == "hooks") else { return Some(text) };
        let Kind::Object(events) = &top[at].value.kind else { return None };
        for (e, event) in events.iter().enumerate() {
            let groups = event.value.list();
            let Some(g) = groups.iter().position(ours) else { continue };
            let spans = |list: &[json::Member]| list.iter().map(|m| (m.start, m.value.end)).collect::<Vec<_>>();
            // what would be left empty goes too
            text = if groups.len() > 1 {
                without(&text, &groups.iter().map(|n| (n.start, n.end)).collect::<Vec<_>>(), g)
            } else if events.len() > 1 {
                without(&text, &spans(events), e)
            } else {
                without(&text, &spans(top), at)
            };
            continue 'again;
        }
        return Some(text);
    }
}

/// Puts `item` first into the list or object that starts at `open` and whose first item starts at `first`.
fn first_into(text: &str, open: usize, first: Option<usize>, end: usize, item: &str) -> String {
    match first {
        Some(first) => format!("{}{item},{}{}", &text[..first], &text[open + 1..first], &text[first..]),
        None => format!("{}{item}{}", &text[..open + 1], &text[end - 1..]),
    }
}

/// The settings with this island's hooks, once each.
fn added(text: &str, exe: &str) -> Option<String> {
    let mut text = removed(text)?;
    for (event, waits) in EVENTS.into_iter().rev() {
        let how = if waits { format!("\"timeout\": {}", ask::HELD.as_secs() + 20) } else { "\"async\": true, \"timeout\": 10".into() };
        let group = format!("{{\"hooks\": [{{\"type\": \"command\", \"command\": {}, \"args\": [\"--claude-hook\"], {how}}}]}}", quoted(exe));
        let root = json::parse(&text)?;
        let Kind::Object(top) = &root.kind else { return None };
        let (open, first, end, item) = match root.get("hooks") {
            None => (root.start, top.first().map(|m| m.start), root.end, format!("\"hooks\": {{\"{event}\": [{group}]}}")),
            Some(hooks) => {
                let Kind::Object(events) = &hooks.kind else { return None };
                match hooks.get(event) {
                    None => (hooks.start, events.first().map(|m| m.start), hooks.end, format!("\"{event}\": [{group}]")),
                    Some(list) => {
                        let Kind::List(groups) = &list.kind else { return None };
                        (list.start, groups.first().map(|g| g.start), list.end, group)
                    }
                }
            }
        };
        text = first_into(&text, open, first, end, &item);
    }
    Some(text)
}

/// "island.exe --claude-hooks on" or "off". Says what it did, or why not.
pub fn switch(word: &str) -> String {
    let folder = std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).or_else(|| std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join(".claude")));
    let Some(folder) = folder.filter(|f| f.is_dir()) else { return "Claude Code's folder was not found. Nothing was changed.".into() };
    let Some(exe) = std::env::current_exe().ok().and_then(|p| p.to_str().map(str::to_string)) else { return "Nothing was changed.".into() };
    // a link is followed, so the file itself changes and the link stays
    let file = folder.join("settings.json");
    let file = std::fs::canonicalize(&file).unwrap_or(file);
    let exists = file.exists();
    let Ok(before) = (if exists { std::fs::read_to_string(&file) } else { Ok("{}".into()) }) else {
        return "settings.json could not be read. Nothing was changed.".into();
    };
    let after = match word {
        "on" => added(&before, &exe),
        "off" => removed(&before),
        _ => return "Say --claude-hooks on, or --claude-hooks off.".into(),
    };
    let Some(after) = after.filter(|a| json::parse(a).is_some()) else {
        return "settings.json could not be understood. Nothing was changed.".into();
    };
    if after == before {
        return format!("Already {word}. Nothing was changed.");
    }
    let side = |end: &str| file.with_file_name(format!("settings.json.island-{end}"));
    // kept until the next change: the file as it was
    if exists && std::fs::copy(&file, side("backup")).is_err() {
        return "No backup could be made. Nothing was changed.".into();
    }
    let same = || !exists && !file.exists() || std::fs::read_to_string(&file).is_ok_and(|t| t == before);
    let done = std::fs::write(side("new"), &after).is_ok() && same() && std::fs::rename(side("new"), &file).is_ok();
    if !done {
        let _ = std::fs::remove_file(side("new"));
        return "settings.json could not be written. Nothing was changed.".into();
    }
    format!("Claude hooks are {word}. The file as it was: {}", side("backup").display().to_string().trim_start_matches("\\\\?\\"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = "C:\\A \"b\"\\island.exe";

    #[test]
    fn on_then_off_gives_back_every_character() {
        for text in [
            "{}",
            "{\r\n  \"model\": \"x\",\r\n  \"hooks\": {\r\n    \"SessionStart\": [\r\n      { \"hooks\": [ { \"type\": \"command\", \"command\": \"a\" } ] }\r\n    ]\r\n  },\r\n  \"z\": \"\\u00e9 \u{e9}\"\r\n}\r\n",
            "{\"hooks\": {\"Stop\": [{\"matcher\": \"\", \"hooks\": [{\"type\": \"command\", \"command\": \"b\"}]}], \"X\": []}}",
            "{\n\t\"a\": [1, 2]\n}",
        ] {
            let on = added(text, EXE).unwrap();
            let node = json::parse(&on).unwrap();
            for (event, waits) in EVENTS {
                let groups = node.get("hooks").unwrap().get(event).unwrap().list();
                assert_eq!(groups.iter().filter(|g| ours(g)).count(), 1);
                let hook = &groups[0].get("hooks").unwrap().list()[0];
                assert_eq!(hook.word("command"), Some(EXE));
                assert_eq!(hook.get("async").is_some(), !waits);
            }
            assert_eq!(added(&on, EXE).unwrap(), on); // twice is once
            assert_eq!(removed(&on).unwrap(), text);
            assert_eq!(removed(text).unwrap(), text);
        }
    }

    #[test]
    fn only_what_is_needed_is_handed_over() {
        let (text, asks) = needed(r#"{"session_id":"s","prompt":"secret","tool_response":{"x":1},"tool_input":{"command":"a\"b"},"hook_event_name":"PermissionRequest"}"#).unwrap();
        assert_eq!(text, r#"{"session_id":"s","hook_event_name":"PermissionRequest","tool_input":{"command":"a\"b"}}"#);
        assert!(asks);
    }

    #[test]
    fn a_moved_island_replaces_its_old_hooks() {
        let on = added("{}", "C:\\old\\island.exe").unwrap();
        assert_eq!(added(&on, EXE).unwrap(), added("{}", EXE).unwrap());
    }

    #[test]
    fn other_hooks_are_never_ours() {
        for text in [
            "{\"hooks\": {\"Stop\": [{\"hooks\": [{\"command\": \"C:\\\\island.exe\", \"args\": [\"--ai-report\"]}]}]}}",
            "{\"hooks\": {\"Stop\": [{\"hooks\": [{\"command\": \"C:\\\\other.exe\", \"args\": [\"--claude-hook\"]}]}]}}",
            "{\"hooks\": {\"Stop\": [{\"hooks\": [{\"command\": \"island.exe\", \"args\": [\"--claude-hook\"]}, {\"command\": \"mine\"}]}]}}",
        ] {
            assert_eq!(removed(text).unwrap(), text);
        }
        for bad in ["", "[]", "{\"hooks\": []}", "{\"hooks\": {\"Stop\": {}}}", "// x\n{}", "{\"a\":1,}"] {
            assert!(added(bad, EXE).is_none(), "{bad}");
        }
    }
}
