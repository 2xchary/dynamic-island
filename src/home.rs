// What the island shows: the resting pill and the card home of each page.
// Clock, date, music, volume, CPU, RAM, battery, graphics load, Omen mode, Claude's sessions,
// Claude usage, GitHub, the Canvas calendar and the focus timer are real, and the Bible
// card opens Life Bible.
//
// Glass is white at different strengths. Colour is kept for meaning: each page's own accent
// (its chip, rings, graph and equalizer), Claude's orange, green for done or passing,
// lime for battery saver, yellow for "needs you" or getting low, red for failing or nearly out, grey for sample data.
//
// Motion: cards rise and fade in one after another when the island opens or the page changes,
// rings sweep up to their values while the numbers count up, the page chip slides to its page,
// and anything that waits for you pulses.

use crate::calendar::{self, Agenda, Due};
use crate::canvas::{Canvas, Rgb, WHITE};
use crate::claude::Status;
use crate::emu::{self, Emu};
use crate::game::Game;
use crate::github::{self, Check, Feed};
use crate::media::{Command, Now};
use crate::system::{Stats, HISTORY};
use crate::usage::Usage;
use crate::win::local_time;
use std::time::{Duration, Instant};

pub const PILL: (f32, f32) = (220.0, 32.0);
/// The smaller bar against the top edge, while a maximized window is in front.
pub const TUCKED: (f32, f32) = (112.0, 20.0);
/// How wide it is when the focus timer has to fit too.
pub const TUCKED_FOCUS: f32 = 140.0;
pub const OPEN: (f32, f32) = (440.0, 340.0);

/// The one dark colour, for glyphs on solid buttons.
const INK: Rgb = (0x1C, 0x1C, 0x1E);
const ORANGE: Rgb = (0xD9, 0x77, 0x57); // Claude
const GREEN: Rgb = (0x6C, 0xD9, 0x8B); // done, passing, open issue
const YELLOW: Rgb = (0xFF, 0xC2, 0x4A); // needs you, getting low
const RED: Rgb = (0xFF, 0x6B, 0x6B); // failing, nearly out
const GREY: Rgb = (0x9C, 0x97, 0xA8); // sample data, drafts
const CORAL: Rgb = (0xFF, 0x8F, 0x7A); // muted
const LIME: Rgb = (0xC6, 0xE8, 0x4F); // battery saver
const BUTTON_Y: f32 = 314.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Preset { Gaming, Play, School, Balanced, Create }

impl Preset {
    const ALL: [Preset; 5] = [Preset::Gaming, Preset::Play, Preset::School, Preset::Balanced, Preset::Create];
    pub fn name(self) -> &'static str {
        match self { Preset::Gaming => "Gaming", Preset::Play => "Play", Preset::School => "School", Preset::Balanced => "Balanced", Preset::Create => "Create" }
    }
    fn accent(self) -> Rgb {
        match self {
            Preset::Gaming => (0xFF, 0x8F, 0x7A),
            Preset::Play => (0xFF, 0x9E, 0xD8),
            Preset::School => (0x8F, 0xD4, 0xFF),
            Preset::Balanced => (0xC9, 0xB6, 0xFF),
            Preset::Create => (0x7E, 0xE0, 0xC4),
        }
    }
    fn index(self) -> usize {
        Preset::ALL.iter().position(|&p| p == self).unwrap_or(0)
    }
}

pub struct State {
    pub preset: Preset,
    pub from: Preset, // the page before, for the chip sliding across
    pub now: Now,     // the real music and volume
    pub beat: f32,    // seconds, drives the equalizer
    pub level: f32,   // how loud it is right now, 0..1
    pub stats: Stats, // processor, memory, battery
    pub claude: Status,
    pub sessions: [usize; 3], // Claude sessions working, needing you, done
    pub usage: Usage,
    pub game: Game, // graphics load and Omen mode, read only for the Gaming page
    pub emu: Emu,   // the the emulator drive and the controllers, read only for the Play page
    pub github: Feed,
    pub agenda: Agenda,            // what is due next in Canvas
    pub focus: Option<Instant>,    // when the running focus session ends
    pub focus_done: Option<Instant>, // when the last one finished, to say so for a while
    pub spin: f32,  // seconds, turns the Claude logo while it works
    pub t: f32,     // seconds, for pulses
    pub intro: f32, // seconds since the cards began to appear (large = settled)
    pub hover: Option<(f32, f32)>, // the mouse, while the island is open
    pub quit: bool,                // the close button was pressed
    pub restart_after: u64,          // minutes of uptime before it suggests a restart
    pub snoozed: Option<Instant>,    // when the restart popup was last put off
    pub show_saver: bool,            // say when battery saver is on (remembered in Documents\Island\battery-saver.txt)
    pub saver_since: Option<Instant>, // when battery saver was seen turning on
    pub light: bool,               // light theme (remembered in Documents\Island\theme.txt)
}

impl State {
    pub fn new(preset: Preset) -> State {
        State {
            preset,
            from: preset,
            now: Default::default(),
            beat: 0.0,
            level: 0.0,
            stats: Default::default(),
            claude: Default::default(),
            sessions: [0; 3],
            usage: Default::default(),
            game: Default::default(),
            emu: Default::default(),
            github: Default::default(),
            agenda: Default::default(),
            focus: None,
            focus_done: None,
            spin: 0.0,
            t: 0.0,
            intro: 10.0,
            hover: None,
            quit: false,
            restart_after: restart_after(),
            snoozed: None,
            show_saver: saver::shown(),
            saver_since: None,
            light: theme::light(),
        }
    }
    /// True while something is still moving in, so it needs drawing often.
    pub fn settling(&self) -> bool {
        self.intro < 1.3
    }
    /// Moves the focus timer on. The answer changes whenever the picture of it should:
    /// every second while open, every minute on the small bar.
    pub fn focus_tick(&mut self, open: bool) -> u64 {
        let now = Instant::now();
        if self.focus.is_some_and(|end| now >= end) {
            (self.focus, self.focus_done) = (None, Some(now));
        }
        if self.focus_done.is_some_and(|t| t.elapsed() >= FOCUS_DONE_FOR) {
            self.focus_done = None;
        }
        match (self.focus, self.focus_done) {
            (Some(end), _) => {
                let left = end.saturating_duration_since(now).as_secs();
                2 + if open { left } else { left / 60 }
            }
            (None, Some(_)) => 1,
            _ => 0,
        }
    }
    /// Whether the laptop has been on long enough that a restart before gaming is worth it.
    pub fn restart_due(&self) -> bool {
        self.stats.uptime >= self.restart_after && self.snoozed.is_none_or(|t| t.elapsed() >= SNOOZE_FOR)
    }
    /// Whether to say that battery saver is on.
    pub fn saver_showing(&self) -> bool {
        self.show_saver && self.stats.saver
    }
    /// Notes battery saver turning on or off. The answer changes whenever the picture of it should:
    /// (it shows, it is being announced).
    pub fn saver_tick(&mut self) -> (bool, bool) {
        if !self.saver_showing() {
            self.saver_since = None;
        } else if self.saver_since.is_none() {
            self.saver_since = Some(Instant::now());
        }
        (self.saver_showing(), self.saver_announcing())
    }
    fn saver_announcing(&self) -> bool {
        self.saver_showing() && self.saver_since.is_some_and(|t| t.elapsed() < SAVER_ANNOUNCED_FOR)
    }
    /// Whether the small bar has something to say about the focus timer.
    pub fn focus_showing(&self) -> bool {
        self.focus.is_some() || self.focus_done.is_some()
    }

    /// Seconds left in the running focus session.
    fn focus_left(&self) -> Option<f32> {
        self.focus.map(|end| end.saturating_duration_since(Instant::now()).as_secs_f32())
    }
}

const VOLUME_X: f32 = 40.0;
const VOLUME_W: f32 = 74.0;
const PREVIOUS_X: f32 = 327.0;
const PLAY_X: f32 = 362.0;
const NEXT_X: f32 = 396.0;

pub fn clock() -> String {
    let now = local_time();
    let hour = match now.hour % 12 { 0 => 12, x => x };
    format!("{}:{:02}", hour, now.minute)
}

fn date() -> String {
    const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let now = local_time();
    format!("{}, {} {}", DAYS[now.day_of_week as usize % 7], MONTHS[(now.month as usize + 11) % 12], now.day)
}

fn short_date() -> String {
    let long = date(); // "Thursday, November 26"
    let (day, rest) = long.split_once(", ").unwrap_or((&long, ""));
    let (month, number) = rest.split_once(' ').unwrap_or((rest, ""));
    format!("{}, {} {}", day.get(..3).unwrap_or(day), month.get(..3).unwrap_or(month), number)
}

// ---- motion ----

fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// Card number `k` rises 14 units and fades in, a little after the one before it.
fn enter(c: &mut Canvas, state: &State, base: f32, k: usize) {
    let e = ease((state.intro - k as f32 * 0.06) / 0.38);
    c.fade = base * e;
    c.shift_y = (1.0 - e) * 14.0;
}

/// How far card `k`'s ring or number has swept up to its value.
fn grow(state: &State, k: usize) -> f32 {
    ease((state.intro - 0.15 - k as f32 * 0.06) / 0.75)
}

/// 1 while the mouse is over this box (in open-home units), otherwise 0.
fn lit(state: &State, x: f32, y: f32, w: f32, h: f32) -> f32 {
    match state.hover {
        Some((mx, my)) if mx >= x && mx <= x + w && my >= y && my <= y + h => 1.0,
        _ => 0.0,
    }
}

fn tinted(c: &mut Canvas, rgb: Rgb, draw: impl FnOnce(&mut Canvas)) {
    c.ink = rgb;
    draw(c);
    c.ink = WHITE;
}

// ---- the pill ----

