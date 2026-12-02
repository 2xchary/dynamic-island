// The island: a small frosted bar at the top centre that opens into a card home
// when the mouse rests on it. The × on the open island quits.
// While a maximized window is in front, the bar is smaller and sits against the top edge,
// unless an AI tool needs you.
//
// Scroll over the open island to change the volume.
//
// Options (for testing):
//   --media-print      print what it can read about music and volume, then quit
//   --set-volume 0.5   set the volume, print, then quit
//   --system-print N   print processor, memory and battery N times, then quit
//   --ai-print         print every AI tool and what it is doing, then quit
//   --ai-report N W    a tool's hook saying what it does: its name, then working, needs, done or closed
//   --claude-hook      Claude Code starts this itself: hands its event to the running island
//   --claude-hooks W   on or off: puts those hooks into Claude Code's settings.json, or takes them out
//   --ask FILE         with --picture --open: a permission request from this file (add --hold)
//   --doing TEXT       with --picture: the bar saying Claude does this
//   --usage-print      print the Claude plan usage it can read, then quit
//   --ai WORD          pretend the first tool is: working, done, needs, open or closed
//   --ai-name NAME     with --ai: pretend it of this tool instead
//   --settings         with --picture --open: the settings page
//   --hover X,Y        with --picture --open: the mouse rests there (in the open island's units)
//   --song T|A         with --picture: pretend this song plays
//   --quick            with --picture: fewer readings, faster
//   --light, --dark    with --picture: force a theme
//   --picture FILE     draw one picture to a .bmp file without showing anything
//                      (add --open for the open home; or --tucked, --focus, --announce for the bar)
//   --game-print N     print the graphics load and Omen mode N times, then quit
//   --screen-print N   print Windows' full-screen answer once a second, N times, then quit
//   --seconds N        a test run that quits after N seconds (without it: stays on, one copy only)
//   --alert TEXT       with --picture: the bar saying this
//   --uptime-hours N   pretend Windows has been on this long
//   --saver            pretend battery saver is on
//   --preset NAME      gaming, school, balanced or create
//   --ics FILE         with --picture: read Canvas items from this calendar file instead
//   --open             stay open
//   --demo             pretend the mouse rests on it from 1s to 4s (the real mouse is not moved)
#![windows_subsystem = "windows"]

mod ai;
mod alerts;
mod ask;
mod bible;
mod calendar;
mod canvas;
mod claude;
#[cfg(feature = "play")]
mod emu;
mod game;
mod github;
mod home;
mod hooks;
mod json;
mod layout;
mod words;
mod startup;
mod media;
mod screen;
mod system;
mod usage;
mod win;

use canvas::Canvas;
use home::{Preset, Shown, State, ALERT_ROOM, OPEN, PILL, TUCKED, TUCKED_DOING};
use media::{Command, Link};
use std::cell::RefCell;
use std::mem::zeroed;
use std::ptr::{null, null_mut};
use std::time::Instant;
use win::*;

const OPEN_AFTER: f32 = 0.5; // seconds the mouse must rest on the pill
const CLOSE_AFTER: f32 = 0.4; // seconds after the mouse leaves
const GROW_TIME: f32 = 0.34;
const TUCK_TIME: f32 = 0.26;
/// How far past full size the spring carries the open island (as a share of the growth).
const OVERSHOOT: f32 = 0.06;

struct App {
    state: State,
    canvas: Canvas,
    scale: f32,
    progress: f32, // 0 = pill, 1 = fully open
    opening: bool,
    inside_since: Option<Instant>,
    outside_since: Option<Instant>,
    last_tick: Instant,
    last_draw: Instant,
    started: Instant,
    shown_clock: String,
    quit_after: f32,
    stay_open: bool,
    demo: bool,
    pretend: Option<ai::Status>,
    media: Link,
    hidden: bool, // out of the way while something fills the screen
    looked_at: Option<Instant>,
    github: github::Shared,
    calendar: calendar::Shared,
    shown_focus: u64,
    shown_saver: (bool, bool),
    asks: ask::Shared,  // what Claude Code's hooks say
    guard: ask::Guard,  // whether a press on Allow or Deny is meant
    began_on_ask: bool, // the press now going on began on the request's card
    tucked: bool, // should be smaller, against the top edge
    tuck: f32,    // 0 = full bar, 1 = tucked; moves towards `tucked`
    popped: f32,  // 0 = normal, 1 = wide enough for an alert
    tucked_width: f32, // wider while the focus timer shows; moves towards its goal
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Runs something on the app unless it is already busy.
fn with_app<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|cell| cell.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

impl App {
    /// `tuck` with a gentle start and stop.
    fn eased_tuck(&self) -> f32 {
        self.tuck * self.tuck * (3.0 - 2.0 * self.tuck)
    }

