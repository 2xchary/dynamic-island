// What the island shows: the resting pill and the card home of each page.
// Clock, date, music, volume, CPU, RAM, battery, graphics load, Omen mode, the AI tools,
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
use crate::ai::{self, Status, Tool};
#[cfg(feature = "play")]
use crate::emu::{self, Emu};
use crate::game::Game;
use crate::github::{self, Check, Feed};
use crate::layout::{self, Ctx, Page, Pool, R};
use crate::media::{Command, Now};
use crate::system::{Stats, HISTORY};
use crate::alerts::Alerts;
use crate::ask::{Answer, Ask};
use crate::usage::Usage;
use crate::win::local_time;
use std::time::{Duration, Instant};

pub const PILL: (f32, f32) = (370.0, 38.0);
/// The smaller bar against the top edge, while a maximized window is in front.
pub const TUCKED: (f32, f32) = (176.0, 24.0);
/// How much wider the bar grows to say something.
pub const ALERT_ROOM: f32 = 70.0;
/// How wide it is when the focus timer has to fit too.
pub const TUCKED_FOCUS: f32 = 130.0;
/// And when it says what Claude is doing.
pub const TUCKED_DOING: f32 = 200.0;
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
pub enum Preset {
    Gaming,
    #[cfg(feature = "play")]
    Play,
    School,
    Balanced,
    Create,
}