/// The small bar. `tuck` goes from 0 (full size) to 1 (tucked), and everything on it
/// slides and shrinks between the two, so the change has no jump in it.
pub fn pill(c: &mut Canvas, state: &State, tuck: f32) {
    let mix = |full: f32, small: f32| full + (small - full) * tuck;
    let base = c.fade;
    let y = mix(16.0, 10.0);
    claude_mark(c, state, mix(24.0, 34.0), mix(16.0, 9.5), mix(1.0, 0.65));
    c.text(mix(66.0, 65.5), y, mix(13.0, 11.5), 600, mix(1.0, 0.95), 1, &clock());
    // what only the full bar has room for fades out early, what only the small one says fades in late
    let long = base * (1.0 - tuck * 2.5).max(0.0);
    let short = base * ((tuck - 0.5) * 2.0).max(0.0);
    let (dot, words) = (mix(99.0, 90.0), mix(112.0, 98.0));
    let left = state.focus_left().map(|left| (left / 60.0).ceil() as u32);
    let now = &state.now;
    let saver = state.saver_showing();
    if let Some(minutes) = left {
        // a focus session outranks the music: how many minutes are left
        c.circle(dot, y, mix(3.0, 2.5), Preset::School.accent(), 0.95);
        c.fade = long;
        c.text(words, y, 13.0, 400, 0.85, 0, &match (saver, state.restart_due()) {
            (true, true) => format!("{minutes}m left"),
            (true, false) => format!("Focus \u{00B7} {minutes}m"),
            _ => format!("Focus \u{00B7} {minutes}m left"),
        });
        c.fade = short;
        c.text(words, y, 11.5, 400, 0.9, 0, &format!("{minutes}m"));
    } else if state.focus_done.is_some() {
        c.circle(dot, y, mix(3.0, 2.5), GREEN, 0.95);
        c.fade = long;
        tinted(c, GREEN, |c| c.text(words, y, 13.0, 600, 0.95, 0, "Focus done"));
        c.fade = short;
        tinted(c, GREEN, |c| c.text(words, y, 11.5, 600, 0.95, 0, "Done"));
    } else if state.saver_announcing() {
        c.fade = long;
        c.circle(99.0, y, 3.0, LIME, 0.95);
        tinted(c, LIME, |c| c.text(112.0, y, 13.0, 600, 0.95, 0, "Saver on"));
    } else {
        c.fade = long;
        if now.has_media {
            c.circle(99.0, y, 3.0, if now.playing { state.preset.accent() } else { WHITE }, if now.playing { 0.95 } else { 0.35 });
            c.text_in(112.0, y, 13.0, 400, 0.7, match (saver, state.restart_due()) { (true, true) => 62.0, (true, false) => 78.0, (false, true) => 86.0, _ => 96.0 }, &now.title);
        } else {
            c.circle(99.0, y, 2.0, WHITE, 0.35);
            let date = short_date();
            // the badge and the restart dot together leave no room for the weekday
            let tight = saver && state.restart_due();
            c.text(112.0, y, 13.0, 400, 0.7, 0, date.split_once(", ").filter(|_| tight).map_or(date.as_str(), |(_, day)| day));
        }
    }
    // battery saver: a lime leaf badge, at the right of the full bar and the left of the small one
    if saver {
        c.fade = long;
        saver_badge(c, if state.restart_due() { 187.0 } else { 203.0 }, y, 8.0);
        c.fade = short;
        saver_badge(c, 14.0, y, 6.5);
    }
    c.fade = base;
    // a restart is due: a small yellow dot at the right end
    if state.restart_due() {
        let end = if state.focus_showing() { TUCKED_FOCUS - 8.0 } else { TUCKED.0 - 11.0 };
        c.circle(mix(206.0, end), y, mix(3.0, 2.5), YELLOW, 0.95);
    }
}

// ---- the open home ----

pub fn open(c: &mut Canvas, state: &State) {
    let base = c.fade;
    let accent = state.preset.accent();

    // header: time, date, and which page this is
    enter(c, state, base, 0);
    c.text(18.0, 25.0, 22.0, 600, 1.0, 0, &clock());
    c.text(90.0, 27.0, 12.0, 400, 0.6, 0, &date());
    tinted(c, accent, |c| c.text(366.0, 27.0, 10.5, 600, 0.9, 2, &state.preset.name().to_uppercase()));
    if state.saver_showing() {
        // on every page: a solid lime chip
        c.rect(234.0, 17.0, 60.0, 20.0, 10.0, LIME, 1.0);
        leaf(c, 244.0, 27.0, 5.5, INK, LIME);
        tinted(c, INK, |c| c.text(253.0, 26.5, 11.0, 600, 1.0, 0, "Saver"));
    }
    theme_button(c, state);
    close_button(c, state);

    match state.preset {
        Preset::Balanced => {
            enter(c, state, base, 1);
            music(c, state, 48.0, music_height(Preset::Balanced));
            enter(c, state, base, 2);
            bible_card(c, state, 12.0, 142.0, 416.0, 66.0);
            rings(c, state, base, 3, 218.0, 72.0, &[claude_usage(state), cpu(state), battery(state)]);
            saver_switch(c, state);
        }
        Preset::School => {
            enter(c, state, base, 1);
            canvas_due(c, state, base);
            enter(c, state, base, 2);
            focus(c, state, 12.0, FOCUS_Y, 204.0, FOCUS_H);
            enter(c, state, base, 3);
            bible_card(c, state, 224.0, FOCUS_Y, 204.0, FOCUS_H);
            enter(c, state, base, 4);
            music(c, state, 242.0, music_height(Preset::School));
        }
        Preset::Gaming => {
            enter(c, state, base, 1);
            graph(c, state, 48.0, 108.0);
            rings(c, state, base, 2, 166.0, 70.0, &[cpu(state), Ring::real("GPU", state.game.now.gpu), Ring::real("RAM", state.stats.ram)]);
            enter(c, state, base, 5);
            music(c, state, 246.0, music_height(Preset::Gaming));
            enter(c, state, base, 5);
            restart_popup(c, state);
        }
        Preset::Play => play(c, state, base),
        Preset::Create => create(c, state, base),
    }

    enter(c, state, base, 6);
    bottom_bar(c, state);
    c.fade = base;
    c.shift_y = 0.0;
}

fn bottom_bar(c: &mut Canvas, state: &State) {
    volume(c, state);
    let (words, tone, weight) = match state.claude {
        Status::Working => ("Working", WHITE, 400),
        Status::Done => ("Done", GREEN, 600),
        Status::NeedsYou => ("Needs you", YELLOW, 600),
        Status::Closed => ("Closed", WHITE, 400),
    };
    let loud = if state.claude == Status::Closed { 0.4 } else { 0.9 };
    tinted(c, tone, |c| c.text(422.0, BUTTON_Y, 11.0, weight, loud, 2, words));
    claude_mark(c, state, 350.0, BUTTON_Y, 1.0);

    // the pages as one switch: a glass track, and a chip in the page's colour that slides across
    let (left, right) = (button_x(0) - 18.0, button_x(Preset::ALL.len() - 1) + 18.0);
    c.glass(left, BUTTON_Y - 18.0, right - left, 36.0, 18.0);
    let slide = ease(state.intro / 0.3);
    let chip = button_x(state.from.index()) + (button_x(state.preset.index()) - button_x(state.from.index())) * slide;
    c.circle(chip, BUTTON_Y, 14.0, state.preset.accent(), 0.95);
    for (i, preset) in Preset::ALL.into_iter().enumerate() {
        let x = button_x(i);
        if (x - chip).abs() < 10.0 {
            icon(c, preset, x, BUTTON_Y, INK, 1.0, state.preset.accent());
        } else {
            let hover = lit(state, x - 16.0, BUTTON_Y - 16.0, 32.0, 32.0);
            icon(c, preset, x, BUTTON_Y, WHITE, 0.55 + 0.4 * hover, INK);
            if preset == Preset::Gaming && state.restart_due() {
                c.circle(x + 9.0, BUTTON_Y - 8.0, 3.0, YELLOW, 1.0); // the popup is on that page
            }
        }
    }
}

fn button_x(i: usize) -> f32 {
    172.0 + 36.0 * i as f32
}

/// A page's icon. `hole` paints the details on the gamepad.
fn icon(c: &mut Canvas, preset: Preset, x: f32, y: f32, ink: Rgb, alpha: f32, hole: Rgb) {
    match preset {
        Preset::Gaming => {
            c.rect(x - 9.0, y - 5.0, 18.0, 11.0, 5.0, ink, alpha);
            let deep = if hole == INK { 0.75 } else { 1.0 };
            c.rect(x - 6.5, y - 0.3, 5.0, 1.6, 0.5, hole, deep);
            c.rect(x - 4.8, y - 2.0, 1.6, 5.0, 0.5, hole, deep);
            c.circle(x + 4.5, y + 0.5, 1.7, hole, deep);
        }
        Preset::Play => {
            // a game cartridge
            let deep = if hole == INK { 0.75 } else { 1.0 };
            c.rect(x - 7.5, y - 8.0, 15.0, 16.0, 2.5, ink, alpha);
            c.rect(x - 4.5, y - 5.0, 9.0, 6.5, 1.5, hole, deep);
            for k in 0..3 {
                c.rect(x - 4.0 + k as f32 * 3.0, y + 4.0, 1.6, 2.5, 0.5, hole, deep);
            }
        }
        Preset::School => {
            c.triangle([(x - 10.0, y - 2.0), (x, y - 7.0), (x + 10.0, y - 2.0)], ink, alpha);
            c.triangle([(x - 10.0, y - 2.0), (x + 10.0, y - 2.0), (x, y + 3.0)], ink, alpha);
            c.rect(x - 5.0, y + 1.0, 10.0, 6.0, 2.5, ink, alpha);
        }
        Preset::Balanced => {
            c.triangle([(x - 9.0, y - 0.5), (x, y - 8.0), (x + 9.0, y - 0.5)], ink, alpha);
            c.rect(x - 6.0, y - 1.5, 12.0, 9.0, 1.5, ink, alpha);
        }
        Preset::Create => {
            // a branch: two commits joined, and one splitting off
            c.line((x - 4.0, y - 6.0), (x - 4.0, y + 6.0), 2.0, ink, alpha);
            c.line((x + 4.5, y - 3.5), (x - 4.0, y + 3.0), 2.0, ink, alpha);
            c.circle(x - 4.0, y - 6.0, 2.6, ink, alpha);
            c.circle(x - 4.0, y + 6.0, 2.6, ink, alpha);
            c.circle(x + 4.5, y - 4.0, 2.6, ink, alpha);
        }
    }
}

/// Where the music card's buttons sit in each page: the middle of its `music(...)` call.
fn music_button_y(preset: Preset) -> Option<f32> {
    match preset { Preset::Balanced => Some(90.0), Preset::School => Some(266.0),Preset::Gaming => Some(269.0), Preset::Play | Preset::Create => None }
}