    /// The size of the bar when it is not open.
    fn closed(&self) -> (f32, f32) {
        let e = self.eased_tuck();
        (PILL.0 + (self.tucked_width - PILL.0) * e + ALERT_ROOM * self.popped * self.popped * (3.0 - 2.0 * self.popped), PILL.1 + (TUCKED.1 - PILL.1) * e)
    }

    fn tucked_width_goal(&self) -> f32 {
        self.state.tucked_width()
    }

    /// Whether the full bar is wider now, to say something.
    fn pop_goal(&self) -> f32 {
        if self.state.alerts.showing().is_some() || (!self.tucked && self.state.bar_words().is_some()) { 1.0 } else { 0.0 }
    }

    /// Takes in what Claude Code's hooks say, and an answer being held. True if the picture changed.
    fn ask_tick(&mut self, claude: Option<[usize; 3]>, now: Instant) -> bool {
        self.asks.switch(claude.is_some());
        if self.progress == 0.0 && !self.opening {
            self.state.put_off.clear();
        }
        // an interrupted session says nothing, so its own file has to agree that it works
        let doing = self.asks.doing(now).filter(|_| claude.is_some_and(|c| c[0] > 0));
        let mut changed = doing != self.state.doing;
        self.state.doing = doing;
        let (ask, waiting) = self.asks.waiting(&self.state.put_off);
        let before = self.state.ask.as_ref().map(|s| (s.ask.id, s.waiting, s.armed));
        match ask {
            Some(ask) if before.is_some_and(|b| b.0 == ask.id) => self.state.ask.as_mut().into_iter().for_each(|s| s.waiting = waiting),
            Some(ask) => {
                let lines = home::ask_lines(&mut self.canvas, &ask);
                self.state.ask = Some(Shown { ask, lines, waiting, armed: false, hold: None });
            }
            None => self.state.ask = None,
        }
        if before.map(|b| b.0) != self.state.ask.as_ref().map(|s| s.ask.id) && !self.state.settings {
            (self.state.from, self.state.intro) = (self.state.preset, 0.0); // comes in as a page does
        }
        // in view: fully open, staying so, and settled on this very request
        let open = self.progress == 1.0 && self.opening && !self.hidden && self.state.hover.is_some() && !self.state.settings && self.state.intro > 0.6;
        let id = self.state.ask.as_ref().filter(|s| open && s.lines.is_some()).map(|s| s.ask.id);
        self.guard.see(id, now);
        let over = self.state.hover.and_then(|(x, y)| home::ask_button(&self.state, x, y));
        if let Some((id, answer)) = self.guard.look(button_down(), over, now) {
            let given = self.asks.answer(id, answer);
            println!("{:.2}s answer {answer:?} given={given}", self.started.elapsed().as_secs_f32());
            if given {
                self.state.alerts.say(if answer == ask::Answer::Allow { "Allowed".into() } else { "Denied".into() }, now);
            }
            changed = true;
        }
        let (armed, hold) = (id.is_some() && self.guard.armed(now), self.guard.holding(now));
        if let Some(shown) = &mut self.state.ask {
            changed |= shown.armed != armed || shown.hold != hold;
            (shown.armed, shown.hold) = (armed, hold);
        }
        changed || before != self.state.ask.as_ref().map(|s| (s.ask.id, s.waiting, s.armed))
    }

    /// Whether the bar is still on its way between the two shapes.
    fn tucking(&self) -> bool {
        self.tuck != if self.tucked { 1.0 } else { 0.0 } || self.tucked_width != self.tucked_width_goal()
    }

    /// How far below the top of the screen the window sits, in pixels.
    fn top(&self) -> i32 {
        let share = 1.0 - self.eased_tuck() * (1.0 - self.progress);
        (8.0 * self.scale * share).round() as i32
    }

    fn size(&self) -> (i32, i32) {
        let t = self.progress;
        let e = if self.opening {
            // a spring: shoots a little past full size and settles back
            let u = t - 1.0;
            1.0 + 2.1 * u * u * u + 1.1 * u * u
        } else {
            1.0 - (1.0 - t).powi(3) // closing: fast start, gentle stop
        };
        let from = self.closed();
        let w = from.0 + (OPEN.0 - from.0) * e;
        let h = from.1 + (OPEN.1 - from.1) * e;
        // an even width keeps the centre still while the size changes
        ((w * self.scale / 2.0).round() as i32 * 2, (h * self.scale).round() as i32)
    }

    /// The big drawing surface only exists while the island is open, to keep memory low.
    fn fit_canvas(&mut self) {
        // closed, it stays the full bar's size, so nothing is remade while tucking
        let base = if self.progress > 0.0 { (OPEN.0 + (OPEN.0 - TUCKED.0) * OVERSHOOT, OPEN.1 + (OPEN.1 - TUCKED.1) * OVERSHOOT) } else { (PILL.0 + ALERT_ROOM, PILL.1) };
        let (w, h) = ((base.0 * self.scale).round() as i32, (base.1 * self.scale).round() as i32);
        if (self.canvas.w, self.canvas.h) != (w, h) {
            self.canvas = Canvas::new(w, h, self.scale);
        }
    }

