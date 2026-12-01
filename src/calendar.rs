// What is due next in Canvas, for the School page. Canvas offers every student a private
// calendar feed link (Calendar > Calendar Feed). The link is kept in a small text file the
// person fills in themselves; a background thread reads the feed with Windows' own curl
// every 15 minutes and keeps only the next few items, so drawing never waits and little
// is held in memory. Nothing is changed in Canvas: it only reads.
//
// The link carries a private key, so it is never printed or shown.

use crate::github::days_from_civil;
use crate::win::local_time;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const EVERY: Duration = Duration::from_secs(15 * 60);
const LOOK: Duration = Duration::from_secs(10); // how often the link file is checked for changes
const KEEP: usize = 8;

#[derive(Clone)]
pub struct Due {
    pub when: i64, // seconds since 1970, UTC
    pub all_day: bool,
    pub course: String,
    pub title: String,
    pub url: String,
}

#[derive(Clone, Default)]
pub struct Agenda {
    pub items: Vec<Due>, // upcoming, soonest first
    pub linked: bool,    // the link file has a feed link in it
    pub problem: Option<String>,
    pub read: bool, // false until the first answer arrives
    pub round: u32,
}

pub type Shared = Arc<Mutex<Agenda>>;

pub fn start() -> Shared {
    let shared: Shared = Default::default();
    let writer = shared.clone();
    std::thread::spawn(move || {
        let (mut last_link, mut last_read): (Option<String>, Option<Instant>) = (None, None);
        for round in 1.. {
            let link = link();
            let stale = last_read.map_or(true, |t| t.elapsed() >= EVERY);
            if link != last_link || stale {
                let mut agenda = read(link.as_deref());
                agenda.round = round;
                if let Ok(mut slot) = writer.lock() {
                    // a failed read keeps the last good list from the same link
                    if agenda.problem.is_none() || link != last_link || slot.problem.is_some() {
                        *slot = agenda;
                    }
                }
                (last_link, last_read) = (link, Some(Instant::now()));
            }
            std::thread::sleep(LOOK);
        }
    });
    shared
}

/// Reads the feed now (for pictures and tests).
pub fn fetch() -> Agenda {
    read(link().as_deref())
}

fn read(link: Option<&str>) -> Agenda {
    let Some(link) = link else { return Agenda { read: true, ..Default::default() } };
    let mut agenda = Agenda { linked: true, read: true, ..Default::default() };
    let output = Command::new("curl.exe")
        .args(["-sSfL", "--max-time", "20", link])
        .creation_flags(0x0800_0000) // no console window
        .output();
    match output {
        Ok(o) if o.status.success() && o.stdout.starts_with(b"BEGIN:VCALENDAR") => {
            agenda.items = upcoming(parse(&String::from_utf8_lossy(&o.stdout)));
        }
        Ok(o) if o.status.success() => agenda.problem = Some("That link is not a calendar feed".into()),
        Ok(_) => agenda.problem = Some("Could not reach Canvas".into()),
        Err(_) => agenda.problem = Some("curl is missing".into()),
    }
    agenda
}

/// A calendar file's text, for testing without Canvas.
pub fn from_text(text: &str) -> Agenda {
    Agenda { items: upcoming(parse(text)), linked: true, read: true, ..Default::default() }
}

fn upcoming(mut all: Vec<Due>) -> Vec<Due> {
    let now = now();
    all.retain(|d| d.when > now);
    all.sort_by_key(|d| d.when);
    all.truncate(KEEP);
    all
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// Local time minus UTC, in seconds (to the nearest quarter hour).
pub fn offset() -> i64 {
    let t = local_time();
    let local = days_from_civil(t.year as i64, t.month as i64, t.day as i64) * 86400 + t.hour as i64 * 3600 + t.minute as i64 * 60 + t.second as i64;
    ((local - now()) as f64 / 900.0).round() as i64 * 900
}

// ---- the link file ----

fn file() -> Option<PathBuf> {
    // Documents, not AppData: Windows redirects AppData for programs started from a packaged
    // app (such as Claude), and then Notepad would not find the file
    std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("Documents").join("Island").join("canvas-calendar.txt"))
}

/// The first line that looks like a feed link (webcal:// is the same thing over https).
fn link() -> Option<String> {
    let text = std::fs::read_to_string(file()?).ok()?;
    text.lines().map(str::trim).filter(|l| !l.starts_with('#')).find_map(|l| {
        if l.starts_with("https://") {
            Some(l.to_string())
        } else {
            l.strip_prefix("webcal://").map(|rest| format!("https://{rest}"))
        }
    })
}

const HOW: &str = "# Paste your Canvas calendar feed link on the empty line below, then save this file.\r\n\
# In Canvas: open Calendar, click \"Calendar Feed\" (bottom right) and copy the link.\r\n\
# It looks like https://yourschool.instructure.com/feeds/calendars/user_....ics\r\n\
# The island reads it every 15 minutes. Keep the link private: anyone with it can see your calendar.\r\n\r\n";

#[link(name = "shell32")]
extern "system" {
    fn ShellExecuteW(window: isize, verb: *const u16, file: *const u16, parameters: *const u16, folder: *const u16, show: i32) -> isize;
}