/// How tall this page's music card is.
fn music_height(preset: Preset) -> f32 {
    match preset {
        Preset::Balanced => 84.0,
        Preset::School => 48.0,
        _ => 46.0,
    }
}

/// The song's progress bar in a card this tall: where it starts and ends, and how far below the middle.
fn progress_place(h: f32) -> (f32, f32, f32) {
    (34.0 + (h - 20.0).min(60.0), 242.0, if h > 60.0 { 17.0 } else { 16.0 })
}

fn minutes(seconds: f64) -> String {
    let s = seconds as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// A click on the progress bar: where in the song to go, if the app allows it.
fn seek_click(state: &mut State, x: f32, y: f32) -> Option<Command> {
    let mid = music_button_y(state.preset)?;
    let (left, right, down) = progress_place(music_height(state.preset));
    if (y - mid - down).abs() > 6.0 || x < left - 3.0 || x > right + 3.0 {
        return None;
    }
    let t = state.now.timeline.as_mut().filter(|t| t.can_seek)?;
    let part = ((x - left) / (right - left)).clamp(0.0, 1.0) as f64;
    let to = t.start + ((t.end - t.start) as f64 * part) as i64;
    (t.position, t.updated) = (to, crate::media::ticks_now()); // shown at once
    Some(Command::Seek(to))
}

fn music(c: &mut Canvas, state: &State, y: f32, h: f32) {
    c.tile(12.0, y, 416.0, h);
    let now = &state.now;
    let accent = state.preset.accent();
    let art = (h - 20.0).min(60.0);
    let top = y + (h - art) / 2.0;
    match &now.art {
        Some(picture) => c.picture(22.0, top, art, 10.0, picture),
        None => {
            // no album picture: a music note on the page's colour
            c.rect(22.0, top, art, art, 10.0, accent, 0.16);
            let (cx, cy, k) = (22.0 + art / 2.0, top + art / 2.0, art / 60.0);
            c.circle(cx - 6.0 * k, cy + 11.0 * k, 7.0 * k, accent, 0.85);
            c.line((cx, cy + 11.0 * k), (cx, cy - 15.0 * k), 3.0 * k, accent, 0.85);
            c.line((cx, cy - 15.0 * k), (cx + 11.0 * k, cy - 9.0 * k), 3.0 * k, accent, 0.85);
        }
    }
    let x = 34.0 + art;
    let mid = y + h / 2.0;
    let room = 242.0 - x;
    if let (true, Some(t)) = (now.has_media, &now.timeline) {
        // title, artist, and how far into the song it is
        let tall = h > 60.0;
        let (left, right, down) = progress_place(h);
        c.text_in(x, mid - if tall { 20.0 } else { 12.0 }, 14.0, 600, 1.0, room, &now.title);
        c.text_in(x, mid + if tall { -2.0 } else { 4.0 }, 11.0, 400, 0.55, room, &now.artist);
        let at = t.seconds(crate::media::ticks_now(), now.playing);
        let hover = if t.can_seek { lit(state, left - 3.0, mid + down - 6.0, right - left + 6.0, 12.0) } else { 0.0 };
        let (by, thick, filled) = (mid + down, 3.0 + hover, (right - left) * (at / t.length()).clamp(0.0, 1.0) as f32);
        c.rect(left, by - thick / 2.0, right - left, thick, thick / 2.0, WHITE, 0.15);
        c.rect(left, by - thick / 2.0, filled.max(thick), thick, thick / 2.0, accent, 0.95);
        if hover > 0.0 {
            c.circle(left + filled, by, 4.5, WHITE, 1.0);
        }
        if tall {
            c.text(left, by + 13.0, 9.5, 400, 0.5, 0, &minutes(at));
            c.text(right, by + 13.0, 9.5, 400, 0.5, 2, &minutes(t.length()));
        }
    } else if now.has_media {
        c.text_in(x, mid - 8.0, 14.0, 600, 1.0, room, &now.title);
        c.text_in(x, mid + 10.0, 11.0, 400, 0.55, room, &now.artist);
    } else {
        c.text(x, mid - 8.0, 14.0, 600, 0.8, 0, "Nothing playing");
        c.text(x, mid + 10.0, 11.0, 400, 0.5, 0, "Start music anywhere");
    }

    // equalizer: moves with the real loudness, in the page's colour
    for i in 0..9 {
        let wave = (state.beat * 5.0 + i as f32 * 1.7).sin() * 0.5 + 0.5;
        let moving = if now.playing { state.level.sqrt() * (0.35 + 0.65 * wave) } else { 0.0 };
        let bar = (0.15 + 0.85 * moving) * (h - 22.0).min(34.0);
        let (tone, alpha) = if now.playing { (accent, 0.9) } else { (WHITE, 0.22) };
        c.rect(252.0 + i as f32 * 6.0, mid - bar / 2.0, 3.0, bar, 1.5, tone, alpha);
    }

    // previous, play/pause (the one solid button), next
    let strength = if now.has_media { 1.0 } else { 0.35 };
    let near = |bx: f32, r: f32| lit(state, bx - r, mid - r, r * 2.0, r * 2.0);
    c.circle(PREVIOUS_X, mid, 13.0, WHITE, 0.12 * near(PREVIOUS_X, 14.0) * strength);
    c.circle(NEXT_X, mid, 13.0, WHITE, 0.12 * near(NEXT_X, 14.0) * strength);
    c.triangle([(PREVIOUS_X - 3.0, mid), (PREVIOUS_X + 5.0, mid - 6.0), (PREVIOUS_X + 5.0, mid + 6.0)], WHITE, 0.8 * strength);
    c.rect(PREVIOUS_X - 6.0, mid - 6.0, 2.5, 12.0, 1.0, WHITE, 0.8 * strength);
    let play = 15.0 + near(PLAY_X, 16.0) * 1.5;
    c.circle(PLAY_X, mid, play, WHITE, 0.95 * strength);
    if now.playing {
        c.rect(PLAY_X - 5.5, mid - 6.0, 4.0, 12.0, 1.0, INK, 1.0);
        c.rect(PLAY_X + 1.5, mid - 6.0, 4.0, 12.0, 1.0, INK, 1.0);
    } else {
        c.triangle([(PLAY_X - 4.0, mid - 7.0), (PLAY_X + 7.0, mid), (PLAY_X - 4.0, mid + 7.0)], INK, 1.0);
    }
    c.triangle([(NEXT_X + 3.0, mid), (NEXT_X - 5.0, mid - 6.0), (NEXT_X - 5.0, mid + 6.0)], WHITE, 0.8 * strength);
    c.rect(NEXT_X + 3.5, mid - 6.0, 2.5, 12.0, 1.0, WHITE, 0.8 * strength);
}

/// The volume bar at the bottom left, the same place on every page.
fn volume(c: &mut Canvas, state: &State) {
    let y = BUTTON_Y;
    let muted = state.now.muted;
    let level = state.now.volume.unwrap_or(0.0).clamp(0.0, 1.0);
    // speaker
    let speaker = if muted { 0.4 } else { 0.85 };
    c.rect(17.0, y - 3.5, 4.0, 7.0, 1.0, WHITE, speaker);
    c.triangle([(19.0, y), (27.0, y - 8.0), (27.0, y + 8.0)], WHITE, speaker);
    if muted {
        c.line((16.0, y - 9.0), (31.0, y + 9.0), 2.0, CORAL, 1.0);
    }
    c.rect(VOLUME_X, y - 2.5, VOLUME_W, 5.0, 2.5, WHITE, 0.15);
    let filled = VOLUME_W * level;
    if filled > 0.5 {
        c.rect(VOLUME_X, y - 2.5, filled.max(5.0), 5.0, 2.5, WHITE, if muted { 0.3 } else { 0.85 });
    }
    let knob = 6.0 + lit(state, VOLUME_X - 6.0, y - 12.0, VOLUME_W + 12.0, 24.0) * 1.5;
    c.circle(VOLUME_X + filled, y, knob, WHITE, if muted { 0.5 } else { 1.0 });
    let label = match state.now.volume {
        None => "none".to_string(),
        Some(_) if muted => "muted".to_string(),
        Some(v) => format!("{}%", (v * 100.0).round() as i32),
    };
    if muted {
        tinted(c, CORAL, |c| c.text(VOLUME_X + VOLUME_W + 10.0, y, 11.0, 600, 0.9, 0, &label));
    } else {
        c.text(VOLUME_X + VOLUME_W + 10.0, y, 11.0, 400, 0.6, 0, &label);
    }
}

/// Where the Bible card sits on this page, if it has one: (left, top, width, height).
fn bible_place(preset: Preset) -> Option<(f32, f32, f32, f32)> {
    match preset {
        Preset::Balanced => Some((12.0, 142.0, 416.0, 66.0)),
        Preset::School => Some((224.0, FOCUS_Y, 204.0, FOCUS_H)),
        _ => None,
    }
}

/// The whole card opens Life Bible, where the study plan carries on.
fn bible_card(c: &mut Canvas, state: &State, x: f32, y: f32, w: f32, h: f32) {
    let hover = lit(state, x, y, w, h);
    c.glass_lit(x, y, w, h, 16.0, hover);
    let mid = y + h / 2.0;
    // open book, warm pages in a soft square like the album picture
    let s = (h - 14.0).min(44.0);
    let k = s / 44.0;
    let left = x + 10.0;
    c.rect(left, mid - s / 2.0, s, s, 10.0 * k, YELLOW, 0.16);
    c.rect(left + 6.0 * k, mid - 11.0 * k, 15.0 * k, 22.0 * k, 3.0 * k, YELLOW, 0.95);
    c.rect(left + 23.0 * k, mid - 11.0 * k, 15.0 * k, 22.0 * k, 3.0 * k, YELLOW, 0.75);
    for line in 0..3 {
        let ly = mid + (-5.5 + line as f32 * 5.0) * k;
        c.rect(left + 9.0 * k, ly, 9.0 * k, 1.5 * k, 0.75 * k, INK, 0.45);
        c.rect(left + 26.0 * k, ly, 9.0 * k, 1.5 * k, 0.75 * k, INK, 0.45);
    }
    let tx = left + s + 12.0;
    let room = x + w - 44.0 - tx;
    let wide = w > 300.0;
    c.text_in(tx, mid - 8.0, if wide { 14.0 } else { 13.0 }, 600, 1.0, room, "Life Bible");
    c.text_in(tx, mid + 9.0, if wide { 11.0 } else { 10.5 }, 400, 0.55, room, if wide { "Continue your study plan" } else { "Study plan" });
    arrow(c, x + w - 28.0 + hover * 3.0, mid, hover);
}

/// The "this opens something" arrow in a soft circle; it nudges right on hover.
fn arrow(c: &mut Canvas, x: f32, y: f32, hover: f32) {
    c.circle(x, y, 15.0, WHITE, 0.12 + 0.1 * hover);
    c.line((x - 2.0, y - 5.5), (x + 3.5, y), 2.2, WHITE, 0.9);
    c.line((x + 3.5, y), (x - 2.0, y + 5.5), 2.2, WHITE, 0.9);
}

fn on_bible(preset: Preset, x: f32, y: f32) -> bool {
    bible_place(preset).is_some_and(|(left, top, w, h)| (left..=left + w).contains(&x) && (top..=top + h).contains(&y))
}

// ---- the School page: Canvas and a focus timer ----

const DUE_Y: f32 = 48.0;
const DUE_H: f32 = 128.0;
const DUE_ROW: f32 = 24.0;
const FOCUS_Y: f32 = 184.0;
const FOCUS_H: f32 = 50.0;
const FOCUS_FOR: Duration = Duration::from_secs(25 * 60);
const FOCUS_DONE_FOR: Duration = Duration::from_secs(10 * 60);

fn due_row_y(i: usize) -> f32 {
    DUE_Y + 26.0 + i as f32 * DUE_ROW
}

/// The items shown, soonest first (anything already past drops off by itself).
fn due_rows(agenda: &Agenda) -> Vec<&Due> {
    let now = calendar::now();
    agenda.items.iter().filter(|d| d.when > now).take(4).collect()
}

/// Red when due within 6 hours, yellow within a day.
fn urgency(due: &Due, now: i64) -> Option<Rgb> {
    match due.when - now {
        left if left < 6 * 3600 => Some(RED),
        left if left < 24 * 3600 => Some(YELLOW),
        _ => None,
    }
}

/// What is due next in Canvas. Without a feed link yet, the tile invites setting one up.
fn canvas_due(c: &mut Canvas, state: &State, base: f32) {
    let agenda = &state.agenda;
    let accent = state.preset.accent();
    let rows = due_rows(agenda);
    let (now, offset) = (calendar::now(), calendar::offset());
    let invite = !agenda.linked || (agenda.problem.is_some() && rows.is_empty());
    let hover = if invite { lit(state, 12.0, DUE_Y, 416.0, DUE_H) } else { 0.0 };
    c.glass_lit(12.0, DUE_Y, 416.0, DUE_H, 16.0, hover);
    c.text(26.0, DUE_Y + 14.0, 8.5, 600, 0.4, 0, "CANVAS \u{00B7} DUE NEXT");

    if invite {
        let mid = DUE_Y + DUE_H / 2.0 + 6.0;
        calendar_glyph(c, 52.0, mid, accent);
        let (title, words) = match &agenda.problem {
            Some(problem) if agenda.linked => (problem.as_str(), "Click to check the link in the Canvas file"),
            _ => ("Add your Canvas calendar", "Click, paste your Calendar Feed link, then save"),
        };
        c.text_in(84.0, mid - 9.0, 14.0, 600, 1.0, 300.0, title);
        c.text_in(84.0, mid + 10.0, 11.0, 400, 0.55, 300.0, words);
        arrow(c, 400.0 + hover * 3.0, mid, hover);
        return;
    }
    let week = agenda.items.iter().filter(|d| d.when > now && d.when < now + 7 * 86400).count();
    let summary = match (agenda.read, week) {
        (false, _) => String::new(),
        (true, 0) => "nothing this week".into(),
        (true, 1) => "1 this week".into(),
        (true, n) => format!("{n} this week"),
    };
    c.text(414.0, DUE_Y + 14.0, 9.5, 400, 0.45, 2, &summary);
    if rows.is_empty() {
        let words = if agenda.read { "Nothing due soon \u{2014} you\u{2019}re clear" } else { "Reading Canvas\u{2026}" };
        c.text(220.0, DUE_Y + DUE_H / 2.0 + 8.0, 12.0, 400, 0.55, 1, words);
        return;
    }
    for (i, due) in rows.into_iter().enumerate() {
        // rows slide in one after another
        let e = ease((state.intro - 0.2 - i as f32 * 0.05) / 0.35);
        c.fade = base * ease((state.intro - 0.06) / 0.38) * e;
        c.shift_y = (1.0 - e) * 8.0;
        let y = due_row_y(i);
        let mid = y + DUE_ROW / 2.0;
        if lit(state, 16.0, y, 408.0, DUE_ROW) > 0.0 && due.url.starts_with("https://") {
            c.rect(18.0, y + 1.0, 404.0, DUE_ROW - 2.0, 8.0, WHITE, 0.08);
        }
        let tone = urgency(due, now);
        match tone {
            Some(t) => {
                c.circle(30.0, mid, 6.0, t, 0.2);
                c.circle(30.0, mid, 3.0, t, 1.0);
            }
            None => c.circle(30.0, mid, 2.5, accent, 0.8),
        }
        c.text_in(42.0, mid, 10.5, 600, 0.5, 74.0, &due.course);
        c.text_in(122.0, mid, 11.5, 400, 0.92, 196.0, &due.title);
        let label = calendar::when(due, now, offset);
        match tone {
            Some(t) => tinted(c, t, |c| c.text(414.0, mid, 10.5, 600, 0.95, 2, &label)),
            None => c.text(414.0, mid, 10.5, 400, 0.6, 2, &label),
        }
    }
}

/// A small calendar page in the page's colour.
fn calendar_glyph(c: &mut Canvas, x: f32, y: f32, accent: Rgb) {
    c.rect(x - 22.0, y - 22.0, 44.0, 44.0, 10.0, accent, 0.16);
    c.rect(x - 12.0, y - 10.0, 24.0, 22.0, 4.0, accent, 0.9);
    c.rect(x - 12.0, y - 10.0, 24.0, 6.0, 3.0, WHITE, 0.9);
    c.rect(x - 7.0, y - 14.0, 2.5, 6.0, 1.0, WHITE, 0.9);
    c.rect(x + 4.5, y - 14.0, 2.5, 6.0, 1.0, WHITE, 0.9);
    for (dx, dy) in [(-6.0, 0.0), (0.0, 0.0), (6.0, 0.0), (-6.0, 6.0), (0.0, 6.0)] {
        c.rect(x + dx - 1.5, y + dy - 1.0, 3.0, 3.0, 1.0, INK, 0.55);
    }
}

/// A 25-minute focus timer: click to start, click again to stop. The ring drains as time goes.
fn focus(c: &mut Canvas, state: &State, x: f32, y: f32, w: f32, h: f32) {
    let accent = state.preset.accent();
    let hover = lit(state, x, y, w, h);
    c.glass_lit(x, y, w, h, 16.0, hover);
    let (cx, cy, r) = (x + 28.0, y + h / 2.0, 15.0);
    c.ring(cx, cy, r, 4.0, 1.0, WHITE, 0.12);
    let left = state.focus_left();
    let (big, small) = match (left, state.focus_done) {
        (Some(s), _) => {
            c.ring(cx, cy, r, 4.0, (s / FOCUS_FOR.as_secs_f32()) * grow(state, 2), accent, 0.95);
            // stop square
            c.rect(cx - 4.0, cy - 4.0, 8.0, 8.0, 1.5, WHITE, 0.85 + 0.15 * hover);
            let s = s.ceil() as u32;
            (format!("{}:{:02}", s / 60, s % 60), "Focusing \u{00B7} click to stop")
        }
        (None, Some(_)) => {
            c.ring(cx, cy, r, 4.0, grow(state, 2), GREEN, 0.95);
            c.line((cx - 5.0, cy), (cx - 1.5, cy + 3.5), 2.2, GREEN, 1.0);
            c.line((cx - 1.5, cy + 3.5), (cx + 5.0, cy - 3.5), 2.2, GREEN, 1.0);
            ("Done".into(), "Nice work \u{00B7} click for another")
        }
        _ => {
            let grow_play = 1.0 + hover * 0.15;
            c.triangle([(cx - 3.5 * grow_play, cy - 6.0 * grow_play), (cx + 6.0 * grow_play, cy), (cx - 3.5 * grow_play, cy + 6.0 * grow_play)], WHITE, 0.6 + 0.35 * hover);
            ("25:00".into(), "Start a focus session")
        }
    };
    let tx = x + 54.0;
    if state.focus_done.is_some() && left.is_none() {
        tinted(c, GREEN, |c| c.text(tx, cy - 8.0, 15.0, 600, 1.0, 0, &big));
    } else {
        c.text(tx, cy - 8.0, 15.0, 600, if left.is_some() { 1.0 } else { 0.75 }, 0, &big);
    }
    c.text_in(tx, cy + 10.0, 10.5, 400, 0.5, x + w - 10.0 - tx, small);
}

/// The School page: a Canvas row opens it in the browser; the invite opens the link file;
/// the focus tile starts or stops the timer.
fn school_click(state: &mut State, x: f32, y: f32) -> Option<Command> {
    if (12.0..=428.0).contains(&x) && (DUE_Y..=DUE_Y + DUE_H).contains(&y) {
        let agenda = &state.agenda;
        let rows = due_rows(agenda);
        if !agenda.linked || (agenda.problem.is_some() && rows.is_empty()) {
            calendar::set_up();
            return Some(Command::Wake);
        }
        for (i, due) in rows.into_iter().enumerate() {
            if (due_row_y(i)..=due_row_y(i) + DUE_ROW).contains(&y) {
                github::open(&due.url);
                return Some(Command::Wake);
            }
        }
        return None;
    }
    if (12.0..=216.0).contains(&x) && (FOCUS_Y..=FOCUS_Y + FOCUS_H).contains(&y) {
        if state.focus.take().is_none() {
            state.focus = Some(Instant::now() + FOCUS_FOR);
        }
        state.focus_done = None;
        return Some(Command::Wake);
    }
    None
}

// ---- rings ----

struct Ring {
    label: String,
    part: f32,
    inner: Option<f32>, // a second, smaller ring inside
    value: String,
    count: Option<f32>, // when the value is a percentage, it counts up with the sweep
    tone: Option<Rgb>,  // a fixed colour (Claude's orange, a warning); otherwise the page's
    sample: bool,       // made-up numbers: grey, and marked so
    alert: bool,        // running low or close to a limit: thicker, coloured words
}

impl Ring {
    fn real(label: &'static str, part: Option<f32>) -> Ring {
        let value = part.map_or("\u{2013}".into(), |p| format!("{}%", (p * 100.0).round() as i32));
        Ring { label: label.into(), part: part.unwrap_or(0.0), inner: None, value, count: part, tone: None, sample: false, alert: false }
    }
}

fn percent(v: Option<f32>) -> String {
    v.map_or("\u{2013}".into(), |p| format!("{}%", (p * 100.0).round() as i32))
}

/// Outer ring and big number: the 5-hour limit. Inner ring: the week.
fn claude_usage(state: &State) -> Ring {
    let reading = state.usage.reading;
    let age = reading.map_or(u64::MAX, |r| r.minutes_old);
    // a note older than five hours says nothing about the current 5-hour window
    let five = reading.and_then(|r| r.five_hours).filter(|_| age < 300);
    let week = reading.and_then(|r| r.week);
    let highest = five.unwrap_or(0.0).max(week.unwrap_or(0.0));
    let label = match age {
        u64::MAX => "No Claude data".into(),
        _ if highest >= 0.9 => "Nearly at limit".into(),
        _ if highest >= 0.75 => "Near limit".into(),
        0..=29 => format!("5h \u{00B7} wk {}", percent(week)),
        30..=119 => format!("{age} min old"),
        _ => format!("{} h old", age / 60),
    };
    let value = if five.is_some() || week.is_none() { percent(five) } else { format!("wk {}", percent(week)) };
    let tone = if highest >= 0.9 { RED } else if highest >= 0.75 { YELLOW } else { ORANGE };
    Ring { label, part: five.unwrap_or(0.0), inner: Some(week.unwrap_or(0.0)), value, count: five, tone: Some(tone), sample: false, alert: highest >= 0.75 }
}

fn cpu(state: &State) -> Ring {
    Ring::real("CPU", state.stats.cpu)
}

fn battery(state: &State) -> Ring {
    let Some(b) = state.stats.battery else { return Ring::real("No battery", None) };
    let label = match b.percent {
        _ if b.charging => "Charging",
        _ if b.plugged => "Plugged in",
        0..=10 => "Very low",
        11..=20 => "Low",
        _ => "Battery",
    };
    let mut ring = Ring::real(label, Some(b.percent as f32 / 100.0));
    ring.alert = !b.plugged && b.percent <= 20;
    ring.tone = match b.percent {
        _ if b.charging => Some(GREEN),
        _ if b.plugged => None,
        0..=10 => Some(RED),
        11..=20 => Some(YELLOW),
        _ => None,
    };
    // charging and running low still come first; the chip at the top says it then
    if state.saver_showing() && !b.charging && (b.plugged || b.percent > 20) {
        (ring.label, ring.tone, ring.alert) = ("Saver on".into(), Some(LIME), true);
    }
    let (x, y, w, h) = BATTERY;
    if lit(state, x, y, w, h) > 0.0 {
        ring.label = if state.show_saver { "Hide saver" } else { "Show saver" }.into();
    }
    ring
}

// ---- battery saver ----

/// How long the bar says "Saver on" in words before only the badge stays.
const SAVER_ANNOUNCED_FOR: Duration = Duration::from_secs(6);
/// The battery tile on the Balanced page. A click shows or hides battery saver everywhere.
const BATTERY: (f32, f32, f32, f32) = (296.0, 218.0, 132.0, 72.0);

/// A leaf leaning right, with its vein in the colour behind it. `r` is half its size.
fn leaf(c: &mut Canvas, x: f32, y: f32, r: f32, ink: Rgb, behind: Rgb) {
    for k in 0..=12 {
        let t = k as f32 / 12.0;
        let along = (t - 0.5) * 1.7 * r;
        c.circle(x + along * 0.75, y - along * 0.75, (t * (1.0 - t)).sqrt() * r * 0.95 + 0.25, ink, 1.0);
    }
    c.line((x - r * 0.85, y + r * 0.85), (x - r * 0.4, y + r * 0.4), r * 0.2, ink, 1.0);
    c.line((x - r * 0.35, y + r * 0.35), (x + r * 0.3, y - r * 0.3), r * 0.2, behind, 1.0);
}

fn saver_badge(c: &mut Canvas, x: f32, y: f32, r: f32) {
    c.circle(x, y, r, LIME, 1.0);
    leaf(c, x, y, r * 0.65, INK, LIME);
}

/// The leaf in the corner of the battery tile: lime when battery saver is shown, crossed out when hidden.
fn saver_switch(c: &mut Canvas, state: &State) {
    let (x, y, w, h) = BATTERY;
    let hover = lit(state, x, y, w, h);
    c.outline(x, y, w, h, 16.0, WHITE, 0.25 * hover);
    let (lx, ly) = (x + w - 14.0, y + 14.0);
    if state.saver_showing() {
        c.outline(x, y, w, h, 16.0, LIME, 0.8);
        saver_badge(c, lx, ly, 8.0);
    } else if state.show_saver {
        leaf(c, lx, ly, 5.0, LIME, INK);
    } else {
        leaf(c, lx, ly, 5.0, GREY, INK);
        c.line((lx - 6.0, ly - 6.0), (lx + 6.0, ly + 6.0), 1.6, WHITE, 0.9);
    }
}

fn saver_click(state: &mut State, x: f32, y: f32) -> bool {
    let (left, top, w, h) = BATTERY;
    let hit = state.preset == Preset::Balanced && (left..=left + w).contains(&x) && (top..=top + h).contains(&y);
    if hit {
        state.show_saver = !state.show_saver;
        saver::remember(state.show_saver);
    }
    hit
}

mod saver {
    use std::path::PathBuf;

    fn file() -> Option<PathBuf> {
        std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("Documents").join("Island").join("battery-saver.txt"))
    }

    /// Shown unless "hide" was chosen.
    pub fn shown() -> bool {
        file().and_then(|f| std::fs::read_to_string(f).ok()).is_none_or(|t| t.trim_start_matches('\u{FEFF}').trim() != "hide")
    }

    pub fn remember(show: bool) {
        if let Some(f) = file() {
            if let Some(folder) = f.parent() {
                let _ = std::fs::create_dir_all(folder);
            }
            let _ = std::fs::write(f, if show { "show" } else { "hide" });
        }
    }
}