    fn draw(&mut self) {
        self.fit_canvas();
        let (width, height) = (self.size().0 as f32 / self.scale, self.size().1 as f32 / self.scale);
        let p = self.progress;
        self.state.t = self.started.elapsed().as_secs_f32();
        let (tuck, from) = (self.eased_tuck(), self.closed());
        self.state.room = ALERT_ROOM * self.popped * self.popped * (3.0 - 2.0 * self.popped);
        let c = &mut self.canvas;
        c.light = self.state.light;
        c.clear(veil(c.light));
        glass_rim(c, width, height);
        // the pill's words fade out first, then the cards fade in
        c.fade = (1.0 - p * 2.5).clamp(0.0, 1.0);
        c.shift_x = if p > 0.0 { (width - from.0) / 2.0 } else { 0.0 };
        home::pill(c, &self.state, tuck);
        c.fade = ((p - 0.35) / 0.65).clamp(0.0, 1.0);
        c.shift_x = (width - OPEN.0) / 2.0;
        if c.fade > 0.0 {
            home::open(c, &self.state);
        }
        self.shown_clock = home::clock();
        self.last_draw = Instant::now();
    }

    /// About once a second: hide for full-screen apps, games and presentations.
    /// Returns Some(hide) when that changes.
    fn look_for_full_screen(&mut self) -> Option<bool> {
        if self.looked_at.is_some_and(|t| t.elapsed().as_secs_f32() < 0.9) {
            return None;
        }
        self.looked_at = Some(Instant::now());
        let hide = matches!(screen_state(), 2..=4);
        if hide == self.hidden {
            return None;
        }
        self.hidden = hide;
        // closed again, which also frees the large drawing surface
        (self.progress, self.opening, self.inside_since, self.outside_since) = (0.0, false, None, None);
        self.popped = 0.0;
        self.guard.see(None, Instant::now());
        self.media.set_open(false);
        self.state.game.update(false);
        self.last_tick = Instant::now();
        self.draw();
        println!("{:.2}s {}", self.started.elapsed().as_secs_f32(), if hide { "hidden (full screen)" } else { "back" });
        Some(hide)
    }