/// Makes the link file (with instructions) if it is not there yet, and opens it in the usual text editor.
pub fn set_up() {
    let Some(path) = file() else { return };
    if let Some(folder) = path.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    if !path.exists() {
        let _ = std::fs::write(&path, HOW);
    }
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    // open the file itself, so Windows hands it to the usual text editor (passing the path
    // to notepad.exe in quotes confuses the newer Notepad)
    let (verb, file) = (wide("open"), wide(&path.to_string_lossy()));
    let result = unsafe { ShellExecuteW(0, verb.as_ptr(), file.as_ptr(), std::ptr::null(), std::ptr::null(), 1) };
    println!("canvas link file open: {result}");
}

// ---- reading the feed (iCalendar) ----

fn parse(text: &str) -> Vec<Due> {
    // long lines are folded: a line starting with a space or tab carries on the one before
    let mut lines: Vec<String> = Vec::new();
    for raw in text.split('\n') {
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        match (raw.strip_prefix(' ').or_else(|| raw.strip_prefix('\t')), lines.last_mut()) {
            (Some(rest), Some(last)) => last.push_str(rest),
            _ => lines.push(raw.to_string()),
        }
    }
    let offset = offset();
    let mut found = Vec::new();
    let (mut inside, mut summary, mut start, mut url) = (false, String::new(), None::<(String, bool)>, String::new());
    for line in &lines {
        match line.as_str() {
            "BEGIN:VEVENT" => {
                (inside, summary, start, url) = (true, String::new(), None, String::new());
                continue;
            }
            "END:VEVENT" => {
                inside = false;
                if let Some(when) = start.as_ref().and_then(|(value, all_day)| moment(value, *all_day, offset)) {
                    let (title, course) = split_course(&summary);
                    found.push(Due { when, all_day: start.as_ref().is_some_and(|s| s.1), course, title, url: url.clone() });
                }
                continue;
            }
            _ if !inside => continue,
            _ => {}
        }
        let Some((head, value)) = split_property(line) else { continue };
        let name = head.split(';').next().unwrap_or("");
        match name {
            "SUMMARY" => summary = unescape(value),
            "DTSTART" => start = Some((value.to_string(), (head.contains("VALUE=DATE") && !head.contains("VALUE=DATE-TIME")) || value.len() == 8)),
            "URL" => url = value.to_string(),
            _ => {}
        }
    }
    found
}

/// "NAME;PARAM=x:value" into ("NAME;PARAM=x", "value"); a colon inside quotes is part of a parameter.
fn split_property(line: &str) -> Option<(&str, &str)> {
    let mut quoted = false;
    for (i, ch) in line.char_indices() {
        match ch {
            '"' => quoted = !quoted,
            ':' if !quoted => return Some((&line[..i], &line[i + 1..])),
            _ => {}
        }
    }
    None
}

fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') | Some('N') => out.push(' '),
                Some(other) => out.push(other),
                None => {}
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Canvas writes "Essay 2 [ENG 101-02 Fall 2026]": the title, and a short course name.
fn split_course(summary: &str) -> (String, String) {
    let summary = summary.trim();
    if let (true, Some(open)) = (summary.ends_with(']'), summary.rfind('[')) {
        let course: Vec<&str> = summary[open + 1..summary.len() - 1].split_whitespace().take(2).collect();
        return (summary[..open].trim().to_string(), course.join(" "));
    }
    (summary.to_string(), String::new())
}

/// "20261126T025907Z" (UTC), "20261126T025907" (local) or "20261126" (the whole day, so due
/// at its end) as seconds since 1970.
fn moment(value: &str, all_day: bool, offset: i64) -> Option<i64> {
    let n = |r: std::ops::Range<usize>| value.get(r).and_then(|s| s.parse::<i64>().ok());
    let day = days_from_civil(n(0..4)?, n(4..6)?, n(6..8)?) * 86400;
    if all_day {
        return Some(day + 86399 - offset);
    }
    let time = day + n(9..11)? * 3600 + n(11..13)? * 60 + n(13..15)?;
    Some(if value.ends_with('Z') { time } else { time - offset })
}

/// "in 40m", "Today 3:00 PM", "Tomorrow 11:59 PM", "Tue 9:00 AM", "Dec 3".
pub fn when(due: &Due, now: i64, offset: i64) -> String {
    const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let left = due.when - now;
    if !due.all_day && (0..3600).contains(&left) {
        return format!("in {}m", (left / 60).max(1));
    }
    let local = due.when + offset;
    let day = local.div_euclid(86400);
    let ahead = day - (now + offset).div_euclid(86400);
    let clock = {
        let minutes = local.rem_euclid(86400) / 60;
        let (h, m) = (minutes / 60, minutes % 60);
        format!("{}:{:02} {}", if h % 12 == 0 { 12 } else { h % 12 }, m, if h < 12 { "AM" } else { "PM" })
    };
    let name = match ahead {
        0 => "Today".to_string(),
        1 => "Tomorrow".to_string(),
        2..=6 => DAYS[(day + 4).rem_euclid(7) as usize].to_string(), // 1970-01-01 was a Thursday
        _ => {
            // a date: month and day from the day count (the reverse of days_from_civil)
            let z = day + 719468;
            let era = z.div_euclid(146097);
            let doe = z - era * 146097;
            let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
            let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
            let mp = (5 * doy + 2) / 153;
            let d = doy - (153 * mp + 2) / 5 + 1;
            let m = if mp < 10 { mp + 3 } else { mp - 9 };
            return format!("{} {}", MONTHS[(m - 1) as usize], d);
        }
    };
    if due.all_day { name } else { format!("{name} {clock}") }
}