/// A row of three ring tiles; each rises in and sweeps up on its own beat, starting at card `k`.
fn rings(c: &mut Canvas, state: &State, base: f32, k: usize, y: f32, h: f32, items: &[Ring]) {
    for (i, ring) in items.iter().enumerate() {
        enter(c, state, base, k + i);
        let sweep = grow(state, k + i);
        let x = 12.0 + i as f32 * 142.0;
        c.tile(x, y, 132.0, h);
        let tone = ring.tone.unwrap_or(state.preset.accent());
        if ring.sample {
            tinted(c, GREY, |c| c.text(x + 132.0 - 12.0, y + 13.0, 8.5, 600, 0.8, 2, "SAMPLE"));
        }
        let r = (h / 2.0 - 13.0).min(18.0);
        let (cx, cy) = (x + 14.0 + r, y + h / 2.0);
        let (thick, strength) = match (ring.alert, ring.sample) {
            (true, _) => (6.5, 1.0),
            (_, true) => (4.5, 0.6),
            _ => (4.5, 0.95),
        };
        c.ring(cx, cy, r, thick, ring.part * sweep, tone, strength);
        if let Some(part) = ring.inner {
            c.ring(cx, cy, r - 8.0, 3.5, part * sweep, tone, strength * 0.55);
        }
        let tx = cx + r + 12.0;
        let room = x + 132.0 - 8.0 - tx;
        let value = match ring.count {
            Some(p) if sweep < 1.0 => format!("{}%", (p * sweep * 100.0).round() as i32),
            _ => ring.value.clone(),
        };
        c.text_in(tx, cy - 8.0, 15.0, 600, if ring.sample { 0.55 } else { 1.0 }, room, &value);
        if ring.alert {
            tinted(c, tone, |c| c.text_in(tx, cy + 10.0, 10.5, 600, 1.0, room, &ring.label));
        } else {
            c.text_in(tx, cy + 10.0, 10.5, 400, 0.5, room, &ring.label);
        }
    }
}