impl Preset {
    #[cfg(feature = "play")]
    const ALL: [Preset; 5] = [Preset::Gaming, Preset::Play, Preset::School, Preset::Balanced, Preset::Create];
    #[cfg(not(feature = "play"))]
    const ALL: [Preset; 4] = [Preset::Gaming, Preset::School, Preset::Balanced, Preset::Create];
    pub fn name(self) -> &'static str {
        match self {
            Preset::Gaming => "Gaming",
            #[cfg(feature = "play")]
            Preset::Play => "Play",
            Preset::School => "School",
            Preset::Balanced => "Balanced",
            Preset::Create => "Create",
        }
    }
    fn accent(self) -> Rgb {
        match self {
            Preset::Gaming => (0xFF, 0x8F, 0x7A),
            #[cfg(feature = "play")]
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
    pub tools: Vec<Tool>, // the AI tools
    switched: Vec<(String, bool, Instant)>, // switches just clicked, until the next look has them
    pub settings: bool,   // the settings page is shown instead of the cards
    settings_page: usize,
    pub usage: Usage,
    pub game: Game, // graphics load and Omen mode, read only for the Gaming page
    #[cfg(feature = "play")]
    pub emu: Emu,   // the emulator drive and the controllers, read only for the Play page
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
    pub alerts: Alerts,            // brief messages on the small bar
    pub doing: Option<String>,     // what Claude is doing right now
    pub ask: Option<Shown>,        // the permission request in front
    pub put_off: Vec<u64>,         // requests put off with Later, until the island closes
    pub room: f32,                 // how much wider than usual the full bar is
    pub light: bool,               // light theme (remembered in Documents\Island\theme.txt)
    pub pool: Pool,                // the hollows, moving
    picked: [usize; 8],            // the open hollow of each page, until another is rested on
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
            tools: Vec::new(),
            switched: Vec::new(),
            settings: false,
            settings_page: 0,
            usage: Default::default(),
            game: Default::default(),
            #[cfg(feature = "play")]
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
            alerts: Alerts::default(),
            doing: None,
            ask: None,
            put_off: Vec::new(),
            room: 0.0,
            light: theme::light(),
            pool: Pool::default(),
            picked: [0; 8],
        }
    }
    /// Which layout page and what it needs, for the page showing now.
    fn layout(&self) -> (Page, Ctx) {
        let rows = match self.preset {
            Preset::School => due_rows(&self.agenda).len(),
            Preset::Create => self.github.items.len(),
            _ => 0,
        };
        let page = match self.preset {
            Preset::Balanced => Page::Balanced,
            Preset::Gaming => Page::Gaming,
            Preset::School => Page::School,
            Preset::Create => Page::Create,
            #[cfg(feature = "play")]
            Preset::Play => Page::Play,
        };
        let ctx = Ctx {
            open: self.picked[self.preset.index()],
            rows: rows.clamp(1, 4),
            restart: self.preset == Preset::Gaming && self.restart_due(),
            hours: (self.stats.uptime / 60) as usize,
        };
        (page, ctx)
    }
    /// Sends the hollows toward their places and moves them on. True while anything moves.
    pub fn move_pool(&mut self, dt: f32) -> bool {
        if self.settings || self.asking() {
            self.pool.set_goals(&[]);
            return self.pool.step(dt);
        }
        let (page, mut ctx) = self.layout();
        // the hollow the mouse rests on is the open one, and stays so
        if let Some((mx, my)) = self.hover {
            let mine = layout::stretching(page, &ctx);
            if let Some(i) = mine.into_iter().find(|&i| self.pool.at(i).is_some_and(|(r, _)| r.has(mx, my))) {
                self.picked[self.preset.index()] = i;
                ctx.open = i;
            }
        }
        self.pool.set_goals(&layout::hollows(page, &ctx));
        self.pool.step(dt)
    }
    /// Everything in its place, for pictures.
    pub fn settle_pool(&mut self) {
        for _ in 0..2 {
            self.move_pool(0.0);
            self.pool.settle();
        }
    }
    /// Takes the newest look at the AI tools. Returns true if anything changed.
    pub fn take_tools(&mut self, mut tools: Vec<Tool>) -> bool {
        // a look that began before a click does not know of it yet
        self.switched.retain(|(name, on, at)| at.elapsed().as_secs() < 8 && tools.iter().any(|t| &t.name == name && t.on != *on));
        for (name, on, _) in &self.switched {
            if let Some(tool) = tools.iter_mut().find(|t| &t.name == name) {
                tool.on = *on;
            }
        }
        let changed = tools != self.tools;
        self.tools = tools;
        changed
    }
    /// What the most important AI tool is doing.
    pub fn status(&self) -> Status {
        ai::lead(&self.tools).map_or(Status::Closed, |t| t.status)
    }
    /// Whether the permission request has the open island.
    pub fn asking(&self) -> bool {
        self.ask.is_some() && !self.settings
    }
    /// What the bar says about Claude, unless something more important has it.
    pub fn bar_words(&self) -> Option<(Rgb, &str)> {
        if self.focus_showing() || self.focus_done.is_some() || self.saver_announcing() {
            return None;
        }
        match &self.ask {
            Some(shown) => Some((YELLOW, if shown.lines.is_some() { "Claude asks: allow?" } else { "Claude asks you" })),
            None => self.doing.as_deref().map(|d| (ORANGE, d)),
        }
    }
    /// How wide the tucked bar wants to be.
    pub fn tucked_width(&self) -> f32 {
        if self.bar_words().is_some() { TUCKED_DOING } else if self.focus_showing() { TUCKED_FOCUS } else { TUCKED.0 }
    }
    /// Claude's funny word, only while Claude leads and is working.
    fn funny_word(&self) -> Option<&'static str> {
        ai::lead(&self.tools).filter(|t| t.is_claude() && t.status == Status::Working).map(|_| crate::words::now())
    }
    /// Whether Claude's plan usage is wanted.
    fn claude_on(&self) -> bool {
        self.tools.iter().any(|t| t.is_claude() && t.on)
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

const VOLUME_X: f32 = layout::VOLUME_X;
const VOLUME_W: f32 = layout::VOLUME_W;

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
/// slides and shrinks between the two, so the change has no jump in it. The clock is left to
/// Windows; at rest the bar shows the battery and how hard the laptop is working.
pub fn pill(c: &mut Canvas, state: &State, tuck: f32) {
    let mix = |full: f32, small: f32| full + (small - full) * tuck;
    let base = c.fade;
    let y = mix(PILL.1 / 2.0, TUCKED.1 / 2.0);
    // at rest the mark and what follows it sit centred together on the full bar
    let idle = state.alerts.showing().is_none() && state.focus_left().is_none() && state.focus_done.is_none() && !state.saver_announcing() && state.bar_words().is_none() && !state.now.has_media;
    let reserve = match (state.saver_showing(), state.restart_due()) { (true, true) => 50.0, (true, false) => 26.0, (false, true) => 20.0, _ => 0.0 };
    let group = if idle { ((PILL.0 - reserve - 30.0 - glance(c, state, 0.0, 0.0, 13.0, 26.0, true, false)) / 2.0).max(12.0) } else { 20.0 };
    ai_mark(c, state, mix(group + 12.0, 34.0), y, mix(1.0, 0.65));
    // what only the full bar has room for fades out early, what only the small one says fades in late
    let long = base * (1.0 - tuck * 2.5).max(0.0);
    let short = base * ((tuck - 0.5) * 2.0).max(0.0);
    let (dot, words) = (mix(DOT_X, 56.0), mix(WORDS_X, 64.0));
    if let Some(alert) = state.alerts.showing() {
        // an alert has the bar to itself until it is over
        c.fade = long;
        c.circle(DOT_X, y, 3.0, alert.tone, 0.95);
        tinted(c, alert.tone, |c| c.text_in(WORDS_X, y, 13.0, 600, 0.95, PILL.0 + ALERT_ROOM - WORDS_X - 14.0, &alert.text));
        c.fade = base;
        return;
    }
    let left = state.focus_left().map(|left| (left / 60.0).ceil() as u32);
    let now = &state.now;
    let saver = state.saver_showing();
    let due = state.restart_due();
    let badges = match (saver, due) { (true, true) => 40.0, (true, false) => 24.0, (false, true) => 16.0, _ => 0.0 };
    if let Some(minutes) = left {
        // a focus session outranks the music: how many minutes are left
        c.circle(dot, y, mix(3.0, 2.5), Preset::School.accent(), 0.95);
        c.fade = long;
        c.text(words, y, 13.0, 400, 0.85, 0, &format!("Focus {minutes}m left"));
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
        c.circle(DOT_X, y, 3.0, LIME, 0.95);
        tinted(c, LIME, |c| c.text(WORDS_X, y, 13.0, 600, 0.95, 0, "Saver on"));
    } else if let Some((tone, text)) = state.bar_words() {
        c.circle(dot, y, mix(3.0, 2.5), tone, 0.95);
        c.fade = long;
        c.text_in(words, y, 12.5, 400, 0.85, PILL.0 + state.room - WORDS_X - 14.0 - badges, text);
        c.fade = short;
        c.text_in(words, y, 11.0, 400, 0.85, TUCKED_DOING - 64.0 - 14.0 - if due { 10.0 } else { 0.0 }, text);
    } else if now.has_media {
        c.fade = long;
        if now.playing {
            c.circle(DOT_X, y, 3.0, state.preset.accent(), 0.95);
        } else {
            c.rect(DOT_X - 0.5, y - 6.0, 1.0, 12.0, 0.5, WHITE, 0.25);
        }
        let room = PILL.0 - WORDS_X - 16.0 - badges;
        let wide = c.width(13.0, 600, &now.title).min(room);
        c.text_in(WORDS_X, y, 13.0, 600, 0.9, room, &now.title);
        if room - wide > 60.0 {
            c.text_in(WORDS_X + wide + 10.0, y, 12.0, 400, 0.5, room - wide - 10.0, &now.artist);
        }
        c.fade = short;
        glance(c, state, 52.0, y, 11.5, 12.0, false, true);
    } else {
        c.fade = long;
        glance(c, state, group + 30.0, y, 13.0, 26.0, true, true);
        c.fade = short;
        glance(c, state, 52.0, y, 11.5, 12.0, false, true);
    }
    // battery saver: a lime leaf badge, at the right of the full bar and the left of the small one
    if saver {
        c.fade = long;
        saver_badge(c, state.room + PILL.0 - if due { 50.0 } else { 26.0 }, y, 8.0);
        c.fade = short;
        saver_badge(c, 14.0, y, 6.5);
    }
    c.fade = base;
    // a restart is due: a small yellow dot at the right end
    if due {
        let end = state.tucked_width() - if state.focus_showing() { 8.0 } else { 11.0 };
        c.circle(mix(PILL.0 - 22.0 + state.room, end), y, mix(3.0, 2.5), YELLOW, 0.95);
    }
}

/// Where the bar's dot and words start on the full bar.
const DOT_X: f32 = 64.0;
const WORDS_X: f32 = 78.0;

/// What the bar says at rest, after the Claude mark: Claude's 5-hour use, the next deadline and
/// the memory in use, each as plain text with room between. Returns how wide it all is;
/// `draw` false only measures.
fn glance(c: &mut Canvas, state: &State, x: f32, y: f32, size: f32, gap: f32, full: bool, draw: bool) -> f32 {
    let mut x = x;
    let start = x;
    let mut put = |c: &mut Canvas, x: &mut f32, label: &str, text: &str, tone: Option<Rgb>, room: f32| {
        if !label.is_empty() {
            if draw {
                c.text(*x, y, size - 1.5, 400, 0.5, 0, label);
            }
            *x += c.width(size - 1.5, 400, label) + 5.0;
        }
        let wide = c.width(size, 600, text).min(room);
        if draw {
            match tone {
                Some(tone) if !c.light => tinted(c, tone, |c| c.text_in(*x, y, size, 600, 1.0, room, text)),
                _ => c.text_in(*x, y, size, 600, 0.92, room, text),
            }
        }
        *x += wide + gap;
    };
    // Claude's 5-hour use, right beside its mark
    let usage = state.usage.reading;
    if let Some(used) = usage.and_then(|u| u.five_hours).filter(|_| state.claude_on() && usage.is_some_and(|u| u.minutes_old < 300)) {
        let tone = if used >= 0.9 { Some(RED) } else if used >= 0.75 { Some(YELLOW) } else { None };
        put(c, &mut x, "", &format!("{}%", (used * 100.0).round() as i32), tone, 60.0);
    }
    let mut crowded = false;
    // the next deadline
    if full {
        if let Some(due) = due_rows(&state.agenda).first() {
            let (now, offset) = (calendar::now(), calendar::offset());
            let course = due.course.split('-').next().unwrap_or(&due.course).trim();
            let words = format!("{} {}", course, calendar::when(due, now, offset));
            put(c, &mut x, "", &words, urgency(due, now), 160.0);
            crowded = state.saver_showing() || state.restart_due();
        }
    }
    if let Some(v) = state.stats.ram.filter(|_| !crowded) {
        put(c, &mut x, "RAM", &format!("{}%", (v * 100.0).round() as i32), if v >= 0.9 { Some(RED) } else { None }, 60.0);
    }
    (x - start - gap).max(0.0)
}
// ---- the open home ----

pub fn open(c: &mut Canvas, state: &State) {
    let base = c.fade;

    // header: time, date, and which page this is
    enter(c, state, base, 0);
    c.text(18.0, 25.0, 22.0, 600, 1.0, 0, &clock());
    // with the saver chip there too, the long date has no room
    c.text(90.0, 27.0, 12.0, 400, 0.6, 0, &if state.saver_showing() { short_date() } else { date() });
    let page = if state.settings { "Settings" } else if state.asking() { "Claude" } else { state.preset.name() };
    c.text(338.0, 27.0, 12.0, 400, 0.55, 2, page);
    if state.saver_showing() {
        // on every page: a solid lime chip
        c.rect(204.0, 17.0, 60.0, 20.0, 10.0, LIME, 1.0);
        leaf(c, 214.0, 27.0, 5.5, INK, LIME);
        tinted(c, INK, |c| c.text(223.0, 26.5, 11.0, 600, 1.0, 0, "Saver"));
    }
    theme_button(c, state);
    close_button(c, state);
    gear_button(c, state);

    if state.settings {
        enter(c, state, base, 1);
        settings(c, state);
        enter(c, state, base, 2);
        bottom_bar(c, state);
        c.fade = base;
        c.shift_y = 0.0;
        return;
    }
    if state.asking() {
        enter(c, state, base, 1);
        ask_card(c, state);
        enter(c, state, base, 2);
        bottom_bar(c, state);
        c.fade = base;
        c.shift_y = 0.0;
        return;
    }
    match state.preset {
        Preset::Balanced => {
            balanced(c, state, base);
        }
        Preset::School => {
            school(c, state, base);
        }
        Preset::Gaming => {
            gaming(c, state, base);
        }
        #[cfg(feature = "play")]
        Preset::Play => play(c, state, base),
        Preset::Create => create(c, state, base),
    }

    enter(c, state, base, 6);
    bottom_bar(c, state);
    c.fade = base;
    c.shift_y = 0.0;
}

/// Balanced: the record with the song, the verse, and three reeds that fill and stretch.
fn balanced(c: &mut Canvas, state: &State, base: f32) {
    enter(c, state, base, 1);
    music(c, state, Page::Balanced);
    enter(c, state, base, 2);
    bible_row(c, state, layout::VERSE);
    let items = [if state.claude_on() { claude_usage(state) } else { Ring::real("RAM", state.stats.ram) }, cpu(state), battery(state)];
    for (i, ring) in items.iter().enumerate() {
        enter(c, state, base, 3 + i);
        if let Some((r, _)) = state.pool.at(1 + i) {
            reed(c, state, r, ring, grow(state, 3 + i));
            if i == 2 {
                saver_switch(c, state, r);
            }
        }
    }
}

/// One reed: a tall hollow whose level fills from the bottom; open, it shows one more figure.
fn reed(c: &mut Canvas, state: &State, r: R, ring: &Ring, sweep: f32) {
    let tone = ring.tone.unwrap_or(state.preset.accent());
    c.hollow(r.x, r.y, r.w, r.h, 22.0);
    let part = (ring.part * sweep).clamp(0.0, 1.0);
    let value = match ring.count {
        Some(p) if sweep < 1.0 => format!("{}%", (p * sweep * 100.0).round() as i32),
        _ => ring.value.clone(),
    };
    let room = r.w - 24.0 - if r.w > 150.0 { 0.0 } else { 14.0 };
    let (value_wide, label_wide) = (c.width(19.0, 600, &value).min(room), c.width(11.0, 600, &ring.label).min(room));
    if part > 0.0 {
        // the level's line stops short of any words it would cross
        let edge = r.y + r.h * (1.0 - part);
        let from = if (r.y + 12.0..r.y + 40.0).contains(&edge) {
            r.x + 12.0 + value_wide + 8.0
        } else if (r.y + 42.0..r.y + 62.0).contains(&edge) {
            r.x + 12.0 + label_wide + 8.0
        } else {
            f32::MIN
        };
        c.level_from(r.x, r.y, r.w, r.h, 22.0, part, true, tone, if ring.sample { 0.6 } else { 1.0 }, from);
    }
    let base = c.fade;
    c.fade = base * ((r.w - 64.0) / 30.0).clamp(0.0, 1.0);
    c.text_in(r.x + 12.0, r.y + 26.0, 19.0, 600, if ring.sample { 0.55 } else { 1.0 }, room, &value);
    if ring.alert && !c.light {
        tinted(c, tone, |c| c.text_in(r.x + 12.0, r.y + 52.0, 11.0, 600, 1.0, room, &ring.label));
    } else if ring.alert {
        c.text_in(r.x + 12.0, r.y + 52.0, 11.0, 600, 1.0, room, &ring.label); // plain ink; the fill carries the colour
    } else {
        c.text_in(r.x + 12.0, r.y + 52.0, 11.0, 400, 0.6, room, &ring.label);
    }
    if r.w > 150.0 {
        c.fade = base * ((r.w - 150.0) / 40.0).clamp(0.0, 1.0);
        if let Some(extra) = &ring.extra {
            c.text(r.right() - 14.0, r.y + 52.0, 11.0, 400, 0.6, 2, extra);
        }
        let history = &state.stats.history;
        if ring.spark && history.len() >= 2 {
            let (left, right) = (r.x + 96.0, r.right() - 14.0);
            let (top, bottom) = (r.y + 14.0, r.y + 40.0);
            let step = (right - left) / (HISTORY - 1) as f32;
            let first = HISTORY - history.len();
            let point = |i: usize| (left + (first + i) as f32 * step, bottom - history[i].clamp(0.0, 1.0) * (bottom - top));
            for i in 0..history.len() - 1 {
                c.line(point(i), point(i + 1), 1.6, WHITE, 0.85);
            }
        }
    }
    c.fade = base;
}

fn bottom_bar(c: &mut Canvas, state: &State) {
    volume(c, state);
    let (words, tone, weight) = match state.status() {
        Status::Open => ("Open", WHITE, 400),
        Status::Working => (state.funny_word().unwrap_or("Working"), WHITE, 400),
        Status::Done => ("Done", GREEN, 600),
        Status::NeedsYou => ("Needs you", YELLOW, 600),
        Status::Closed => ("Closed", WHITE, 400),
    };
    let loud = if state.status() == Status::Closed { 0.4 } else { 0.9 };
    tinted(c, tone, |c| c.text(layout::WORDS_RIGHT, BUTTON_Y, 11.0, weight, loud, 2, words));
    ai_mark(c, state, layout::MASCOT_X, BUTTON_Y, 1.0);

    // the pages as one switch: a glass track, and a chip in the page's colour that slides across
    let (left, right) = (button_x(0) - 18.0, button_x(Preset::ALL.len() - 1) + 18.0);
    c.hollow(left, BUTTON_Y - 18.0, right - left, 36.0, 18.0);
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
    layout::switch_x(i, Preset::ALL.len())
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
        #[cfg(feature = "play")]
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

fn page_of(preset: Preset) -> Page {
    match preset {
        Preset::Balanced => Page::Balanced,
        Preset::Gaming => Page::Gaming,
        Preset::School => Page::School,
        Preset::Create => Page::Create,
        #[cfg(feature = "play")]
        Preset::Play => Page::Play,
    }
}

fn minutes(seconds: f64) -> String {
    let s = seconds as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// A click on the song's seek line: where in the song to go, if the app allows it.
fn seek_click(state: &mut State, x: f32, y: f32) -> Option<Command> {
    let (left, right, at) = layout::music(page_of(state.preset)).seek;
    if (y - at).abs() > 7.0 || x < left - 3.0 || x > right + 3.0 {
        return None;
    }
    let t = state.now.timeline.as_mut().filter(|t| t.can_seek)?;
    let part = ((x - left) / (right - left)).clamp(0.0, 1.0) as f64;
    let to = t.start + ((t.end - t.start) as f64 * part) as i64;
    (t.position, t.updated) = (to, crate::media::ticks_now()); // shown at once
    Some(Command::Seek(to))
}

/// The record: a round hollow holding the cover, with the song's progress as a ring around it.
fn record(c: &mut Canvas, state: &State, r: R) {
    let (cx, cy) = r.mid();
    let size = r.w.min(r.h);
    let accent = state.preset.accent();
    c.hollow(r.x, r.y, r.w, r.h, size / 2.0);
    let side = (size - 20.0).max(0.0);
    match &state.now.art {
        Some(picture) => c.picture(cx - side / 2.0, cy - side / 2.0, side, side / 2.0, picture),
        None => {
            c.circle(cx, cy, side / 2.0, accent, 0.16);
            let k = side / 60.0;
            c.circle(cx - 6.0 * k, cy + 11.0 * k, 7.0 * k, accent, 0.85);
            c.line((cx, cy + 11.0 * k), (cx, cy - 15.0 * k), 3.0 * k, accent, 0.85);
            c.line((cx, cy - 15.0 * k), (cx + 11.0 * k, cy - 9.0 * k), 3.0 * k, accent, 0.85);
        }
    }
    if let (true, Some(t)) = (state.now.has_media, &state.now.timeline) {
        let at = t.seconds(crate::media::ticks_now(), state.now.playing);
        let part = (at / t.length()).clamp(0.0, 1.0) as f32;
        c.ring(cx, cy, size / 2.0 - 4.0, 3.5, part, accent, 0.95);
    }
}

/// The song: on Balanced the record with title, buttons and seek line beside it; on the other
/// pages one line along the bottom (and nothing at all while nothing plays).
fn music(c: &mut Canvas, state: &State, page: Page) {
    let m = layout::music(page);
    let (now, accent) = (&state.now, state.preset.accent());
    let big = page == Page::Balanced;
    if big {
        if let Some((r, _)) = state.pool.at(0) {
            let base = c.fade;
            c.fade = base * ((r.w.min(r.h) - 14.0) / 30.0).clamp(0.0, 1.0);
            record(c, state, r);
            c.fade = base;
        }
    } else if !now.has_media {
        return;
    } else if let Some(a) = m.art {
        match &now.art {
            Some(picture) => c.picture(a.x, a.y, a.w, 9.0, picture),
            None => {
                c.rect(a.x, a.y, a.w, a.h, 9.0, accent, 0.16);
                let (cx, cy, k) = (a.x + a.w / 2.0, a.y + a.h / 2.0, a.w / 60.0);
                c.circle(cx - 6.0 * k, cy + 11.0 * k, 7.0 * k, accent, 0.85);
                c.line((cx, cy + 11.0 * k), (cx, cy - 15.0 * k), 3.0 * k, accent, 0.85);
                c.line((cx, cy - 15.0 * k), (cx + 11.0 * k, cy - 9.0 * k), 3.0 * k, accent, 0.85);
            }
        }
    }
    let (title, artist) = if big { (15.0, 11.5) } else { (12.5, 11.0) };
    if now.has_media {
        c.text_in(m.text_x, m.title_y, title, 600, 1.0, m.room, &now.title);
        c.text_in(m.text_x, m.artist_y, artist, 400, 0.55, m.room, &now.artist);
        if let Some(t) = &now.timeline {
            let (left, right, y) = m.seek;
            let at = t.seconds(crate::media::ticks_now(), now.playing);
            let part = (at / t.length()).clamp(0.0, 1.0) as f32;
            let hover = if t.can_seek { lit(state, left - 3.0, y - 7.0, right - left + 6.0, 14.0) } else { 0.0 };
            let thick = if big { 3.0 } else { 2.0 } + hover;
            c.rect(left, y - thick / 2.0, right - left, thick, thick / 2.0, WHITE, 0.15);
            let filled = ((right - left) * part).max(thick);
            c.rect(left, y - thick / 2.0, filled, thick, thick / 2.0, accent, 0.95);
            if hover > 0.0 {
                c.circle(left + filled, y, 4.5, WHITE, 1.0);
            }
            if m.times {
                c.text(left, y + 13.0, 11.0, 400, 0.5, 0, &minutes(at));
                c.text(right, y + 13.0, 11.0, 400, 0.5, 2, &minutes(t.length()));
            }
        }
    } else {
        c.text(m.text_x, m.title_y, 15.0, 600, 0.8, 0, "Nothing playing");
        c.text(m.text_x, m.artist_y, 11.5, 400, 0.5, 0, "Start music anywhere");
    }
    if big && now.has_media {
        // equalizer: moves with the real loudness, in the page's colour
        for i in 0..9 {
            let wave = (state.beat * 5.0 + i as f32 * 1.7).sin() * 0.5 + 0.5;
            let moving = if now.playing { state.level.sqrt() * (0.35 + 0.65 * wave) } else { 0.0 };
            let bar = (0.15 + 0.85 * moving) * 28.0;
            let (tone, alpha) = if now.playing { (accent, 0.9) } else { (WHITE, 0.22) };
            c.rect(372.0 + i as f32 * 6.0, m.play.1 - bar / 2.0, 3.0, bar, 1.5, tone, alpha);
        }
    }
    // previous, play or pause (the one solid button), next
    let strength = if now.has_media { 1.0 } else { 0.35 };
    let near = |(bx, by, r): (f32, f32, f32)| lit(state, bx - r - 2.0, by - r - 2.0, 2.0 * r + 4.0, 2.0 * r + 4.0);
    let ((px, py, pr), (qx, qy, qr), (nx, ny, nr)) = (m.previous, m.play, m.next);
    let k = pr / 13.0;
    c.circle(px, py, pr, WHITE, 0.12 * near(m.previous) * strength);
    c.circle(nx, ny, nr, WHITE, 0.12 * near(m.next) * strength);
    c.triangle([(px - 3.0 * k, py), (px + 5.0 * k, py - 6.0 * k), (px + 5.0 * k, py + 6.0 * k)], WHITE, 0.8 * strength);
    c.rect(px - 6.0 * k, py - 6.0 * k, 2.5 * k, 12.0 * k, 1.0, WHITE, 0.8 * strength);
    let (j, grow_play) = (qr / 15.0, 1.0 + near(m.play) * 0.1);
    c.circle(qx, qy, qr * grow_play, WHITE, 0.95 * strength);
    if now.playing {
        c.rect(qx - 5.5 * j, qy - 6.0 * j, 4.0 * j, 12.0 * j, 1.0, INK, 1.0);
        c.rect(qx + 1.5 * j, qy - 6.0 * j, 4.0 * j, 12.0 * j, 1.0, INK, 1.0);
    } else {
        c.triangle([(qx - 4.0 * j, qy - 7.0 * j), (qx + 7.0 * j, qy), (qx - 4.0 * j, qy + 7.0 * j)], INK, 1.0);
    }
    c.triangle([(nx + 3.0 * k, ny), (nx - 5.0 * k, ny - 6.0 * k), (nx - 5.0 * k, ny + 6.0 * k)], WHITE, 0.8 * strength);
    c.rect(nx + 3.5 * k, ny - 6.0 * k, 2.5 * k, 12.0 * k, 1.0, WHITE, 0.8 * strength);
}

/// The song's buttons, and on Balanced the record itself (it plays and pauses).
fn music_click(state: &State, x: f32, y: f32) -> Option<Command> {
    if !state.now.has_media {
        return None;
    }
    let page = page_of(state.preset);
    let m = layout::music(page);
    let near = |(bx, by, r): (f32, f32, f32), extra: f32| (x - bx).hypot(y - by) <= r + extra;
    if near(m.play, 4.0) {
        return Some(Command::Toggle);
    }
    if near(m.previous, 4.0) {
        return Some(Command::Previous);
    }
    if near(m.next, 4.0) {
        return Some(Command::Next);
    }
    if page == Page::Balanced {
        if let Some((r, _)) = state.pool.at(0) {
            let (cx, cy) = r.mid();
            if (x - cx).hypot(y - cy) <= r.w.min(r.h) / 2.0 - 8.0 {
                return Some(Command::Toggle);
            }
        }
    }
    None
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
        c.text(VOLUME_X + VOLUME_W + 10.0, y, 11.0, 400, 0.5, 0, &label);
    } else {
        c.text(VOLUME_X + VOLUME_W + 10.0, y, 11.0, 400, 0.6, 0, &label);
    }
}

/// Where the Bible card sits on this page, if it has one: (left, top, width, height).
fn bible_place(preset: Preset) -> Option<(f32, f32, f32, f32)> {
    match preset {
        Preset::Balanced => Some((layout::VERSE.x, layout::VERSE.y, layout::VERSE.w, layout::VERSE.h)),
        Preset::School => Some((layout::VERSE_SCHOOL.x, layout::VERSE_SCHOOL.y, layout::VERSE_SCHOOL.w, layout::VERSE_SCHOOL.h)),
        _ => None,
    }
}

/// Balanced's verse: a bare row straight on the sheet, with a faint fill under the pointer.
fn bible_row(c: &mut Canvas, state: &State, r: R) {
    let hover = lit(state, r.x, r.y, r.w, r.h);
    c.rect(r.x, r.y, r.w, r.h, 12.0, WHITE, 0.07 * hover);
    let mid = r.y + r.h / 2.0;
    let s = 26.0;
    let k = s / 44.0;
    let left = r.x + 8.0;
    c.rect(left, mid - s / 2.0, s, s, 7.0, YELLOW, 0.16);
    c.rect(left + 6.0 * k, mid - 11.0 * k, 15.0 * k, 22.0 * k, 3.0 * k, YELLOW, 0.95);
    c.rect(left + 23.0 * k, mid - 11.0 * k, 15.0 * k, 22.0 * k, 3.0 * k, YELLOW, 0.75);
    let tx = left + s + 12.0;
    let room = r.right() - 30.0 - tx;
    c.text_in(tx, mid - 7.0, 13.5, 600, 1.0, room, "Life Bible");
    c.text_in(tx, mid + 8.0, 11.0, 400, 0.55, room, if r.w > 300.0 { "Continue your study plan" } else { "Study plan" });
    let ax = r.right() - 16.0 + hover * 3.0;
    c.line((ax - 2.0, mid - 5.5), (ax + 3.5, mid), 2.0, WHITE, 0.7 + 0.25 * hover);
    c.line((ax + 3.5, mid), (ax - 2.0, mid + 5.5), 2.0, WHITE, 0.7 + 0.25 * hover);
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

const FOCUS_FOR: Duration = Duration::from_secs(25 * 60);
const FOCUS_DONE_FOR: Duration = Duration::from_secs(10 * 60);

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

/// Without a feed link yet, the first hollow invites setting one up.
fn needs_setup(agenda: &Agenda, rows: &[&Due]) -> bool {
    !agenda.linked || (agenda.problem.is_some() && rows.is_empty())
}

/// School: the due rows carved into the sheet (each fills as its deadline comes near), the
/// timer, the verse, and the music.
fn school(c: &mut Canvas, state: &State, base: f32) {
    let rows = due_rows(&state.agenda);
    let n = rows.len().clamp(1, 4);
    let setup = needs_setup(&state.agenda, &rows);
    for i in 0..n {
        enter(c, state, base, 1 + i);
        let Some((r, round)) = state.pool.at(i) else { continue };
        match rows.get(i) {
            Some(due) if !setup => due_row(c, state, r, round, due, grow(state, 1 + i)),
            _ => due_empty(c, state, r, round, setup),
        }
    }
    enter(c, state, base, 5);
    if let Some((r, round)) = state.pool.at(n) {
        focus(c, state, r, round);
    }
    bible_row(c, state, layout::VERSE_SCHOOL);
    music(c, state, Page::School);
}

/// One due row. Closed it is a single line; open it has room for the course on its own line.
fn due_row(c: &mut Canvas, state: &State, r: R, round: f32, due: &Due, sweep: f32) {
    let (now, offset) = (calendar::now(), calendar::offset());
    let tone = urgency(due, now);
    let colour = tone.unwrap_or(state.preset.accent());
    c.hollow(r.x, r.y, r.w, r.h, round);
    // the fill grows as the deadline comes near: empty a week out, full when it is due
    let near = 1.0 - (due.when - now).max(0) as f32 / (7.0 * 86400.0);
    c.level_from(r.x, r.y, r.w, r.h, round, near.clamp(0.04, 1.0) * sweep, false, colour, 1.0, r.bottom() - 7.0);
    if due.url.starts_with("https://") {
        c.rect(r.x, r.y, r.w, r.h, round, WHITE, 0.06 * lit(state, r.x, r.y, r.w, r.h));
    }
    let label = calendar::when(due, now, offset);
    let open = ((r.h - 30.0) / 24.0).clamp(0.0, 1.0);
    let keep = c.fade;
    let when_wide = c.width(10.5, 600, &label);
    let draw_when = |c: &mut Canvas, y: f32| match tone {
        Some(t) if !c.light => tinted(c, t, |c| c.text(r.right() - 14.0, y, 10.5, 600, 0.95, 2, &label)),
        Some(_) => c.text(r.right() - 14.0, y, 10.5, 600, 1.0, 2, &label),
        None => c.text(r.right() - 14.0, y, 10.5, 400, 0.6, 2, &label),
    };
    if open < 1.0 {
        c.fade = keep * (1.0 - open);
        let mid = r.y + 14.0;
        c.text_in(r.x + 14.0, mid, 10.5, 600, 0.55, 82.0, &due.course);
        c.text_in(r.x + 106.0, mid, 11.5, 400, 0.92, r.w - 106.0 - 14.0 - when_wide - 12.0, &due.title);
        draw_when(c, mid);
    }
    if open > 0.0 {
        c.fade = keep * open;
        c.text_in(r.x + 14.0, r.y + 19.0, 13.5, 600, 1.0, r.w - 28.0 - when_wide - 12.0, &due.title);
        draw_when(c, r.y + 19.0);
        c.text_in(r.x + 14.0, r.y + 41.0, 11.0, 400, 0.6, r.w - 28.0, &due.course);
    }
    c.fade = keep;
}

/// The first hollow when there is nothing to list: an invitation to link Canvas, or a clear sky.
fn due_empty(c: &mut Canvas, state: &State, r: R, round: f32, setup: bool) {
    let agenda = &state.agenda;
    c.hollow(r.x, r.y, r.w, r.h, round);
    let mid = r.y + r.h / 2.0;
    if setup {
        c.rect(r.x, r.y, r.w, r.h, round, WHITE, 0.06 * lit(state, r.x, r.y, r.w, r.h));
        calendar_glyph(c, r.x + 36.0, mid, state.preset.accent());
        let (title, words) = match &agenda.problem {
            Some(problem) if agenda.linked => (problem.as_str(), "Click to check the link in the Canvas file"),
            _ => ("Add your Canvas calendar", "Click, paste your Calendar Feed link, then save"),
        };
        c.text_in(r.x + 72.0, mid - 9.0, 14.0, 600, 1.0, 300.0, title);
        c.text_in(r.x + 72.0, mid + 10.0, 11.0, 400, 0.55, 300.0, words);
        let hover = lit(state, r.x, r.y, r.w, r.h);
        arrow(c, r.right() - 28.0 + hover * 3.0, mid, hover);
    } else {
        let words = if agenda.read { "Nothing due soon, you\u{2019}re clear" } else { "Reading Canvas" };
        c.text(r.x + r.w / 2.0, mid, 12.0, 400, 0.55, 1, words);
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

/// A 25-minute focus timer: click to start, click again to stop. Its level drains as time goes.
fn focus(c: &mut Canvas, state: &State, r: R, round: f32) {
    let accent = state.preset.accent();
    let hover = lit(state, r.x, r.y, r.w, r.h);
    c.hollow(r.x, r.y, r.w, r.h, round);
    let (cx, cy) = (r.x + 20.0, r.y + r.h / 2.0);
    let left = state.focus_left();
    let tx = r.x + 38.0;
    let room = r.right() - 10.0 - tx;
    match (left, state.focus_done) {
        (Some(s), _) => {
            c.level_from(r.x, r.y, r.w, r.h, round, s / FOCUS_FOR.as_secs_f32(), false, accent, 1.0, r.bottom() - 7.0);
            c.rect(cx - 4.0, cy - 4.0, 8.0, 8.0, 1.5, WHITE, 0.85 + 0.15 * hover);
            let s = s.ceil() as u32;
            let time = format!("{}:{:02}", s / 60, s % 60);
            c.text(tx, cy, 13.0, 600, 1.0, 0, &time);
            let after = tx + c.width(13.0, 600, &time) + 8.0;
            c.text_in(after, cy, 11.0, 400, 0.6, r.right() - 10.0 - after, "Click to stop");
        }
        (None, Some(_)) => {
            c.level_from(r.x, r.y, r.w, r.h, round, 1.0, false, GREEN, 1.0, r.bottom() - 7.0);
            c.line((cx - 5.0, cy), (cx - 1.5, cy + 3.5), 2.2, WHITE, 1.0);
            c.line((cx - 1.5, cy + 3.5), (cx + 5.0, cy - 3.5), 2.2, WHITE, 1.0);
            c.text(tx, cy, 13.0, 600, 1.0, 0, "Done");
            let after = tx + c.width(13.0, 600, "Done") + 8.0;
            c.text_in(after, cy, 11.0, 400, 0.6, r.right() - 10.0 - after, "Click for another");
        }
        _ => {
            let k = 1.0 + hover * 0.15;
            c.triangle([(cx - 3.5 * k, cy - 6.0 * k), (cx + 6.0 * k, cy), (cx - 3.5 * k, cy + 6.0 * k)], WHITE, 0.6 + 0.35 * hover);
            c.text_in(tx, cy, 12.5, 600, 0.9, room, "Focus for 25 minutes");
        }
    }
}

/// The School page: a due row opens in the browser; the invite opens the link file; the timer
/// starts or stops. Each is found where its hollow is drawn right now.
fn school_click(state: &mut State, x: f32, y: f32) -> Option<Command> {
    let (urls, setup) = {
        let rows = due_rows(&state.agenda);
        (rows.iter().map(|d| d.url.clone()).collect::<Vec<_>>(), needs_setup(&state.agenda, &rows))
    };
    let n = urls.len().clamp(1, 4);
    for i in 0..n {
        if state.pool.at(i).is_some_and(|(r, _)| r.has(x, y)) {
            if setup {
                calendar::set_up();
                return Some(Command::Wake);
            }
            let url = urls.get(i)?;
            if url.starts_with("https://") {
                github::open(url);
                return Some(Command::Wake);
            }
            return None;
        }
    }
    if state.pool.at(n).is_some_and(|(r, _)| r.has(x, y)) {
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
    extra: Option<String>, // a second figure shown when the reed is open
    spark: bool,           // the open reed draws the last minute
    sample: bool,       // made-up numbers: grey, and marked so
    alert: bool,        // running low or close to a limit: thicker, coloured words
}

impl Ring {
    fn real(label: &'static str, part: Option<f32>) -> Ring {
        let value = part.map_or("\u{2013}".into(), |p| format!("{}%", (p * 100.0).round() as i32));
        Ring { label: label.into(), part: part.unwrap_or(0.0), inner: None, value, count: part, tone: None, extra: None, spark: false, sample: false, alert: false }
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
        0..=29 => "5-hour limit".into(),
        30..=119 => format!("{age} min old"),
        _ => format!("{} h old", age / 60),
    };
    let value = if five.is_some() || week.is_none() { percent(five) } else { format!("wk {}", percent(week)) };
    let tone = if highest >= 0.9 { RED } else if highest >= 0.75 { YELLOW } else { ORANGE };
    Ring { label, part: five.unwrap_or(0.0), inner: Some(week.unwrap_or(0.0)), value, count: five, tone: Some(tone), extra: Some(format!("Week {}", percent(week))), spark: false, sample: false, alert: highest >= 0.75 }
}

fn cpu(state: &State) -> Ring {
    let mut ring = Ring::real("CPU", state.stats.cpu);
    ring.spark = true;
    ring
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
    if let Some((r, _)) = state.pool.at(3).filter(|_| state.preset == Preset::Balanced) {
        if lit(state, r.x, r.y, r.w, r.h) > 0.0 {
            ring.label = if state.show_saver { "Hide saver" } else { "Show saver" }.into();
        }
    }
    ring
}

// ---- battery saver ----

/// How long the bar says "Saver on" in words before only the badge stays.
const SAVER_ANNOUNCED_FOR: Duration = Duration::from_secs(6);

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
fn saver_switch(c: &mut Canvas, state: &State, r: R) {
    let (x, y, w, h) = (r.x, r.y, r.w, r.h);
    let hover = lit(state, x, y, w, h);
    c.outline(x, y, w, h, 22.0, WHITE, 0.25 * hover);
    let (lx, ly) = (x + w - 16.0, y + 16.0);
    if state.saver_showing() {
        c.outline(x, y, w, h, 22.0, LIME, 0.8);
        saver_badge(c, lx, ly, 8.0);
    } else if state.show_saver {
        leaf(c, lx, ly, 5.0, LIME, INK);
    } else {
        leaf(c, lx, ly, 5.0, GREY, INK);
        c.line((lx - 6.0, ly - 6.0), (lx + 6.0, ly + 6.0), 1.6, WHITE, 0.9);
    }
}

fn saver_click(state: &mut State, x: f32, y: f32) -> bool {
    let hit = state.preset == Preset::Balanced && state.pool.at(3).is_some_and(|(r, _)| r.has(x, y));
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
/// Gaming: three tall reeds (processor, graphics, memory), and above them the restart reminder
/// when the laptop has been on too long. The reeds shrink to make room for it.
fn gaming(c: &mut Canvas, state: &State, base: f32) {
    let uptime_note = uptime(state.stats.uptime);
    let late = state.stats.uptime >= state.restart_after;
    let gpu_note = omen(state);
    let items = [cpu(state), Ring::real("GPU", state.game.now.gpu), Ring::real("RAM", state.stats.ram)];
    let notes = [Some((format!("Up {uptime_note}"), late)), None, None];
    for (i, ring) in items.iter().enumerate() {
        enter(c, state, base, 1 + i);
        if let Some((r, _)) = state.pool.at(i) {
            let open_note = if i == 1 { Some(gpu_note.as_str()) } else { None };
            tall_reed(c, state, r, ring, grow(state, 1 + i), notes[i].as_ref(), open_note);
        }
    }
    if state.restart_due() {
        enter(c, state, base, 4);
        if let Some((r, _)) = state.pool.at(3) {
            restart_box(c, state, r, grow(state, 4));
        }
    }
    enter(c, state, base, 5);
    music(c, state, Page::Gaming);
}

/// A tall reed: the label, a big number, a note under it, and the level rising from the bottom.
/// Short (while the restart reminder is up) it keeps only the number and the label. Open, the
/// processor draws the last minute and the graphics reed says what Omen last noted.
fn tall_reed(c: &mut Canvas, state: &State, r: R, ring: &Ring, sweep: f32, note: Option<&(String, bool)>, open_note: Option<&str>) {
    let tone = ring.tone.unwrap_or(state.preset.accent());
    let short = r.h < 130.0;
    c.hollow(r.x, r.y, r.w, r.h, 22.0);
    let part = (ring.part * sweep).clamp(0.0, 1.0);
    let value = match ring.count {
        Some(p) if sweep < 1.0 => format!("{}%", (p * sweep * 100.0).round() as i32),
        _ => ring.value.clone(),
    };
    let room = r.w - 24.0;
    let (value_size, value_y, label_y, note_y) = if short { (19.0, r.y + 22.0, r.y + 42.0, r.y + 42.0) } else { (26.0, r.y + 48.0, r.y + 22.0, r.y + 76.0) };
    if part > 0.0 {
        // the level's line stops short of any words it would cross
        let edge = r.y + r.h * (1.0 - part);
        let wide = |c: &Canvas, size: f32, weight: i32, text: &str| r.x + 12.0 + c.width(size, weight, text).min(room) + 8.0;
        let from = if (value_y - 16.0..value_y + 14.0).contains(&edge) {
            wide(c, value_size, 600, &value)
        } else if (label_y - 9.0..label_y + 9.0).contains(&edge) {
            wide(c, 11.0, 600, &ring.label)
        } else if !short && note.is_some() && (note_y - 9.0..note_y + 9.0).contains(&edge) {
            wide(c, 11.0, 600, note.map_or("", |n| n.0.as_str()))
        } else {
            f32::MIN
        };
        c.level_from(r.x, r.y, r.w, r.h, 22.0, part, true, tone, if ring.sample { 0.6 } else { 1.0 }, from);
    }
    let open = r.w > 150.0;
    let sample = if ring.sample { 0.55 } else { 1.0 };
    c.text_in(r.x + 12.0, value_y, value_size, 600, sample, room, &value);
    if ring.alert && !c.light {
        tinted(c, tone, |c| c.text_in(r.x + 12.0, label_y, 11.0, 600, 1.0, room, &ring.label));
    } else {
        c.text_in(r.x + 12.0, label_y, 11.0, if ring.alert { 600 } else { 400 }, if ring.alert { 1.0 } else { 0.6 }, room, &ring.label);
    }
    if let Some((text, late)) = note {
        if short {
            // beside the label, on the right, once there is room
            if open {
                let (rx, ry) = (r.right() - 14.0, note_y);
                if *late && !c.light {
                    tinted(c, YELLOW, |c| c.text(rx, ry, 11.0, 600, 1.0, 2, text));
                } else {
                    c.text(rx, ry, 11.0, if *late { 600 } else { 400 }, if *late { 1.0 } else { 0.6 }, 2, text);
                }
            }
        } else if *late && !c.light {
            tinted(c, YELLOW, |c| c.text_in(r.x + 12.0, note_y, 11.0, 600, 1.0, room, text));
        } else {
            c.text_in(r.x + 12.0, note_y, 11.0, if *late { 600 } else { 400 }, if *late { 1.0 } else { 0.6 }, room, text);
        }
    }
    if !open || short {
        return;
    }
    let keep = c.fade;
    c.fade = keep * ((r.w - 150.0) / 40.0).clamp(0.0, 1.0);
    if let Some(text) = open_note {
        c.text_in(r.x + 12.0, note_y, 11.0, 400, 0.6, room, text);
    }
    if ring.spark {
        // the last minute, newest at the right, drawn in from the left
        let history = &state.stats.history;
        let (left, right, top, bottom) = (r.x + 14.0, r.right() - 14.0, r.y + 98.0, r.bottom() - 16.0);
        c.rect(left, bottom - 0.5, right - left, 1.0, 0.5, WHITE, 0.12);
        c.rect(left, (top + bottom) / 2.0 - 0.5, right - left, 1.0, 0.5, WHITE, 0.06);
        if history.len() < 6 {
            c.text((left + right) / 2.0, (top + bottom) / 2.0, 11.0, 400, 0.5, 1, "Measuring");
        } else {
            let step = (right - left) / (HISTORY - 1) as f32;
            let first = HISTORY - history.len();
            let reach = left + (right - left) * sweep;
            let point = |i: usize| (left + (first + i) as f32 * step, bottom - history[i].clamp(0.0, 1.0) * (bottom - top));
            for i in 0..history.len() - 1 {
                let (a, b) = (point(i), point(i + 1));
                if b.0 > reach {
                    break;
                }
                c.line(a, b, 1.8, WHITE, 0.9);
            }
        }
    }
    c.fade = keep;
}

/// The mode HP last noted, and how long ago, since it is not asked live.
fn omen(state: &State) -> String {
    let reading = state.game.now;
    let Some((name, minutes)) = reading.mode else {
        return if reading.looked { "Omen: no mode known".into() } else { "Omen: looking".into() };
    };
    let age = match minutes {
        0..=1 => "just now".into(),
        2..=59 => format!("{minutes}m ago"),
        60..=1439 => format!("{}h ago", minutes / 60),
        _ => format!("{}d ago", minutes / 1440),
    };
    format!("Omen: {name}, {age}")
}

// ---- restarting before a game ----

/// How long "Later" puts the reminder off.
const SNOOZE_FOR: Duration = Duration::from_secs(4 * 3600);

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

/// Where "Later" sits in the restart hollow.
fn later_pill(r: R) -> R {
    R::new(r.right() - 16.0 - 58.0, r.y + 10.0, 58.0, 26.0)
}

/// The restart reminder: a hollow with a cell for every hour the laptop has been on, 24 to a row,
/// white up to the limit and yellow past it. Past three days it shows the latest three rows.
fn restart_box(c: &mut Canvas, state: &State, r: R, sweep: f32) {
    c.hollow(r.x, r.y, r.w, r.h, 22.0);
    let hours = (state.stats.uptime / 60) as usize;
    let limit = (state.restart_after / 60) as usize;
    let past = hours.saturating_sub(limit);
    let title = if past > 0 { "Time to restart" } else { "Restart before you game" };
    if c.light {
        c.text(r.x + 16.0, r.y + 22.0, 13.0, 600, 1.0, 0, title); // plain ink; the yellow cells carry the colour
    } else {
        tinted(c, YELLOW, |c| c.text(r.x + 16.0, r.y + 22.0, 13.0, 600, 1.0, 0, title));
    }
    let line = if past > 0 {
        format!("On for {}, {} past your reminder", uptime(state.stats.uptime), if past == 1 { "1 hour".to_string() } else { format!("{past} hours") })
    } else {
        format!("On for {} since the last restart", uptime(state.stats.uptime))
    };
    c.text(r.x + 16.0, r.y + 42.0, 11.0, 400, 0.65, 0, &line);
    let pill = later_pill(r);
    c.rect(pill.x, pill.y, pill.w, pill.h, pill.h / 2.0, WHITE, 0.12 + 0.12 * lit(state, pill.x, pill.y, pill.w, pill.h));
    c.text(pill.x + pill.w / 2.0, pill.y + pill.h / 2.0, 11.0, 600, 0.9, 1, "Later");
    // the cells
    let shown = hours.min(layout::CELLS_PER_ROW * 3);
    let first = hours - shown;
    let fill = (shown as f32 * sweep).ceil() as usize;
    for k in 0..fill {
        let (row, col) = (k / layout::CELLS_PER_ROW, k % layout::CELLS_PER_ROW);
        let (x, y) = (r.x + 16.0 + col as f32 * 16.0, r.y + 56.0 + row as f32 * 16.0);
        if first + k >= limit {
            c.rect(x, y, 12.0, 12.0, 3.0, YELLOW, 0.95);
        } else {
            c.rect(x, y, 12.0, 12.0, 3.0, WHITE, 0.5);
        }
    }
}

/// "Later" puts the reminder off for a while.
fn restart_click(state: &mut State, x: f32, y: f32) -> bool {
    let hit = state.preset == Preset::Gaming
        && state.restart_due()
        && state.pool.at(3).is_some_and(|(r, _)| later_pill(r).has(x, y));
    if hit {
        state.snoozed = Some(Instant::now());
    }
    hit
}

// The personal page, only in builds made with "--features play".
#[cfg(feature = "play")]
mod play_page;
#[cfg(feature = "play")]
use play_page::{play, play_click};

// ---- the Create page: GitHub and Claude ----

/// What each count opens on GitHub.
const STAT_PAGES: [&str; 3] = ["https://github.com/pulls", "https://github.com/pulls/review-requested", "https://github.com/issues/assigned"];

/// Create: three counts straight on the sheet, the GitHub rows carved in (each stretches to show
/// its detail), the recent repositories, the Claude reed, and the music.
fn create(c: &mut Canvas, state: &State, base: f32) {
    let feed = &state.github;
    let accent = state.preset.accent();
    let n = feed.items.len().clamp(1, 4);

    // open pull requests, reviews waiting on you, issues assigned to you
    let stats = [(feed.prs, "open PRs", accent), (feed.reviews, "to review", YELLOW), (feed.issues, "assigned", GREEN)];
    for (i, (count, label, tone)) in stats.into_iter().enumerate() {
        enter(c, state, base, 1);
        let r = layout::count(i);
        let hover = lit(state, r.x, r.y, r.w, r.h);
        let shown = if feed.read { format!("{}", (count as f32 * grow(state, 1)).round() as u32) } else { "\u{2013}".into() };
        let cy = r.y + r.h / 2.0;
        let wide = c.width(20.0, 600, &shown);
        if count > 0 {
            tinted(c, tone, |c| c.text(r.x + 4.0, cy, 20.0, 600, 1.0, 0, &shown));
        } else {
            c.text(r.x + 4.0, cy, 20.0, 600, 0.55, 0, &shown);
        }
        c.text_in(r.x + 4.0 + wide + 8.0, cy, 11.0, 400, 0.6 + 0.3 * hover, r.w - wide - 12.0, label);
    }

    // what moved most recently: your open issues and pull requests
    for i in 0..n {
        enter(c, state, base, 2 + i.min(2));
        let Some((r, round)) = state.pool.at(i) else { continue };
        match feed.items.get(i) {
            Some(item) => github_row(c, state, r, round, item),
            None => {
                c.hollow(r.x, r.y, r.w, r.h, round);
                let words = match (&feed.problem, feed.read) {
                    (Some(problem), _) => problem.as_str(),
                    (None, false) => "Asking GitHub\u{2026}",
                    (None, true) => "Nothing open that involves you",
                };
                c.text_in(r.x + 14.0, r.y + r.h / 2.0, 12.0, 400, 0.55, r.w - 28.0, words);
            }
        }
    }

    // the repositories you pushed to last, straight on the sheet
    enter(c, state, base, 5);
    for (i, repo) in feed.repos.iter().take(2).enumerate() {
        let r = layout::repo(i);
        let hover = lit(state, r.x, r.y, r.w, r.h);
        let mid = r.y + r.h / 2.0;
        c.rect(r.x + 2.0, mid - 3.5, 7.0, 7.0, 2.0, accent, 0.9);
        c.text_in(r.x + 16.0, mid, 11.5, 600, 0.75 + 0.25 * hover, 130.0, &repo.name);
        c.text(r.right() - 4.0, mid, 11.0, 400, 0.55, 2, &github::ago(repo.pushed));
    }

    enter(c, state, base, 6);
    if let Some((r, round)) = state.pool.at(n) {
        claude_reed(c, state, r, round, grow(state, 6));
    }
    music(c, state, Page::Create);
}

/// One GitHub row. Closed it is a single line; open it has room for the title on a line of its own.
fn github_row(c: &mut Canvas, state: &State, r: R, round: f32, item: &github::Item) {
    c.hollow(r.x, r.y, r.w, r.h, round);
    c.rect(r.x, r.y, r.w, r.h, round, WHITE, 0.06 * lit(state, r.x, r.y, r.w, r.h));
    let open = ((r.h - 28.0) / 12.0).clamp(0.0, 1.0);
    let keep = c.fade;
    let ago = github::ago(item.updated);
    let ago_wide = c.width(10.5, 400, &ago);
    let check = match item.check { Check::Passing => Some((GREEN, "Checks passing")), Check::Failing => Some((RED, "Checks failing")), Check::Running => Some((YELLOW, "Checks running")), Check::None => None };
    let name = format!("{} #{}", item.repo, item.number);
    if open < 1.0 {
        c.fade = keep * (1.0 - open);
        let mid = r.y + 12.0;
        kind_mark(c, item, r.x + 18.0, mid);
        c.text_in(r.x + 32.0, mid, 10.5, 600, 0.55, 96.0, &name);
        let tx = r.x + 134.0;
        let tail = if check.is_some() { 24.0 } else { 8.0 };
        c.text_in(tx, mid, 11.5, 400, 0.92, r.right() - 14.0 - ago_wide - tail - tx, &item.title);
        if let Some((tone, _)) = check {
            c.circle(r.right() - 14.0 - ago_wide - 12.0, mid, 3.0, tone, 1.0);
        }
        c.text(r.right() - 14.0, mid, 10.5, 400, 0.5, 2, &ago);
    }
    if open > 0.0 {
        c.fade = keep * open;
        kind_mark(c, item, r.x + 18.0, r.y + 16.0);
        c.text_in(r.x + 32.0, r.y + 16.0, 13.0, 600, 1.0, r.w - 32.0 - 14.0 - ago_wide - 12.0, &item.title);
        c.text(r.right() - 14.0, r.y + 16.0, 10.5, 400, 0.5, 2, &ago);
        let mut x = r.x + 32.0;
        let words = format!("{}{}", name, if item.pull { if item.draft { ", draft pull request" } else { ", pull request" } } else { ", issue" });
        c.text_in(x, r.y + 35.0, 11.0, 400, 0.6, 250.0, &words);
        x += c.width(11.0, 400, &words).min(250.0) + 14.0;
        if let Some((tone, text)) = check {
            c.circle(x + 3.0, r.y + 35.0, 3.0, tone, 1.0);
            c.text_in(x + 12.0, r.y + 35.0, 11.0, 400, 0.6, r.right() - 14.0 - x - 12.0, text);
        }
    }
    c.fade = keep;
}

/// The Claude reed: the lead tool, Claude's funny word while it works, and the 5-hour use as its level.
fn claude_reed(c: &mut Canvas, state: &State, r: R, round: f32, sweep: f32) {
    c.hollow(r.x, r.y, r.w, r.h, round);
    let usage = state.usage.reading;
    let five = usage.and_then(|u| u.five_hours).filter(|_| usage.is_some_and(|u| u.minutes_old < 300));
    let lead = ai::lead(&state.tools);
    let plan = lead.is_some_and(|t| t.is_claude());
    let used = five.unwrap_or(0.0).clamp(0.0, 1.0);
    let tone = if used >= 0.9 { RED } else if used >= 0.75 { YELLOW } else { ORANGE };
    if plan && used >= 0.02 {
        c.level(r.x, r.y, r.w, r.h, round, used.max(0.03) * sweep, false, tone, 1.0);
    }
    let mid = r.y + r.h / 2.0;
    ai_mark(c, state, r.x + 20.0, mid, 0.9);
    let name = match (state.funny_word(), lead) {
        (Some(word), _) => word,
        (None, Some(t)) => t.name.as_str(),
        (None, None) => "No AI tools on",
    };
    let right = if plan { format!("5h {}", percent(five)) } else { String::new() };
    let wide = c.width(11.0, 600, &right);
    c.text_in(r.x + 38.0, mid, 12.0, 600, 1.0, r.w - 38.0 - 14.0 - wide - 8.0, name);
    if plan {
        c.text(r.right() - 14.0, mid, 11.0, 600, 0.8, 2, &right);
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

// ---- the AI tools' marks ----

/// Dark in both themes, unlike a grey, which the light theme flips.
const EYES: Rgb = (0x2C, 0x14, 0x0A);

/// The tool that matters most: Claude's mascot, or a badge with another tool's first letter.
/// Moving = working, green tick = done, yellow ! with a pulse = waiting for you,
/// plain = open, faint white = not running. Nothing when every tool is switched off.
fn ai_mark(c: &mut Canvas, state: &State, x: f32, y: f32, k: f32) {
    let Some(tool) = ai::lead(&state.tools) else { return };
    if tool.status == Status::NeedsYou {
        let pulse = 0.5 + 0.5 * (state.t * 5.0).sin();
        c.circle(x, y, (11.0 + pulse * 3.0) * k, YELLOW, 0.10 + 0.12 * pulse);
    }
    if tool.is_claude() {
        mascot(c, tool.status, state.spin, state.t, x, y, k);
    } else {
        monogram(c, tool, state.spin, x, y, k);
    }
    let (bx, by) = (x + 7.5 * k, y + 6.0 * k);
    match tool.status {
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

/// A small blocky creature: a body with two eyes, an arm at each side and four legs. It walks
/// and bobs while working and raises its arms when it needs you. Its blocks sit on whole
/// screen pixels, so no seams show between them.
fn mascot(c: &mut Canvas, status: Status, spin: f32, t: f32, x: f32, y: f32, k: f32) {
    let s = c.scale;
    let snap = |v: f32| (v * s).round() / s;
    let u = (1.8 * k * s).round().max(1.0) / s;
    let (tone, strength) = if status == Status::Closed { (WHITE, 0.3) } else { (ORANGE, 1.0) };
    let working = status == Status::Working;
    let step = working && (spin * 4.0) as i32 % 2 == 0;
    let hop = if step || (status == Status::NeedsYou && (t * 3.0).sin() > 0.3) { u * 0.5 } else { 0.0 };
    let (left, top) = (snap(x - 5.0 * u), snap(y - 3.5 * u - hop));
    let mut block = |bx: f32, by: f32, w: f32, h: f32, rgb: Rgb, alpha: f32| {
        let (x0, y0) = (snap(left + bx * u), snap(top + by * u));
        c.rect(x0, y0, snap(left + (bx + w) * u) - x0, snap(top + (by + h) * u) - y0, 0.0, rgb, alpha);
    };
    block(1.0, 0.0, 8.0, 5.0, tone, strength);
    let arms = if status == Status::NeedsYou { 0.5 } else { 2.0 };
    block(0.0, arms, 1.0, 1.5, tone, strength);
    block(9.0, arms, 1.0, 1.5, tone, strength);
    for (i, leg) in [1.5, 3.5, 5.5, 7.5].into_iter().enumerate() {
        let lifted = working && (i % 2 == 0) == step;
        block(leg, 5.0, 1.0, if lifted { 1.0 } else { 2.0 }, tone, strength);
    }
    let blink = working && spin % 2.6 < 0.2;
    let eye = if blink { 0.5 } else { 1.5 };
    block(2.5, 2.75 - eye, 1.0, eye, EYES, 0.9);
    block(6.5, 2.75 - eye, 1.0, eye, EYES, 0.9);
}

/// Any other tool: its first letter in its colour, with a dot going round while it works.
fn monogram(c: &mut Canvas, tool: &Tool, spin: f32, x: f32, y: f32, k: f32) {
    let (tone, strength) = if tool.status == Status::Closed { (WHITE, 0.3) } else { (tool.tone, 1.0) };
    c.circle(x, y, 8.5 * k, tone, 0.22 * strength);
    let letter = tool.name.chars().next().unwrap_or('?').to_uppercase().to_string();
    tinted(c, tone, |c| c.text(x, y - 0.5 * k, 11.0 * k, 600, strength, 1, &letter));
    if tool.status == Status::Working {
        let (sin, cos) = (spin * 3.5).sin_cos();
        c.circle(x + cos * 8.5 * k, y + sin * 8.5 * k, 2.2 * k, tone, 1.0);
    }
}

// ---- settings: which AI tools to detect ----

const GEAR: (f32, f32) = (358.0, 26.0);
const SETTINGS: (f32, f32, f32, f32) = (12.0, 48.0, 416.0, 240.0);
const CELLS: usize = 12; // two columns of six
const ADD: (f32, f32, f32, f32) = (24.0, 258.0, 150.0, 24.0);
const MORE: (f32, f32, f32, f32) = (336.0, 258.0, 80.0, 24.0);

fn inside((left, top, w, h): (f32, f32, f32, f32), x: f32, y: f32) -> bool {
    (left..=left + w).contains(&x) && (top..=top + h).contains(&y)
}

/// Where the i-th switch of a page is.
fn cell(i: usize) -> (f32, f32, f32, f32) {
    (18.0 + (i % 2) as f32 * 204.0, 72.0 + (i / 2) as f32 * 30.0, 200.0, 28.0)
}

fn settings_pages(state: &State) -> usize {
    state.tools.len().div_ceil(CELLS).max(1)
}

fn settings(c: &mut Canvas, state: &State) {
    let (x, y, w, h) = SETTINGS;
    let accent = state.preset.accent();
    // no card: the switches are carved straight into the sheet
    c.text(26.0, y + 14.0, 11.0, 600, 0.7, 0, "AI tools to detect");
    let on = state.tools.iter().filter(|t| t.on).count();
    c.text(414.0, y + 14.0, 11.0, 400, 0.55, 2, &format!("{on} of {} on", state.tools.len()));
    if state.tools.is_empty() {
        c.text(220.0, 160.0, 12.0, 400, 0.55, 1, "Looking\u{2026}");
    }
    let page = state.settings_page.min(settings_pages(state) - 1);
    for (i, tool) in state.tools.iter().skip(page * CELLS).take(CELLS).enumerate() {
        let (x, y, w, h) = cell(i);
        let mid = y + h / 2.0;
        c.hollow(x, y, w, h, 12.0);
        c.rect(x, y, w, h, 12.0, WHITE, 0.07 * lit(state, x, y, w, h));
        let shown = if tool.on { tool.status } else { Status::Closed };
        let calm = if shown == Status::Closed { Status::Closed } else { Status::Open };
        if tool.is_claude() {
            mascot(c, calm, 0.0, 0.0, x + 17.0, mid, 0.8);
        } else {
            monogram(c, &Tool { status: calm, ..tool.clone() }, 0.0, x + 17.0, mid, 0.95);
        }
        c.text_in(x + 34.0, mid, 12.0, 600, if tool.on { 1.0 } else { 0.5 }, 66.0, &tool.name);
        let (words, tone) = match shown {
            _ if !tool.on => ("Off", WHITE),
            Status::Closed => ("Closed", WHITE),
            Status::Open => ("Open", WHITE),
            Status::Done => ("Done", GREEN),
            Status::Working => ("Working", ORANGE),
            Status::NeedsYou => ("Needs you", YELLOW),
        };
        tinted(c, tone, |c| c.text(x + 160.0, mid, 10.0, 400, if tone == WHITE { 0.45 } else { 0.95 }, 2, words));
        c.rect(x + 166.0, mid - 7.5, 27.0, 15.0, 7.5, if tool.on { accent } else { WHITE }, if tool.on { 0.9 } else { 0.18 });
        c.circle(x + if tool.on { 185.5 } else { 173.5 }, mid, 5.5, if tool.on { INK } else { WHITE }, 0.85);
    }
    let mut button = |(x, y, w, h): (f32, f32, f32, f32), words: &str| {
        c.rect(x, y, w, h, h / 2.0, WHITE, 0.10 + 0.10 * lit(state, x, y, w, h));
        c.text(x + w / 2.0, y + h / 2.0, 11.0, 600, 0.9, 1, words);
    };
    button(ADD, "+ Add another tool");
    if settings_pages(state) > 1 {
        button(MORE, &format!("More  {}/{}", page + 1, settings_pages(state)));
    }
}

fn settings_click(state: &mut State, x: f32, y: f32) -> Option<Command> {
    if inside(ADD, x, y) {
        ai::edit();
        return Some(Command::Wake);
    }
    let pages = settings_pages(state);
    let page = state.settings_page.min(pages - 1);
    if pages > 1 && inside(MORE, x, y) {
        state.settings_page = (page + 1) % pages;
        return Some(Command::Wake);
    }
    let i = (0..CELLS).find(|&i| inside(cell(i), x, y))?;
    let tool = state.tools.get_mut(page * CELLS + i)?;
    tool.on = !tool.on;
    let (name, on) = (tool.name.clone(), tool.on);
    ai::switch(&name, on);
    state.switched.retain(|s| s.0 != name);
    state.switched.push((name, on, Instant::now()));
    Some(Command::Wake)
}

/// A gear that turns the settings page on and off.
fn gear_button(c: &mut Canvas, state: &State) {
    let (x, y) = GEAR;
    let hover = lit(state, x - 12.0, y - 12.0, 24.0, 24.0);
    let tone = if state.settings { state.preset.accent() } else { WHITE };
    c.circle(x, y, 11.0, tone, 0.08 + 0.08 * hover + if state.settings { 0.12 } else { 0.0 });
    let alpha = 0.6 + 0.35 * hover;
    for i in 0..8 {
        let (s, k) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
        c.line((x + k * 5.0, y + s * 5.0), (x + k * 6.4, y + s * 6.4), 2.0, tone, alpha);
    }
    for i in 0..24 {
        let at = |i: i32| (i as f32 * std::f32::consts::TAU / 24.0).sin_cos();
        let (a, b) = (at(i), at(i + 1));
        c.line((x + a.1 * 3.6, y + a.0 * 3.6), (x + b.1 * 3.6, y + b.0 * 3.6), 2.0, tone, alpha);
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
    if (x - GEAR.0).hypot(y - GEAR.1) <= 13.0 {
        state.settings = !state.settings;
        (state.settings_page, state.from, state.intro) = (0, state.preset, 0.0);
        return Some(Command::Wake);
    }
    for (i, preset) in Preset::ALL.into_iter().enumerate() {
        if (x - button_x(i)).hypot(y - BUTTON_Y) <= 18.0 {
            if preset != state.preset || state.settings || state.asking() {
                if let Some(shown) = state.ask.take() {
                    state.put_off.push(shown.ask.id); // the cards are wanted instead
                }
                state.settings = false;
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
    if state.settings {
        return settings_click(state, x, y); // the cards underneath are not there
    }
    if state.asking() {
        return None; // nor are they under a request, which is answered by holding (see ask.rs)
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
    #[cfg(feature = "play")]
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
    music_click(state, x, y)
}

/// The Create page: each count opens its GitHub list, each row its issue or pull request, each
/// repository line its page. Rows are found where they are drawn right now.
fn create_click(state: &State, x: f32, y: f32) -> Option<Command> {
    let feed = &state.github;
    for i in 0..3 {
        if layout::count(i).has(x, y) {
            github::open(STAT_PAGES[i]);
            return Some(Command::Wake);
        }
    }
    for i in 0..feed.items.len().min(4) {
        if state.pool.at(i).is_some_and(|(r, _)| r.has(x, y)) {
            github::open(&feed.items[i].url);
            return Some(Command::Wake);
        }
    }
    for (i, repo) in feed.repos.iter().take(2).enumerate() {
        if layout::repo(i).has(x, y) {
            github::open(&repo.url);
            return Some(Command::Wake);
        }
    }
    None
}

// ---- Claude asks ----

/// The permission request in front, as it is drawn.
pub struct Shown {
    pub ask: Ask,
    pub lines: Option<Vec<(bool, String)>>, // all of it, line by line; None = it cannot be answered here
    pub waiting: usize,
    pub armed: bool,
    pub hold: Option<(Answer, f32)>,
}

const ASK: (f32, f32, f32, f32) = (12.0, 48.0, 416.0, 240.0);
const DENY: (f32, f32, f32, f32) = (24.0, 246.0, 150.0, 32.0);
const ALLOW: (f32, f32, f32, f32) = (266.0, 246.0, 150.0, 32.0);
const ASK_LATER: (f32, f32, f32, f32) = (366.0, 56.0, 52.0, 22.0);
const ASK_LINES: usize = 9;
const ASK_ROOM: f32 = 380.0;

/// Text cut into lines of so many letters without losing one. True = a line of its own, not the
/// rest of the one above.
fn cut(text: &str, letters: usize) -> Vec<(bool, String)> {
    let mut lines = Vec::new();
    for line in text.split('\n') {
        let all: Vec<char> = line.chars().collect();
        let mut at = 0;
        loop {
            let end = (at + letters.max(1)).min(all.len());
            lines.push((at == 0, all[at..end].iter().collect()));
            at = end;
            if at >= all.len() {
                break;
            }
        }
    }
    lines
}

/// The request's lines, if every one of them fits on the card.
pub fn ask_lines(c: &mut Canvas, ask: &Ask) -> Option<Vec<(bool, String)>> {
    let text = ask.detail.as_ref()?;
    c.mono = true;
    let letters = (ASK_ROOM / (c.width(11.0, 400, &"M".repeat(50)) / 50.0)) as usize;
    let lines = cut(text, letters);
    let fits = lines.len() <= ASK_LINES && lines.iter().all(|(_, line)| c.width(11.0, 400, line) <= ASK_ROOM + 2.0);
    c.mono = false;
    fits.then_some(lines)
}

fn ask_card(c: &mut Canvas, state: &State) {
    let Some(shown) = &state.ask else { return };
    let base = c.fade;
    // the card is the sheet itself: only the request text and the two buttons are carved in
    c.text_in(24.0, 68.0, 14.0, 600, 1.0, 330.0, &shown.ask.title);
    let more = if shown.waiting > 1 { format!("{}, {} more waiting", shown.ask.place, shown.waiting - 1) } else { shown.ask.place.clone() };
    c.text_in(24.0, 88.0, 11.0, 400, 0.55, 330.0, &more);
    let later = lit(state, ASK_LATER.0, ASK_LATER.1, ASK_LATER.2, ASK_LATER.3);
    c.rect(ASK_LATER.0, ASK_LATER.1, ASK_LATER.2, ASK_LATER.3, 11.0, WHITE, 0.08 + 0.08 * later);
    c.text(ASK_LATER.0 + ASK_LATER.2 / 2.0, ASK_LATER.1 + 10.5, 11.0, 400, 0.7, 1, "Later");
    let Some(lines) = &shown.lines else {
        let special = matches!(shown.ask.title.as_str(), "Claude has a question" | "Claude has a plan to show you");
        c.text(220.0, 160.0, 13.0, 600, 0.9, 1, "Answer this one in Claude");
        if !special {
            c.text(220.0, 182.0, 11.5, 400, 0.6, 1, "It cannot be shown here completely.");
        }
        return;
    };
    c.hollow(24.0, 102.0, 392.0, 134.0, 14.0);
    c.mono = true;
    for (i, (first, line)) in lines.iter().enumerate() {
        let y = 112.0 + i as f32 * 14.0;
        if *first {
            c.text(27.0, y, 10.0, 400, 0.4, 0, "\u{203A}");
        }
        c.text(34.0, y, 11.0, 400, 0.95, 0, line);
    }
    c.mono = false;
    for (place, answer, tone, words) in [(DENY, Answer::Deny, RED, "Hold to deny"), (ALLOW, Answer::Allow, GREEN, "Hold to allow")] {
        let (x, y, w, h) = place;
        let part = shown.hold.filter(|(a, _)| *a == answer).map_or(0.0, |(_, part)| part);
        c.fade = base * if shown.armed { 1.0 } else { 0.35 }; // not yet
        let over = if shown.armed { lit(state, x, y, w, h) } else { 0.0 };
        c.hollow(x, y, w, h, 12.0);
        c.rect(x, y, w, h, 12.0, tone, 0.08 + 0.08 * over);
        if part > 0.0 {
            c.level_from(x, y, w, h, 12.0, part.max(0.06), false, tone, 1.0, y + h - 8.0);
        }
        tinted(c, tone, |c| c.text(x + w / 2.0, y + h / 2.0 - 0.5, 12.0, 600, 1.0, 1, words));
    }
    c.fade = base;
}

/// The answer button at this place, if there is one.
pub fn ask_button(state: &State, x: f32, y: f32) -> Option<Answer> {
    if !state.asking() || state.ask.as_ref()?.lines.is_none() {
        return None;
    }
    [(ALLOW, Answer::Allow), (DENY, Answer::Deny)].into_iter().find(|(place, _)| inside(*place, x, y)).map(|(_, answer)| answer)
}

/// Whether this place belongs to the request's card.
pub fn on_ask(state: &State, x: f32, y: f32) -> bool {
    state.asking() && inside(ASK, x, y)
}

/// A press that began and ended on the card: only Later does anything.
pub fn ask_click(state: &mut State, x: f32, y: f32) -> bool {
    if !on_ask(state, x, y) || !inside(ASK_LATER, x, y) {
        return false;
    }
    if let Some(shown) = state.ask.take() {
        state.put_off.push(shown.ask.id);
        (state.from, state.intro) = (state.preset, 0.0);
    }
    true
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_letter_of_a_request_is_lost() {
        let text = "one  two\n\nthree      four five ";
        for letters in 1..40 {
            let lines = super::cut(text, letters);
            let whole: String = lines.iter().enumerate().map(|(i, (first, l))| if *first && i > 0 { format!("\n{l}") } else { l.clone() }).collect();
            assert_eq!(whole, text);
            assert!(lines.iter().all(|(_, l)| l.chars().count() <= letters));
        }
    }

    #[test]
    fn a_switch_saves_and_an_older_look_does_not_undo_it() {
        let home = std::env::temp_dir().join(format!("island-test-{}", std::process::id()));
        std::env::set_var("USERPROFILE", &home); // nothing of yours is touched
        let before = ai::look_now();
        let mut state = State::new(Preset::Balanced);
        state.take_tools(before.clone());
        click(&mut state, GEAR.0, GEAR.1);
        assert!(state.settings);
        let (x, y, w, h) = cell(1);
        click(&mut state, x + w - 10.0, y + h / 2.0);
        assert!(!state.tools[1].on);
        state.take_tools(before);
        assert!(!state.tools[1].on);
        assert!(!ai::look_now()[1].on); // read back from the file
        click(&mut state, x + 5.0, y + 5.0);
        assert!(state.tools[1].on && ai::look_now()[1].on);
        click(&mut state, button_x(0), BUTTON_Y);
        assert!(!state.settings && state.preset == Preset::ALL[0]);
        let _ = std::fs::remove_dir_all(home);
    }
}
