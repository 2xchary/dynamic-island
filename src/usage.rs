// How much of the Claude plan is used. The Claude desktop app notes the 5-hour and weekly
// percentages in plan-usage-history.json about every 15 minutes while it is open. The
// island only reads the newest note. No sign-in, password or internet is involved.

use std::path::PathBuf;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, PartialEq)]
pub struct Reading {
    pub five_hours: Option<f32>, // 0..1
    pub week: Option<f32>,       // 0..1
    pub minutes_old: u64,
}

#[derive(Default)]
pub struct Usage {
    pub reading: Option<Reading>,
    read_at: Option<Instant>,
}

/// The newest of the places the app may keep the file.
fn file() -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let mut places = Vec::new();
    if let Some(local) = var("LOCALAPPDATA") {
        if let Ok(folders) = std::fs::read_dir(local.join("Claude-Data")) {
            places.extend(folders.flatten().map(|f| f.path()));
        }
    }
    places.extend(var("APPDATA").map(|roaming| roaming.join("Claude")));
    places
        .into_iter()
        .map(|folder| folder.join("plan-usage-history.json"))
        .filter_map(|path| Some((path.metadata().ok()?.modified().ok()?, path)))
        .max()
        .map(|(_, path)| path)
}

fn number(text: &str, key: &str) -> Option<f64> {
    let rest = &text[text.find(key)? + key.len()..];
    rest.split(|c: char| !c.is_ascii_digit() && c != '.').next()?.parse().ok()
}

pub fn read() -> Option<Reading> {
    let text = std::fs::read_to_string(file()?).ok()?;
    let newest = &text[text.rfind("\"t\":")?..]; // notes are written in time order
    let taken = number(newest, "\"t\":")? as u64; // milliseconds since 1970
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_millis() as u64;
    let part = |key| number(newest, key).map(|percent| (percent as f32 / 100.0).clamp(0.0, 1.0));
    Some(Reading { five_hours: part("\"fh\":"), week: part("\"sd\":"), minutes_old: now.saturating_sub(taken) / 60_000 })
}

impl Usage {
    /// Looks again if ten seconds have passed. Returns true if the answer changed.
    pub fn update(&mut self) -> bool {
        if self.read_at.is_some_and(|t| t.elapsed().as_secs_f32() < 10.0) {
            return false;
        }
        self.read_at = Some(Instant::now());
        let now = read();
        let changed = now != self.reading;
        self.reading = now;
        changed
    }
}