/// The mode HP last noted, and how long ago, since it is not asked live.
fn omen(state: &State) -> String {
    let reading = state.game.now;
    let Some((name, minutes)) = reading.mode else {
        return if reading.looked { "Omen: \u{2013}".into() } else { "Omen: \u{2026}".into() };
    };
    let age = match minutes {
        0..=1 => "just now".into(),
        2..=59 => format!("{minutes}m ago"),
        60..=1439 => format!("{}h ago", minutes / 60),
        _ => format!("{}d ago", minutes / 1440),
    };
    format!("Omen: {name}  \u{00B7}  {age}")
}

/// The processor over the last minute, newest at the right. It draws in from the left.
fn graph(c: &mut Canvas, state: &State, y: f32, h: f32) {
    let accent = state.preset.accent();
    c.tile(12.0, y, 416.0, h);
    c.text(24.0, y + 18.0, 12.0, 600, 0.95, 0, "CPU");
    c.text(54.0, y + 18.0, 11.0, 400, 0.45, 0, "last minute");
    let up = format!("up {}", uptime(state.stats.uptime));
    if state.stats.uptime >= state.restart_after {
        tinted(c, YELLOW, |c| c.text(230.0, y + 18.0, 11.0, 600, 0.95, 2, &up));
    } else {
        c.text(230.0, y + 18.0, 11.0, 400, 0.6, 2, &up);
    }
    c.rect(240.0, y + 8.0, 176.0, 21.0, 10.5, WHITE, 0.10);
    c.text(328.0, y + 18.5, 11.0, 400, 0.75, 1, &omen(state));
    // faint guide lines at 0% and 50%
    let base = y + h - 10.0;
    let height = h - 44.0;
    c.rect(24.0, base - 0.5, 392.0, 1.0, 0.5, WHITE, 0.10);
    c.rect(24.0, base - height / 2.0 - 0.5, 392.0, 1.0, 0.5, WHITE, 0.05);
    let history = &state.stats.history;
    if history.len() < 2 {
        c.text(220.0, y + h / 2.0 + 10.0, 11.0, 400, 0.5, 1, "measuring\u{2026}");
        return;
    }
    let step = 392.0 / (HISTORY - 1) as f32;
    let first = HISTORY - history.len();
    let reach = 24.0 + 392.0 * grow(state, 1);
    let point = |i: usize| (24.0 + (first + i) as f32 * step, base - history[i] * height);
    for i in 0..history.len() - 1 {
        let (a, b) = (point(i), point(i + 1));
        if b.0 > reach {
            break;
        }
        c.line((a.0, a.1), (a.0, base), 4.0, accent, 0.10);
        c.line(a, b, 2.0, accent, 0.95);
    }
    // the newest reading, as a dot with a soft halo
    if let Some(&last) = history.back() {
        let (lx, ly) = (24.0 + (first + history.len() - 1) as f32 * step, base - last * height);
        if lx <= reach + 0.5 {
            c.circle(lx, ly, 6.0, accent, 0.2);
            c.circle(lx, ly, 3.0, accent, 1.0);
        }
    }
}