    /// Moves time forward. Returns true if the picture changed.
    fn tick(&mut self, mouse_inside: bool, at: (i32, i32)) -> bool {
        let now = Instant::now();
        let passed = now.duration_since(self.last_tick).as_secs_f32();
        self.last_tick = now;

        let age = self.started.elapsed().as_secs_f32();
        let inside = self.stay_open || if self.demo { (1.0..4.0).contains(&age) } else { mouse_inside };
        if inside {
            self.outside_since = None;
            let since = *self.inside_since.get_or_insert(now);
            if !self.opening && (self.progress > 0.0 || self.stay_open || since.elapsed().as_secs_f32() >= OPEN_AFTER) {
                self.opening = true;
                if self.progress == 0.0 {
                    // the cards begin to rise in just as the island has grown enough to hold them
                    (self.state.intro, self.state.from) = (-0.12, self.state.preset);
                }
                println!("{age:.2}s opening");
            }
        } else {
            self.inside_since = None;
            let since = *self.outside_since.get_or_insert(now);
            if self.opening && since.elapsed().as_secs_f32() >= CLOSE_AFTER {
                self.opening = false;
                println!("{age:.2}s closing");
            }
        }

        let target = if self.opening { 1.0 } else { 0.0 };
        let mut changed = false;
        self.state.intro += passed.min(0.05);
        // where the mouse is on the open home, so what it rests on can light up
        let hover = (self.progress == 1.0 && mouse_inside && !self.demo).then(|| {
            let width = self.size().0 as f32 / self.scale;
            (at.0 as f32 / self.scale - (width - OPEN.0) / 2.0, at.1 as f32 / self.scale)
        });
        if hover != self.state.hover {
            self.state.hover = hover;
            changed = true;
        }
        if self.progress > 0.0 {
            // the hollows slide, reshape and stretch toward where the page and the mouse want them
            changed |= self.state.move_pool(passed.min(0.05));
        } else {
            self.state.pool.collapse();
        }
        if self.progress > 0.0 && self.state.settling() {
            changed = true; // cards still moving in
        }
        if self.progress != target {
            let step = passed.min(0.05) / GROW_TIME;
            self.progress = if self.opening { (self.progress + step).min(1.0) } else { (self.progress - step).max(0.0) };
            changed = true;
            if self.progress == target {
                println!("{age:.2}s {}", if self.opening { "open" } else { "closed" });
            }
        }
        // read once a second even while closed, so the graph is already filled on opening
        if self.state.stats.update() {
            let stats = &self.state.stats;
            self.state.alerts.power(stats.battery, now);
            self.state.alerts.load(stats.cpu, stats.ram, now);
            changed |= self.progress > 0.0;
        }
        if self.state.usage.update() && self.progress > 0.0 {
            changed = true;
        }
        // graphics and Omen mode: from fully open on the Gaming page until closed or switched
        let game = self.state.preset == Preset::Gaming && (self.progress == 1.0 || (self.progress > 0.0 && self.state.game.running()));
        if self.state.game.update(game) {
            changed = true;
        }
        #[cfg(feature = "play")] // read only while that page is open
        if self.state.emu.update(self.state.preset == Preset::Play && self.progress > 0.0) {
            changed = true;
        }
        if let Some(tools) = ai::newest().map(|t| pretended(t, self.pretend)) {
            if self.state.take_tools(tools) {
                changed = true;
            }
        }
        let status = self.state.status();
        if self.progress == 0.0 {
            self.state.settings = false; // opens on its cards again next time
        }
        let claude = self.state.tools.iter().find(|t| t.is_claude() && t.on).map(|t| t.counts);
        self.state.alerts.claude(claude, now);
        changed |= self.ask_tick(claude, now);
        if self.state.alerts.tick(now, self.progress == 0.0 && !self.opening) {
            println!("{age:.2}s alert {:?}", self.state.alerts.showing().map(|a| &a.text));
            changed = true;
        }
        // only changes while closed, so an open island never jumps
        if self.progress == 0.0 {
            let tucked = !self.stay_open && self.state.alerts.showing().is_none() && self.state.ask.is_none() && status != ai::Status::NeedsYou && maximized_in_front();
            if tucked != self.tucked {
                println!("{age:.2}s {}", if tucked { "tucked" } else { "untucked" });
                self.tucked = tucked;
                changed = true;
            }
        }
        let pop = self.pop_goal();
        if self.popped != pop {
            let step = passed.min(0.017) / TUCK_TIME;
            self.popped += (pop - self.popped).clamp(-step, step);
            changed = true;
        }
        if self.tucking() {
            // the short cap stops a jump on the first step after resting
            let step = passed.min(0.017) / TUCK_TIME;
            let goal = if self.tucked { 1.0 } else { 0.0 };
            self.tuck += (goal - self.tuck).clamp(-step, step);
            let width = self.tucked_width_goal();
            let reach = step * (TUCKED_DOING - TUCKED.0);
            self.tucked_width += (width - self.tucked_width).clamp(-reach, reach);
            changed = true;
        }
        // the "needs you" glow breathes, about 20 pictures a second
        if status == ai::Status::NeedsYou && self.last_draw.elapsed().as_secs_f32() >= 0.05 {
            changed = true;
        }
        if let Ok(feed) = self.github.try_lock() {
            if feed.round != self.state.github.round {
                self.state.github = feed.clone();
                changed = self.progress > 0.0 || changed;
            }
        }
        if let Ok(agenda) = self.calendar.try_lock() {
            if agenda.round != self.state.agenda.round {
                self.state.agenda = agenda.clone();
                changed = self.progress > 0.0 || changed;
            }
        }
        // the focus timer: each second while open, each minute on the small bar
        let focus = self.state.focus_tick(self.progress > 0.0);
        if focus != self.shown_focus {
            self.shown_focus = focus;
            changed = true;
        }
        // battery saver: also shown on the small bar, and announced for a few seconds
        let saver = self.state.saver_tick();
        if saver != self.shown_saver {
            self.shown_saver = saver;
            changed = true;
        }
        // the mascot walks while its tool works, on the small bar too (about 8 pictures a second)
        if status == ai::Status::Working && self.last_draw.elapsed().as_secs_f32() >= 0.11 {
            changed = true;
        }
        if changed {
            self.state.spin = age;
        }
        self.media.set_open(self.progress > 0.0 || self.opening);
        if let Some(now) = self.media.news() {
            self.state.now = now;
            changed = true;
        }
        if self.progress == 1.0 && self.state.now.playing && self.last_draw.elapsed().as_secs_f32() >= 0.066 {
            // about 15 pictures a second while something moves
            self.state.beat = age;
            self.state.level = self.media.peak().max(self.state.level * 0.7);
            changed = true;
        }
        changed || self.shown_clock != home::clock()
    }
}

/// The smoked tint over the blur: dark enough for white text on a white page, light enough
/// that what is behind still shows through. (grey, strength)
/// In the light theme it is a milky white instead, with dark text.
fn veil(light: bool) -> (f32, f32) {
    if light { (0.97, 0.62) } else { (0.09, 0.6) }
}


/// The window's edge: a thin bright line, stronger along the top, like light on a pane of glass.
fn glass_rim(c: &mut Canvas, width: f32, height: f32) {
    (c.fade, c.shift_x, c.shift_y) = (1.0, 0.0, 0.0);
    let r = (height / 2.0).min(10.0);
    c.outline(0.0, 0.0, width, height, r, canvas::WHITE, 0.16);
    c.rect(r, 0.0, width - r * 2.0, 1.0, 0.5, canvas::WHITE, 0.16);
}

/// Puts the window at the top centre with the current size and repaints it.
unsafe fn show(hwnd: Handle, w: i32, h: i32, y: i32) {
    let x = (GetSystemMetrics(0) - w) / 2;
    SetWindowPos(hwnd, -1, x, y, w, h, 0x0050); // on top, without taking focus
    InvalidateRect(hwnd, null(), 0);
    UpdateWindow(hwnd);
}

/// Whether the mouse is over the island, and where inside the window (in pixels).
unsafe fn mouse_is_over(hwnd: Handle) -> (bool, (i32, i32)) {
    let mut p: Point = zeroed();
    let mut r: Rect = zeroed();
    GetCursorPos(&mut p);
    GetWindowRect(hwnd, &mut r);
    (p.x >= r.l && p.x < r.r && p.y >= 0 && p.y < r.b, (p.x - r.l, p.y - r.t)) // the gap above counts too
}

unsafe fn on_timer(hwnd: Handle) {
    // ShowWindow calls back into window_proc, so it runs after the app is let go
    if let Some((hide, (w, h), y)) = with_app(|app| app.look_for_full_screen().map(|hide| (hide, app.size(), app.top()))).flatten() {
        if hide {
            ShowWindow(hwnd, 0);
        } else {
            ShowWindow(hwnd, 4); // without taking focus
            show(hwnd, w, h, y);
        }
    }
    if with_app(|app| app.hidden && app.started.elapsed().as_secs_f32() < app.quit_after) == Some(true) {
        SetTimer(hwnd, 1, 1000, null()); // nothing to draw: just look again in a second
        return;
    }
    let (inside, at) = mouse_is_over(hwnd);
    let update = with_app(|app| {
        if app.started.elapsed().as_secs_f32() >= app.quit_after {
            return Err(());
        }
        let changed = app.tick(inside, at);
        if changed {
            app.draw();
        }
        // tick quickly while something is happening, slowly while resting
        let busy = app.progress > 0.0 || app.inside_since.is_some() || app.tucking() || app.popped != app.pop_goal();
        let needs_you = app.state.status() == ai::Status::NeedsYou;
        Ok((changed, busy, needs_you, app.size(), app.top()))
    });
    match update {
        Some(Err(())) => {
            DestroyWindow(hwnd);
        }
        Some(Ok((changed, busy, needs_you, (w, h), y))) => {
            SetTimer(hwnd, 1, if busy { 10 } else if needs_you { 50 } else { 100 }, null());
            if changed {
                show(hwnd, w, h, y);
            }
        }
        None => {}
    }
}

unsafe extern "system" fn window_proc(hwnd: Handle, message: u32, wparam: usize, lparam: isize) -> isize {
    match message {
        0x000F => { // paint
            let mut paint: Paint = zeroed();
            let dc = BeginPaint(hwnd, &mut paint);
            with_app(|app| {
                let (w, h) = app.size();
                BitBlt(dc, 0, 0, w, h, app.canvas.dc(), 0, 0, 0x00CC_0020);
            });
            EndPaint(hwnd, &paint);
            0
        }
        0x0014 => 1, // no background wipe
        0x0021 => 3, // clicking never takes focus
        0x0113 => { on_timer(hwnd); 0 }
        0x0201 => { // the button goes down: only the start of holding Allow or Deny
            let real = by_hand();
            with_app(|app| {
                let (x, y) = ((lparam & 0xFFFF) as i16 as f32 / app.scale, ((lparam >> 16) & 0xFFFF) as i16 as f32 / app.scale);
                let open = app.progress == 1.0;
                app.began_on_ask = open && home::on_ask(&app.state, x, y);
                let on = if open { home::ask_button(&app.state, x, y) } else { None };
                app.guard.press(on, real, Instant::now());
                if on.is_some() && app.guard.holding(Instant::now()).is_none() {
                    println!("press refused, by hand: {real}");
                }
            });
            0
        }
        0x0202 => { // left click
            let (px, py) = ((lparam & 0xFFFF) as i16 as f32, ((lparam >> 16) & 0xFFFF) as i16 as f32);
            let changed = with_app(|app| {
                app.guard.cancel();
                // a press that began on a request never reaches anything else
                if std::mem::take(&mut app.began_on_ask) {
                    if app.progress == 1.0 && home::ask_click(&mut app.state, px / app.scale, py / app.scale) {
                        app.draw();
                        return true;
                    }
                    return false;
                }
                if app.progress != 1.0 {
                    return false;
                }
                let Some(command) = home::click(&mut app.state, px / app.scale, py / app.scale) else { return false };
                println!("clicked at {:.0},{:.0}", px / app.scale, py / app.scale);
                app.media.send(command);
                app.draw();
                true
            });
            if with_app(|app| app.state.quit) == Some(true) {
                DestroyWindow(hwnd);
                return 0;
            }
            if changed == Some(true) {
                InvalidateRect(hwnd, null(), 0);
            }
            0
        }
        0x020A => { // mouse wheel: volume, 2% a notch
            let notches = ((wparam >> 16) & 0xFFFF) as i16 as f32 / 120.0;
            with_app(|app| {
                if app.progress == 1.0 {
                    app.media.send(Command::VolumeBy(notches * 0.02));
                }
            });
            0
        }
        0x0002 => { PostQuitMessage(0); 0 }
        _ => DefWindowProcW(hwnd, message, wparam, lparam),
    }
}

fn print_system(times: u32) {
    let mut stats = system::Stats::default();
    stats.update();
    for _ in 0..times {
        std::thread::sleep(std::time::Duration::from_millis(1010));
        stats.update();
        let percent = |v: Option<f32>| v.map_or(-1, |v| (v * 100.0).round() as i32);
        let battery = stats.battery.map_or("none".into(), |b| format!("{}% plugged={} charging={}", b.percent, b.plugged, b.charging));
        println!("cpu {}  ram {}  battery {battery}  saver={} (heard {:?})  up {} min", percent(stats.cpu), percent(stats.ram), stats.saver, system::saver_heard(), stats.uptime);
    }
}

fn print_game(times: u32) {
    let mut game = game::Game::default();
    let started = Instant::now();
    for _ in 0..times {
        game.update(true);
        std::thread::sleep(std::time::Duration::from_millis(250));
        if game.update(true) {
            let r = game.now;
            let gpu = r.gpu.map_or(-1, |v| (v * 100.0).round() as i32);
            let mode = r.mode.map_or("none".into(), |(name, minutes)| format!("{name}, noted {minutes} min ago"));
            println!("{:.2}s  gpu {gpu}  omen {mode}", started.elapsed().as_secs_f32());
        }
    }
}

fn print_media(set_volume: Option<f32>) {
    let mut link = Link::start();
    link.set_open(true);
    std::thread::sleep(std::time::Duration::from_millis(1500));
    if let Some(level) = set_volume {
        link.send(Command::Volume(level));
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    let mut loudest = 0.0f32;
    for _ in 0..20 {
        std::thread::sleep(std::time::Duration::from_millis(70));
        loudest = loudest.max(link.peak());
    }
    match link.news() {
        Some(now) => {
            println!("media: {}", now.has_media);
            println!("timeline: {:?} seconds {:?}", now.timeline, now.timeline.map(|t| t.seconds(media::ticks_now(), now.playing)));
            println!("app: {}", now.app);
            println!("title: {}", now.title);
            println!("artist: {}", now.artist);
            println!("playing: {}", now.playing);
            println!("art: {}", now.art.map_or("none".into(), |a| format!("{}x{}", a.w, a.h)));
            println!("volume: {:?} muted: {}", now.volume, now.muted);
            println!("loudest in 1.4s: {loudest:.3}");
        }
        None => println!("nothing could be read"),
    }
}

fn pretend(word: String) -> ai::Status {
    match word.as_str() {
        "working" => ai::Status::Working,
        "needs" => ai::Status::NeedsYou,
        "open" => ai::Status::Open,
        "closed" => ai::Status::Closed,
        _ => ai::Status::Done,
    }
}

/// For tests: only one tool (--ai-name, or the first) does anything, and it does this.
fn pretended(mut tools: Vec<ai::Tool>, status: Option<ai::Status>) -> Vec<ai::Tool> {
    if let Some(status) = status {
        let name = std::env::args().skip_while(|a| a != "--ai-name").nth(1).unwrap_or_else(|| tools[0].name.clone());
        for tool in &mut tools {
            let chosen = tool.name == name;
            tool.on |= chosen;
            tool.status = if chosen { status } else { ai::Status::Closed };
        }
    }
    tools
}

/// The uptime to pretend (--uptime-hours), in minutes.
fn pretend_uptime() -> Option<u64> {
    let hours: f32 = std::env::args().skip_while(|a| a != "--uptime-hours").nth(1)?.parse().ok()?;
    Some((hours * 60.0) as u64)
}

fn pretend_saver() -> bool {
    std::env::args().any(|a| a == "--saver")
}

fn save_picture(file: &str, preset: Preset, open: bool, pretend: Option<ai::Status>, ics: Option<String>) {
    let mut state = State::new(preset);
    state.take_tools(pretended(ai::look_now(), pretend));
    state.settings = std::env::args().any(|a| a == "--settings");
    state.stats.pretend_uptime = pretend_uptime();
    state.stats.pretend_saver = pretend_saver();
    if open && preset == Preset::Create {
        state.github = github::fetch();
    }
    if (open && preset == Preset::School) || ics.is_some() {
        state.agenda = match ics {
            Some(path) => calendar::from_text(&std::fs::read_to_string(path).unwrap_or_default()),
            None => calendar::fetch(),
        };
    }
    if let Some(text) = std::env::args().skip_while(|a| a != "--alert").nth(1) {
        state.alerts.say(text, Instant::now());
    }
    state.doing = std::env::args().skip_while(|a| a != "--doing").nth(1);
    state.usage.update();
    let mut link = Link::start();
    link.set_open(true);
    // --quick: a few readings are enough when only the layout is being looked at
    let readings = if std::env::args().any(|a| a == "--quick") { 3 } else if open { 20 } else { 2 };
    for _ in 0..readings {
        state.stats.update();
        state.game.update(open && preset == Preset::Gaming);
        #[cfg(feature = "play")]
        state.emu.update(open && preset == Preset::Play);
        std::thread::sleep(std::time::Duration::from_millis(1010));
    }
    if let Some(now) = link.news() {
        state.now = now;
    }
    unsafe { SetProcessDpiAwarenessContext(-4) };
    let scale = unsafe { GetDpiForSystem() } as f32 / 96.0;
    let has = |name: &str| std::env::args().any(|a| a == name);
    if has("--focus") {
        state.focus = Some(Instant::now() + std::time::Duration::from_secs(25 * 60));
    }
    if has("--announce") {
        state.saver_tick();
    }
    // --hover X,Y: the mouse rests there (in the open island's own units)
    state.hover = std::env::args().skip_while(|a| a != "--hover").nth(1).and_then(|p| {
        let (x, y) = p.split_once(',')?;
        Some((x.parse().ok()?, y.parse().ok()?))
    });
    // --song TITLE|ARTIST: pretend this plays, a third of the way through (to look at the layout)
    if let Some(song) = std::env::args().skip_while(|a| a != "--song").nth(1) {
        let (title, artist) = song.split_once('|').unwrap_or((&song, ""));
        let ten = 10_000_000i64;
        state.now.has_media = true;
        state.now.playing = true;
        (state.now.title, state.now.artist) = (title.into(), artist.into());
        state.now.timeline = Some(media::Timeline { start: 0, end: 215 * ten, position: 70 * ten, updated: media::ticks_now(), rate: 1.0, can_seek: true });
    }
    if open {
        state.settle_pool();
    }
    let tuck = if has("--tucked") { 1.0 } else { 0.0 };
    let request = std::env::args().skip_while(|a| a != "--ask").nth(1).and_then(|f| std::fs::read_to_string(f).ok());
    if let Some(text) = request {
        let asks = ask::Shared::default();
        asks.event(&text, Instant::now());
        let mut c = Canvas::new(8, 8, scale);
        state.ask = asks.waiting(&[]).0.map(|ask| Shown { lines: home::ask_lines(&mut c, &ask), ask, waiting: 2, armed: true, hold: has("--hold").then_some((ask::Answer::Allow, 0.6)) });
    }
    let wide = if state.bar_words().is_some() { ALERT_ROOM } else { 0.0 };
    state.room = wide;
    let small = if tuck > 0.0 { (state.tucked_width(), TUCKED.1) } else { (PILL.0 + wide, PILL.1) };
    let size = if open { OPEN } else { small };
    let mut c = Canvas::new((size.0 * scale).round() as i32, (size.1 * scale).round() as i32, scale);
    c.light = if std::env::args().any(|a| a == "--dark") { false } else if std::env::args().any(|a| a == "--light") { true } else { state.light };
    let light = c.light;
    c.clear(veil(c.light));
    if state.alerts.tick(Instant::now(), true) {
        c = Canvas::new(((PILL.0 + ALERT_ROOM) * scale).round() as i32, c.h, scale);
        c.light = light;
        c.clear(veil(light));
    }
    if open { home::open(&mut c, &state) } else { home::pill(&mut c, &state, tuck) }
    if let Err(problem) = c.save(file, (40, 40, 42)) {
        println!("could not save: {problem}");
    }
}

#[link(name = "kernel32")]
extern "system" {
    fn CreateMutexW(security: *const u8, owned: i32, name: *const u16) -> isize;
    fn GetLastError() -> u32;
}

/// True if a normal island is already running. The mutex is held until this one quits.
fn already_running() -> bool {
    let name: Vec<u16> = "Local\\dynamic-island".encode_utf16().chain([0]).collect();
    unsafe {
        CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        GetLastError() == 183 // already exists
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let value = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let flag = |name: &str| args.iter().any(|a| a == name);
    if let Some(times) = value("--system-print").and_then(|s| s.parse().ok()) {
        return print_system(times);
    }
    if flag("--game-feed") {
        return game::feed(); // the Gaming page's helper, started by the island itself
    }
    if let Some(times) = value("--game-print").and_then(|s| s.parse().ok()) {
        return print_game(times);
    }
    if let Some(times) = value("--screen-print").and_then(|s| s.parse::<u32>().ok()) {
        for _ in 0..times {
            println!("screen state {}", screen_state());
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        return;
    }
    #[cfg(feature = "play")]
    if flag("--emu-print") {
        return emu::print();
    }
    if flag("--claude-hook") {
        return hooks::run();
    }
    if let Some(word) = value("--claude-hooks") {
        println!("{}", hooks::switch(&word));
        return;
    }
    if flag("--ai-print") {
        return ai::print();
    }
    if flag("--ai-report") {
        let word = args.iter().position(|a| a == "--ai-report").and_then(|i| args.get(i + 2)).cloned().unwrap_or_default();
        if !ai::write_report(&value("--ai-report").unwrap_or_default(), &word) {
            std::process::exit(1);
        }
        return;
    }
    if flag("--usage-print") {
        return match usage::read() {
            Some(r) => println!("5 hours {:?}  week {:?}  {} min old", r.five_hours, r.week, r.minutes_old),
            None => println!("no usage data"),
        };
    }
    let set_volume = value("--set-volume").and_then(|s| s.parse::<f32>().ok());
    if flag("--media-print") || set_volume.is_some() {
        return print_media(set_volume);
    }
    let preset = match value("--preset").as_deref() {
        Some("gaming") => Preset::Gaming,
        #[cfg(feature = "play")]
        Some("play") => Preset::Play,
        Some("school") => Preset::School,
        Some("create") => Preset::Create,
        _ => Preset::Balanced,
    };

    if let Some(file) = value("--picture") {
        return save_picture(&file, preset, flag("--open"), value("--ai").map(pretend), value("--ics"));
    }
    if value("--seconds").is_none() && already_running() {
        return;
    }
    if value("--seconds").is_none() {
        startup::register();
    }

    unsafe {
        SetProcessDpiAwarenessContext(-4); // sharp at any screen scaling
        let scale = GetDpiForSystem() as f32 / 96.0;
        let canvas = Canvas::new((PILL.0 * scale).round() as i32, (PILL.1 * scale).round() as i32, scale);
        let mut app = App {
            state: State::new(preset),
            github: github::start(),
            calendar: calendar::start(),
            shown_focus: 0,
            shown_saver: (false, false),
            asks: ask::start(),
            guard: ask::Guard::default(),
            began_on_ask: false,
            tucked: false,
            tuck: 0.0,
            popped: 0.0,
            tucked_width: TUCKED.0,
            canvas,
            scale,
            progress: 0.0,
            opening: false,
            inside_since: None,
            outside_since: None,
            last_tick: Instant::now(),
            last_draw: Instant::now(),
            started: Instant::now(),
            shown_clock: String::new(),
            quit_after: value("--seconds").and_then(|s| s.parse().ok()).unwrap_or(f32::INFINITY),
            stay_open: flag("--open"),
            demo: flag("--demo"),
            media: Link::start(),
            hidden: false,
            looked_at: None,
            pretend: value("--ai").map(pretend),
        };
        app.state.stats.pretend_uptime = pretend_uptime();
        app.state.stats.pretend_saver = pretend_saver();
        app.draw();
        let ((w, h), y) = (app.size(), app.top());
        APP.with(|cell| *cell.borrow_mut() = Some(app));

        let name = wide("Island");
        let instance = GetModuleHandleW(null());
        let class = WndClass { proc_: window_proc, instance, cursor: LoadCursorW(0, 32512), name: name.as_ptr(), style: 0, cls_extra: 0, wnd_extra: 0, icon: 0, background: 0, menu: null() };
        RegisterClassW(&class);
        // topmost, no taskbar button, never activates
        let hwnd = CreateWindowExW(0x0800_0088, name.as_ptr(), name.as_ptr(), 0x8000_0000, 0, 0, w, h, 0, 0, instance, null_mut());
        assert!(hwnd != 0);
        round_corners(hwnd);
        frost(hwnd);
        show(hwnd, w, h, y);
        SetTimer(hwnd, 1, 100, null());

        let mut msg: Msg = zeroed();
        while GetMessageW(&mut msg, 0, 0, 0) > 0 {
            DispatchMessageW(&msg);
        }
    }
}