// ---- restarting before a game ----

/// How long "Later" puts the popup off.
const SNOOZE_FOR: Duration = Duration::from_secs(4 * 3600);
const POPUP: (f32, f32, f32, f32) = (17.0, 84.0, 406.0, 64.0); // over the graph
const LATER: (f32, f32, f32, f32) = (346.0, 103.0, 58.0, 26.0);

/// 9 hours, unless Documents\Island\restart-hours.txt holds another number. In minutes.
fn restart_after() -> u64 {
    let file = std::env::var_os("USERPROFILE").map(|h| std::path::PathBuf::from(h).join("Documents").join("Island").join("restart-hours.txt"));
    let hours = file.and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| t.trim_start_matches('\u{FEFF}').trim().parse::<f32>().ok());
    (hours.filter(|h| *h > 0.0).unwrap_or(9.0) * 60.0) as u64
}

fn uptime(minutes: u64) -> String {
    match minutes {
        0..=59 => format!("{minutes}m"),
        60..=1439 => format!("{}h {}m", minutes / 60, minutes % 60),
        _ => format!("{}d {}h", minutes / 1440, minutes / 60 % 24),
    }
}

/// A small popup over the graph once the laptop has been on too long.
fn restart_popup(c: &mut Canvas, state: &State) {
    if !state.restart_due() {
        return;
    }
    let (x, y, w, h) = POPUP;
    let mid = y + h / 2.0;
    c.rect(x, y, w, h, 14.0, INK, 0.97);
    c.rect(x, y, w, h, 14.0, YELLOW, 0.10);
    c.outline(x, y, w, h, 14.0, YELLOW, 0.55);
    // a round arrow: start again
    let (ix, iy, r) = (x + 28.0, mid, 8.0);
    c.circle(ix, iy, 17.0, YELLOW, 0.16);
    let at = |turn: f32| (ix + r * turn.cos(), iy + r * turn.sin());
    for k in 0..16 {
        let a = -0.3 + k as f32 * 0.33;
        c.line(at(a), at(a + 0.33), 2.2, YELLOW, 1.0);
    }
    let (tx, ty) = at(-0.3 + 16.0 * 0.33);
    c.triangle([(tx - 5.0, ty - 2.0), (tx + 4.0, ty - 3.0), (tx + 2.5, ty + 4.5)], YELLOW, 1.0);
    c.text(x + 56.0, mid - 8.0, 13.0, 600, 1.0, 0, "Restart before you game");
    c.text(x + 56.0, mid + 10.0, 11.0, 400, 0.65, 0, &format!("On for {} since the last restart", uptime(state.stats.uptime)));
    let (bx, by, bw, bh) = LATER;
    c.rect(bx, by, bw, bh, bh / 2.0, WHITE, 0.12 + 0.12 * lit(state, bx, by, bw, bh));
    c.text(bx + bw / 2.0, by + bh / 2.0, 11.0, 600, 0.9, 1, "Later");
}

/// "Later" puts the popup off for a while.
fn restart_click(state: &mut State, x: f32, y: f32) -> bool {
    let (bx, by, bw, bh) = LATER;
    let hit = state.preset == Preset::Gaming && state.restart_due() && (bx..=bx + bw).contains(&x) && (by..=by + bh).contains(&y);
    if hit {
        state.snoozed = Some(Instant::now());
    }
    hit
}

// ---- the Play page: the emulator and the controllers ----

const DRIVE_Y: f32 = 48.0;
const DRIVE_H: f32 = 66.0;
const PADS_Y: f32 = 122.0;
const PADS_H: f32 = 166.0;
const MINE_Y: f32 = PADS_Y + 26.0;
const MINE_H: f32 = 48.0;
const PAD_ROW: f32 = 24.0;

fn pad_row_y(i: usize) -> f32 {
    PADS_Y + 82.0 + i as f32 * PAD_ROW
}

fn play(c: &mut Canvas, state: &State, base: f32) {
    let e = &state.emu;
    let accent = state.preset.accent();

    // the drive: where the emulator is, and a click starts it
    enter(c, state, base, 1);
    let found = e.drive.as_ref();
    let hover = if found.is_some() { lit(state, 12.0, DRIVE_Y, 416.0, DRIVE_H) } else { 0.0 };
    c.glass_lit(12.0, DRIVE_Y, 416.0, DRIVE_H, 16.0, hover);
    let mid = DRIVE_Y + DRIVE_H / 2.0;
    drive_glyph(c, 44.0, mid, if found.is_some() { accent } else { WHITE }, found.is_some());
    let (title, words) = match found {
        Some(d) => {
            let place = if d.label.is_empty() { format!("Drive {}:", d.letter) } else { format!("{} ({}:)", d.label, d.letter) };
            let words = match (&d.exe, e.starting()) {
                (Some(_), true) => format!("{place}  \u{00B7}  starting\u{2026}"),
                (Some(_), false) => format!("{place}  \u{00B7}  click to play"),
                (None, _) => format!("{place}  \u{00B7}  run from source, click to open it"),
            };
            (crate::emu::name().unwrap_or("Emulator").to_string(), words)
        }
        None if crate::emu::name().is_none() => ("No emulator set up".into(), "Name yours in Documents\\Island\\emulator.txt".into()),
        None if !e.looked => (format!("Looking for {}\u{2026}", crate::emu::name().unwrap_or("it")), "Checking your drives".into()),
        None => ("Plug in your emulation drive".into(), format!("{} isn\u{2019}t on any drive right now", crate::emu::name().unwrap_or("It"))),
    };
    c.text_in(76.0, mid - 8.0, 14.0, 600, if found.is_some() { 1.0 } else { 0.8 }, 300.0, &title);
    c.text_in(76.0, mid + 10.0, 11.0, 400, 0.55, 300.0, &words);
    if found.is_some() {
        arrow(c, 400.0 + hover * 3.0, mid, hover);
    }

    // the controllers: yours first, then any others that could join in
    enter(c, state, base, 2);
    c.tile(12.0, PADS_Y, 416.0, PADS_H);
    c.text(26.0, PADS_Y + 14.0, 8.5, 600, 0.4, 0, "CONTROLLERS");
    let count = match e.pads.len() {
        0 => "none plugged in".to_string(),
        n => format!("{n} connected"),
    };
    c.text(414.0, PADS_Y + 14.0, 9.5, 400, 0.45, 2, &count);

    let my = e.my_pad();
    let my_mid = MINE_Y + MINE_H / 2.0;
    let missing = my.is_none() && (e.has_mine() || e.pads.is_empty());
    let hover = if missing { lit(state, 18.0, MINE_Y, 404.0, MINE_H) } else { 0.0 };
    c.rect(18.0, MINE_Y, 404.0, MINE_H, 12.0, WHITE, 0.06 + 0.06 * hover);
    let (glyph_tone, glyph_alpha) = if my.is_some() { (accent, 1.0) } else { (WHITE, 0.4) };
    c.rect(28.0, my_mid - 16.0, 32.0, 32.0, 9.0, glyph_tone, 0.16);
    icon(c, Preset::Gaming, 44.0, my_mid, glyph_tone, glyph_alpha, INK);
    let (title, words, tone): (String, String, Option<Rgb>) = match (my, e.mine_name()) {
        (Some(p), _) => {
            // with a twin plugged in too, yours is the one plugged in first
            let first = if e.has_twin() { "plugged in first" } else { "Your controller" };
            let mut parts = vec![first.to_string(), if p.bluetooth { "Bluetooth".into() } else if p.wired { "cable".into() } else { "connected".into() }];
            if let Some(level) = p.battery.filter(|_| !p.wired) {
                parts.push(["battery empty", "battery low", "battery half", "battery full"][level.min(3) as usize].into());
            }
            (p.name.clone(), parts.join("  \u{00B7}  "), None)
        }
        // its dongle is plugged in with nothing on it: the controller only needs turning on
        (None, Some(name)) if !e.receivers.is_empty() => (name.to_string(), format!("{} plugged in \u{00B7} turn your controller on", e.receivers[0]), Some(YELLOW)),
        (None, Some(name)) => (
            name.to_string(),
            "Not connected \u{00B7} press its home button, or click for Bluetooth".into(),
            Some(YELLOW),
        ),
        (None, None) if e.pads.is_empty() && !e.receivers.is_empty() => ("No controller yet".into(), format!("{} plugged in \u{00B7} turn your controller on", e.receivers[0]), None),
        (None, None) if e.pads.is_empty() => ("No controller yet".into(), "Turn yours on or plug it in \u{00B7} click for Bluetooth".into(), None),
        (None, None) => ("Which one is yours?".into(), "Click your controller below to remember it".into(), None),
    };
    c.text_in(72.0, my_mid - 8.0, 13.0, 600, if my.is_some() { 1.0 } else { 0.8 }, 300.0, &title);
    match tone {
        Some(t) => tinted(c, t, |c| c.text_in(72.0, my_mid + 9.0, 10.5, 400, 0.85, 300.0, &words)),
        None => c.text_in(72.0, my_mid + 9.0, 10.5, 400, 0.55, 300.0, &words),
    }
    if my.is_some() {
        c.circle(404.0, my_mid, 6.0, GREEN, 0.2);
        c.circle(404.0, my_mid, 3.0, GREEN, 1.0);
    } else if missing {
        arrow(c, 398.0 + hover * 3.0, my_mid, hover);
    }

    let others = e.others();
    let heading = if !e.has_mine() { "PLUGGED IN" } else { "MORE PLAYERS" };
    if !(others.is_empty() && !e.has_mine()) {
        c.text(26.0, PADS_Y + 80.0 - 4.0, 8.5, 600, 0.35, 0, heading);
    }
    if others.is_empty() {
        let words = if e.has_mine() { "No other controllers \u{2014} connect one for player 2" } else { "" };
        c.text(220.0, pad_row_y(0) + PAD_ROW / 2.0 + 14.0, 11.0, 400, 0.45, 1, words);
    }
    // unless yours is surely here (by Bluetooth), the one clicked is yours too: the same
    // controller connected another way
    let pick = if e.has_mine() && !e.picks_replace() { "this is mine too" } else { "make this mine" };
    for (i, pad) in others.into_iter().take(3).enumerate() {
        let y = pad_row_y(i) + 4.0;
        let mid = y + PAD_ROW / 2.0;
        let hover = lit(state, 16.0, y, 408.0, PAD_ROW);
        if hover > 0.0 {
            c.rect(18.0, y + 1.0, 404.0, PAD_ROW - 2.0, 8.0, WHITE, 0.08);
        }
        c.circle(30.0, mid, 3.0, accent, 0.85);
        c.text_in(42.0, mid, 11.5, 600, 0.92, 240.0, &pad.name);
        let how = if hover > 0.0 { pick } else if pad.bluetooth { "Bluetooth" } else { "connected" };
        if hover > 0.0 {
            tinted(c, accent, |c| c.text(414.0, mid, 10.5, 600, 0.95, 2, how));
        } else {
            c.text(414.0, mid, 10.0, 400, 0.45, 2, how);
        }
    }
}

/// A drive: a flat box with a light, in the page's colour once the emulator is found on it.
fn drive_glyph(c: &mut Canvas, x: f32, y: f32, tone: Rgb, found: bool) {
    c.rect(x - 22.0, y - 22.0, 44.0, 44.0, 10.0, tone, 0.16);
    c.rect(x - 13.0, y - 8.0, 26.0, 16.0, 4.0, tone, if found { 0.9 } else { 0.4 });
    c.rect(x - 9.0, y - 1.0, 10.0, 2.0, 1.0, INK, 0.5);
    c.circle(x + 7.5, y, 2.0, if found { GREEN } else { INK }, if found { 1.0 } else { 0.5 });
}

/// The Play page: the drive starts the emulator; a missing controller opens Bluetooth; another
/// controller's row makes it yours.
fn play_click(state: &mut State, x: f32, y: f32) -> Option<Command> {
    if !(12.0..=428.0).contains(&x) {
        return None;
    }
    if (DRIVE_Y..=DRIVE_Y + DRIVE_H).contains(&y) {
        state.emu.launch();
        return Some(Command::Wake);
    }
    if (MINE_Y..=MINE_Y + MINE_H).contains(&y) {
        let e = &state.emu;
        if e.my_pad().is_none() && (e.has_mine() || e.pads.is_empty()) {
            emu::bluetooth();
            return Some(Command::Wake);
        }
        return None;
    }
    let others: Vec<(String, String)> = state.emu.others().iter().take(3).map(|p| (p.key(), p.name.clone())).collect();
    for (i, (key, name)) in others.into_iter().enumerate() {
        let top = pad_row_y(i) + 4.0;
        if (top..=top + PAD_ROW).contains(&y) {
            state.emu.make_mine(key, name);
            return Some(Command::Wake);
        }
    }
    None
}

// ---- the Create page: GitHub and Claude ----

const STAT_Y: f32 = 48.0;
const STAT_H: f32 = 54.0;
const LIST_Y: f32 = 110.0;
const LIST_H: f32 = 110.0;
const ROW_H: f32 = 24.0;
const LOWER_Y: f32 = 228.0;
const LOWER_H: f32 = 62.0;

/// What each number tile opens on GitHub.
const STAT_PAGES: [&str; 3] = ["https://github.com/pulls", "https://github.com/pulls/review-requested", "https://github.com/issues/assigned"];

fn row_y(i: usize) -> f32 {
    LIST_Y + 7.0 + i as f32 * ROW_H
}

fn repo_y(i: usize) -> f32 {
    LOWER_Y + 30.0 + i as f32 * 17.0
}

fn create(c: &mut Canvas, state: &State, base: f32) {
    let feed = &state.github;
    let accent = state.preset.accent();

    // three counts: open pull requests, reviews waiting on you, issues assigned to you
    let stats = [(feed.prs, "Your PRs", accent), (feed.reviews, "To review", YELLOW), (feed.issues, "Assigned issues", GREEN)];
    for (i, (count, label, tone)) in stats.into_iter().enumerate() {
        enter(c, state, base, 1 + i);
        let x = 12.0 + i as f32 * 142.0;
        let hover = lit(state, x, STAT_Y, 132.0, STAT_H);
        c.glass_lit(x, STAT_Y, 132.0, STAT_H, 16.0, hover);
        let shown = if feed.read { format!("{}", (count as f32 * grow(state, 1 + i)).round() as u32) } else { "\u{2013}".into() };
        let busy = count > 0;
        c.rect(x + 12.0, STAT_Y + 14.0, 3.0, STAT_H - 28.0, 1.5, if busy { tone } else { WHITE }, if busy { 0.95 } else { 0.2 });
        if busy {
            tinted(c, tone, |c| c.text(x + 24.0, STAT_Y + 19.0, 20.0, 600, 1.0, 0, &shown));
        } else {
            c.text(x + 24.0, STAT_Y + 19.0, 20.0, 600, 0.55, 0, &shown);
        }
        c.text_in(x + 24.0, STAT_Y + 39.0, 10.5, 400, 0.55, 100.0, label);
        c.text(x + 132.0 - 14.0 + hover * 2.0, STAT_Y + 19.0, 11.0, 600, 0.25 + 0.5 * hover, 2, "\u{203A}");
    }

    // what moved most recently: your open issues and pull requests
    enter(c, state, base, 4);
    c.tile(12.0, LIST_Y, 416.0, LIST_H);
    if feed.items.is_empty() {
        let words = match (&feed.problem, feed.read) {
            (Some(problem), _) => problem.as_str(),
            (None, false) => "Asking GitHub\u{2026}",
            (None, true) => "Nothing open that involves you",
        };
        c.text(220.0, LIST_Y + LIST_H / 2.0, 12.0, 400, 0.55, 1, words);
    }
    for (i, item) in feed.items.iter().take(4).enumerate() {
        // rows slide in one by one too
        let e = ease((state.intro - 0.3 - i as f32 * 0.05) / 0.35);
        c.fade = base * ease((state.intro - 0.24) / 0.38) * e;
        c.shift_y = (1.0 - e) * 8.0;
        let y = row_y(i);
        let mid = y + ROW_H / 2.0;
        let hover = lit(state, 16.0, y, 408.0, ROW_H);
        if hover > 0.0 {
            c.rect(18.0, y + 1.0, 404.0, ROW_H - 2.0, 8.0, WHITE, 0.08);
        }
        kind_mark(c, item, 32.0, mid);
        c.text_in(46.0, mid, 10.5, 600, 0.5, 92.0, &format!("{} #{}", item.repo, item.number));
        c.text_in(142.0, mid, 11.5, 400, 0.92, 238.0, &item.title);
        let check = match item.check { Check::Passing => Some(GREEN), Check::Failing => Some(RED), Check::Running => Some(YELLOW), Check::None => None };
        if let Some(tone) = check {
            c.circle(392.0, mid, 3.0, tone, 1.0);
        }
        c.text(416.0, mid, 10.0, 400, 0.45, 2, &github::ago(item.updated));
    }

    // lower left: the repositories you pushed to last
    enter(c, state, base, 5);
    c.tile(12.0, LOWER_Y, 204.0, LOWER_H);
    c.text(26.0, LOWER_Y + 13.0, 8.5, 600, 0.4, 0, "RECENT REPOS");
    for (i, repo) in feed.repos.iter().take(2).enumerate() {
        let y = repo_y(i);
        let hover = lit(state, 16.0, y - 9.0, 196.0, 18.0);
        if hover > 0.0 {
            c.rect(18.0, y - 8.0, 192.0, 16.0, 6.0, WHITE, 0.08);
        }
        c.rect(26.0, y - 4.0, 8.0, 8.0, 2.0, accent, 0.9);
        c.text_in(42.0, y, 12.0, 600, 0.92, 128.0, &repo.name);
        c.text(204.0, y, 10.0, 400, 0.45, 2, &github::ago(repo.pushed));
    }

    // lower right: Claude, its sessions and how much of the plan is used
    enter(c, state, base, 6);
    let x = 224.0;
    c.tile(x, LOWER_Y, 204.0, LOWER_H);
    claude_mark(c, state, x + 20.0, LOWER_Y + 18.0, 1.0);
    c.text(x + 36.0, LOWER_Y + 18.0, 12.5, 600, 1.0, 0, "Claude");
    let usage = state.usage.reading;
    let five = usage.and_then(|r| r.five_hours).filter(|_| usage.is_some_and(|r| r.minutes_old < 300));
    let week = usage.and_then(|r| r.week);
    c.text(x + 192.0, LOWER_Y + 18.0, 10.0, 400, 0.55, 2, &format!("5h {}  \u{00B7}  wk {}", percent(five), percent(week)));
    let [working, needs, done] = state.sessions;
    if working + needs + done == 0 {
        c.text(x + 16.0, LOWER_Y + 38.0, 10.5, 400, 0.45, 0, "No sessions running");
    } else {
        let parts = [(working, "working", ORANGE), (needs, "waiting", YELLOW), (done, "done", GREEN)];
        for (slot, (n, word, tone)) in parts.into_iter().enumerate() {
            let sx = x + 16.0 + [0.0, 68.0, 132.0][slot];
            let pulse = if word == "waiting" && n > 0 { 0.5 + 0.5 * (state.t * 5.0).sin() } else { 0.0 };
            if pulse > 0.0 {
                c.circle(sx + 3.0, LOWER_Y + 38.0, 5.5 + pulse * 1.5, tone, 0.25 * pulse);
            }
            c.circle(sx + 3.0, LOWER_Y + 38.0, 3.0, tone, if n > 0 { 1.0 } else { 0.3 });
            c.text(sx + 11.0, LOWER_Y + 38.0, 10.5, if n > 0 { 600 } else { 400 }, if n > 0 { 0.9 } else { 0.4 }, 0, &format!("{n} {word}"));
        }
    }
    // the 5-hour use as a thin bar along the bottom, in Claude's colour (yellow/red near the limit)
    let used = five.unwrap_or(0.0).clamp(0.0, 1.0) * grow(state, 6);
    let tone = if used >= 0.9 { RED } else if used >= 0.75 { YELLOW } else { ORANGE };
    c.rect(x + 16.0, LOWER_Y + 51.0, 172.0, 3.0, 1.5, WHITE, 0.12);
    if used > 0.0 {
        c.rect(x + 16.0, LOWER_Y + 51.0, (172.0 * used).max(3.0), 3.0, 1.5, tone, 0.95);
    }
}

/// Green ring-and-dot for an issue; the pull-request fork in lavender (grey while a draft).
fn kind_mark(c: &mut Canvas, item: &github::Item, x: f32, y: f32) {
    if item.pull {
        let tone = if item.draft { GREY } else { (0xC9, 0xB6, 0xFF) };
        c.line((x - 3.0, y - 4.5), (x - 3.0, y + 4.5), 1.6, tone, 1.0);
        c.circle(x - 3.0, y - 4.5, 1.9, tone, 1.0);
        c.circle(x - 3.0, y + 4.5, 1.9, tone, 1.0);
        c.line((x + 3.5, y - 3.0), (x + 3.5, y + 4.5), 1.6, tone, 1.0);
        c.circle(x + 3.5, y + 4.5, 1.9, tone, 1.0);
        c.line((x + 3.5, y - 3.0), (x + 1.0, y - 5.5), 1.6, tone, 1.0);
    } else {
        c.ring(x, y, 5.0, 1.6, 1.0, GREEN, 1.0);
        c.circle(x, y, 1.8, GREEN, 1.0);
    }
}

// ---- Claude's mark ----

/// The Claude logo in its orange. Turning = working, green tick = done,
/// yellow ! with a pulse = waiting for you, faint white = not running.
fn claude_mark(c: &mut Canvas, state: &State, x: f32, y: f32, k: f32) {
    const RAYS: [f32; 11] = [1.0, 0.72, 0.94, 0.78, 1.0, 0.7, 0.9, 0.82, 0.96, 0.74, 0.88];
    let working = state.claude == Status::Working;
    let turn = if working { state.spin * 1.8 } else { 0.0 };
    let size = k * if working { 8.5 + (state.spin * 4.0).sin() * 0.7 } else { 8.5 };
    let (tone, strength) = if state.claude == Status::Closed { (WHITE, 0.3) } else { (ORANGE, 1.0) };
    if state.claude == Status::NeedsYou {
        let pulse = 0.5 + 0.5 * (state.t * 5.0).sin();
        c.circle(x, y, (11.0 + pulse * 3.0) * k, YELLOW, 0.10 + 0.12 * pulse);
    }
    for (i, length) in RAYS.into_iter().enumerate() {
        let angle = turn + i as f32 / RAYS.len() as f32 * std::f32::consts::TAU;
        let (dx, dy) = (angle.cos(), angle.sin());
        c.line((x + dx * 1.2 * k, y + dy * 1.2 * k), (x + dx * size * length, y + dy * size * length), 1.9 * k, tone, strength);
    }
    let (bx, by) = (x + 7.5 * k, y + 6.0 * k);
    match state.claude {
        Status::Done => {
            c.circle(bx, by, 5.5 * k, GREEN, 1.0);
            c.line((bx - 2.8 * k, by), (bx - 0.8 * k, by + 2.2 * k), 1.5 * k, INK, 1.0);
            c.line((bx - 0.8 * k, by + 2.2 * k), (bx + 2.8 * k, by - 1.8 * k), 1.5 * k, INK, 1.0);
        }
        Status::NeedsYou => {
            c.circle(bx, by, 5.5 * k, YELLOW, 1.0);
            c.line((bx, by - 2.8 * k), (bx, by + 0.5 * k), 1.8 * k, INK, 1.0);
            c.circle(bx, by + 2.9 * k, k, INK, 1.0);
        }
        _ => {}
    }
}

// ---- clicks ----

/// Handles a click on the open home. Returns None if nothing was hit,
/// otherwise what the music/sound side should do (Wake = only redraw).
pub fn click(state: &mut State, x: f32, y: f32) -> Option<Command> {
    if (x - CLOSE.0).hypot(y - CLOSE.1) <= 13.0 {
        state.quit = true;
        return Some(Command::Wake);
    }
    if (x - THEME.0).hypot(y - THEME.1) <= 13.0 {
        state.light = !state.light;
        theme::remember(state.light);
        return Some(Command::Wake);
    }
    for (i, preset) in Preset::ALL.into_iter().enumerate() {
        if (x - button_x(i)).hypot(y - BUTTON_Y) <= 18.0 {
            if preset != state.preset {
                state.from = state.preset;
                state.preset = preset;
                state.intro = 0.0; // the new page's cards come in
            }
            return Some(Command::Wake);
        }
    }
    if (y - BUTTON_Y).abs() <= 12.0 {
        if (12.0..=32.0).contains(&x) {
            return Some(Command::Mute);
        }
        if (VOLUME_X - 6.0..=VOLUME_X + VOLUME_W + 6.0).contains(&x) && state.now.volume.is_some() {
            let level = ((x - VOLUME_X) / VOLUME_W).clamp(0.0, 1.0);
            state.now.volume = Some(level);
            return Some(Command::Volume(level));
        }
    }
    if saver_click(state, x, y) {
        return Some(Command::Wake);
    }
    if restart_click(state, x, y) {
        return Some(Command::Wake);
    }
    if on_bible(state.preset, x, y) {
        crate::bible::open();
        return Some(Command::Wake);
    }
    if state.preset == Preset::Create {
        return create_click(state, x, y);
    }
    if state.preset == Preset::Play {
        return play_click(state, x, y);
    }
    if state.preset == Preset::School {
        if let Some(done) = school_click(state, x, y) {
            return Some(done);
        }
    }
    if state.now.has_media {
        if let Some(seek) = seek_click(state, x, y) {
            return Some(seek);
        }
    }
    if let (true, Some(mid)) = (state.now.has_media, music_button_y(state.preset)) {
        if (x - PLAY_X).hypot(y - mid) <= 17.0 {
            return Some(Command::Toggle);
        }
        if (x - PREVIOUS_X).hypot(y - mid) <= 16.0 {
            return Some(Command::Previous);
        }
        if (x - NEXT_X).hypot(y - mid) <= 16.0 {
            return Some(Command::Next);
        }
    }
    None
}

/// The Create page: each count opens its GitHub list, each row its issue, PR or repository.
fn create_click(state: &State, x: f32, y: f32) -> Option<Command> {
    let feed = &state.github;
    if (STAT_Y..=STAT_Y + STAT_H).contains(&y) {
        let i = ((x - 12.0) / 142.0).floor();
        if (0.0..3.0).contains(&i) && (x - 12.0 - i * 142.0) <= 132.0 {
            github::open(STAT_PAGES[i as usize]);
            return Some(Command::Wake);
        }
    }
    if (16.0..=424.0).contains(&x) {
        for (i, item) in feed.items.iter().take(4).enumerate() {
            if (row_y(i)..=row_y(i) + ROW_H).contains(&y) {
                github::open(&item.url);
                return Some(Command::Wake);
            }
        }
    }
    if (16.0..=212.0).contains(&x) {
        for (i, repo) in feed.repos.iter().take(2).enumerate() {
            if (y - repo_y(i)).abs() <= 9.0 {
                github::open(&repo.url);
                return Some(Command::Wake);
            }
        }
    }
    None
}

// ---- closing ----

const CLOSE: (f32, f32) = (414.0, 26.0);

/// A small × at the top right that quits the island (the desktop shortcut brings it back).
fn close_button(c: &mut Canvas, state: &State) {
    let (x, y) = CLOSE;
    let hover = lit(state, x - 12.0, y - 12.0, 24.0, 24.0);
    let (tone, ring) = if hover > 0.0 { (RED, 0.22) } else { (WHITE, 0.08) };
    c.circle(x, y, 11.0, tone, ring);
    c.line((x - 3.5, y - 3.5), (x + 3.5, y + 3.5), 1.8, tone, 0.55 + 0.4 * hover);
    c.line((x + 3.5, y - 3.5), (x - 3.5, y + 3.5), 1.8, tone, 0.55 + 0.4 * hover);
}

// ---- light and dark ----

const THEME: (f32, f32) = (386.0, 26.0);

/// A sun (in the dark theme) or a moon (in the light one): the theme it switches to.
fn theme_button(c: &mut Canvas, state: &State) {
    let (x, y) = THEME;
    let hover = lit(state, x - 12.0, y - 12.0, 24.0, 24.0);
    c.circle(x, y, 11.0, WHITE, 0.08 + 0.08 * hover);
    let alpha = 0.6 + 0.35 * hover;
    if state.light {
        // a crescent: a disc with a bite taken out of it
        c.crescent(x, y, 5.5, WHITE, alpha);
    } else {
        c.circle(x, y, 3.2, WHITE, alpha);
        for i in 0..8 {
            let a = i as f32 * std::f32::consts::FRAC_PI_4;
            let (s, k) = a.sin_cos();
            c.line((x + k * 5.2, y + s * 5.2), (x + k * 6.8, y + s * 6.8), 1.4, WHITE, alpha);
        }
    }
}

mod theme {
    use std::path::PathBuf;

    fn file() -> Option<PathBuf> {
        std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("Documents").join("Island").join("theme.txt"))
    }

    /// Dark unless "light" was chosen.
    pub fn light() -> bool {
        file().and_then(|f| std::fs::read_to_string(f).ok()).is_some_and(|t| t.trim() == "light")
    }

    pub fn remember(light: bool) {
        if let Some(f) = file() {
            if let Some(folder) = f.parent() {
                let _ = std::fs::create_dir_all(folder);
            }
            let _ = std::fs::write(f, if light { "light" } else { "dark" });
        }
    }
}
