// Where everything sits on the open island (440 x 340). Pure numbers, no drawing: the
// drawing, the hover stretch and the clicks all read the same rectangles from here.
//
// A page is a few hollows carved into the sheet (at most `MAX`), plus things that sit
// straight on the sheet (text, the music line, buttons). The hollows are the only things that
// move between pages and stretch on hover; `hollows` says where each one wants to be.

pub const SHEET: (f32, f32) = (440.0, 340.0);
pub const MAX: usize = 8;

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct R {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl R {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> R {
        R { x, y, w, h }
    }
    pub fn has(&self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }
    pub fn mid(&self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page {
    Balanced,
    Gaming,
    School,
    Create,
    Play,
}

/// What a page needs to know to place its hollows.
#[derive(Clone, Copy, Debug)]
pub struct Ctx {
    pub open: usize,    // which of the stretching hollows is open
    pub rows: usize,    // how many rows there are to show (School, Create), at least 1
    pub restart: bool,  // the restart reminder is up (Gaming)
    pub hours: usize,   // hours on, for the size of the restart reminder
}

impl Default for Ctx {
    fn default() -> Ctx {
        Ctx { open: 0, rows: 4, restart: false, hours: 0 }
    }
}

/// One hollow: where it is and how round.
pub type Hollow = (R, f32);

pub const LEFT: f32 = 12.0;
pub const WIDTH: f32 = 416.0;

/// A row of `n` hollows side by side; the open one is wide and the others share what is left.
fn side_by_side(y: f32, h: f32, n: usize, open: usize, gap: f32, closed: f32, round: f32) -> Vec<Hollow> {
    let wide = WIDTH - gap * (n as f32 - 1.0) - closed * (n as f32 - 1.0);
    let mut x = LEFT;
    (0..n)
        .map(|i| {
            let w = if i == open.min(n - 1) { wide } else { closed };
            let r = R::new(x, y, w, h);
            x += w + gap;
            (r, round)
        })
        .collect()
}

/// A stack of rows; the open one is tall and the others share what is left.
fn stacked(y: f32, n: usize, open: usize, gap: f32, closed: f32, tall: f32, round: f32) -> Vec<Hollow> {
    let mut y = y;
    (0..n)
        .map(|i| {
            let h = if n == 1 || i == open.min(n - 1) { tall } else { closed };
            let r = R::new(LEFT, y, WIDTH, h);
            y += h + gap;
            (r, round.min(h / 2.0))
        })
        .collect()
}

// ---- Balanced ----
pub const RECORD: R = R::new(18.0, 54.0, 112.0, 112.0);
pub const BALANCED_REEDS_Y: f32 = 216.0;
pub const BALANCED_REEDS_H: f32 = 76.0;

// ---- Gaming ----
pub const GAMING_REEDS_Y: f32 = 52.0;
pub const GAMING_REEDS_H: f32 = 198.0;
/// The restart reminder: one cell for every hour on, 24 to a row.
pub const RESTART_Y: f32 = 50.0;
pub const CELLS_PER_ROW: usize = 24;
pub const RESTART_SHORT_Y: f32 = 196.0;
pub const RESTART_SHORT_H: f32 = 58.0;

// ---- School ----
pub const DUE_Y: f32 = 52.0;
pub const DUE_CLOSED: f32 = 28.0;
pub const DUE_OPEN: f32 = 58.0;
pub const TIMER: R = R::new(12.0, 222.0, 204.0, 32.0);
pub const VERSE_SCHOOL: R = R::new(224.0, 222.0, 204.0, 32.0);

// ---- Create ----
pub const COUNTS_Y: f32 = 50.0;
pub const COUNT_W: f32 = 136.0;
pub const GITHUB_Y: f32 = 90.0;
pub const GITHUB_CLOSED: f32 = 22.0;
pub const GITHUB_OPEN: f32 = 42.0;
pub const CLAUDE_REED: R = R::new(224.0, 218.0, 204.0, 28.0);

/// The three counts on Create, straight on the sheet.
pub fn count(i: usize) -> R {
    R::new(LEFT + i as f32 * (COUNT_W + 4.0), COUNTS_Y, COUNT_W, 34.0)
}

/// The recent repositories on Create, straight on the sheet: line `i`.
pub fn repo(i: usize) -> R {
    R::new(16.0, 218.0 + i as f32 * 15.0, 200.0, 15.0)
}

/// The verse (Life Bible) on Balanced.
pub const VERSE: R = R::new(12.0, 174.0, 416.0, 38.0);

/// How many hollows at the front of the list stretch when the mouse rests on them.
pub fn stretching(page: Page, ctx: &Ctx) -> std::ops::Range<usize> {
    match page {
        Page::Balanced => 1..4,
        Page::Gaming => 0..3,
        Page::School => 0..ctx.rows.clamp(1, 4),
        Page::Create => 0..ctx.rows.clamp(1, 4),
        Page::Play => 0..0,
    }
}

/// Where the hollows of a page want to be. Index meanings:
/// Balanced: 0 record, 1..=3 reeds (Claude or memory, processor, battery).
/// Gaming: 0..=2 reeds (processor, graphics, memory), 3 the restart reminder when it is up.
/// School: 0..n the due rows, then the timer.
/// Create: 0..n the GitHub rows, then the Claude reed.
pub fn hollows(page: Page, ctx: &Ctx) -> Vec<Hollow> {
    match page {
        Page::Balanced => {
            let mut all = vec![(RECORD, 56.0)];
            let open = ctx.open.clamp(1, 3) - 1;
            all.extend(side_by_side(BALANCED_REEDS_Y, BALANCED_REEDS_H, 3, open, 10.0, 100.0, 22.0));
            all
        }
        Page::Gaming => {
            let (y, h) = if ctx.restart { let y = restart_box(ctx.hours).bottom() + 8.0; (y, (RESTART_SHORT_Y + RESTART_SHORT_H - y).max(RESTART_SHORT_H)) } else { (GAMING_REEDS_Y, GAMING_REEDS_H) };
            let mut all = side_by_side(y, h, 3, ctx.open.min(2), 8.0, 88.0, 22.0);
            if ctx.restart {
                all.push((restart_box(ctx.hours), 22.0));
            }
            all
        }
        Page::School => {
            let n = ctx.rows.clamp(1, 4);
            let mut all = stacked(DUE_Y, n, ctx.open, 6.0, DUE_CLOSED, DUE_OPEN, 14.0);
            all.push((TIMER, 16.0));
            all
        }
        Page::Create => {
            let n = ctx.rows.clamp(1, 4);
            let mut all = stacked(GITHUB_Y, n, ctx.open, 3.0, GITHUB_CLOSED, GITHUB_OPEN, 12.0);
            all.push((CLAUDE_REED, 14.0));
            all
        }
        Page::Play => vec![(R::new(60.0, 70.0, 320.0, 96.0), 48.0)],
    }
}

/// The restart reminder's hollow: tall enough for the hours it shows (at most three rows).
pub fn restart_box(hours: usize) -> R {
    R::new(LEFT, RESTART_Y, WIDTH, restart_height(hours))
}

pub fn restart_rows(hours: usize) -> usize {
    hours.div_ceil(CELLS_PER_ROW).clamp(1, 3)
}

fn restart_height(hours: usize) -> f32 {
    // the words on top take 62, each row of cells 16
    (62.0 + 16.0 * restart_rows(hours) as f32).min(138.0)
}

// ---- the music, straight on the sheet ----

/// Where the music's parts sit on a page. Balanced has the record; the others a line at the bottom.
pub struct Music {
    pub art: Option<R>,    // the picture, a rounded square (None: the record has it)
    pub text_x: f32,
    pub title_y: f32,
    pub artist_y: f32,
    pub room: f32,
    pub seek: (f32, f32, f32), // from, to, y
    pub previous: (f32, f32, f32), // x, y, radius
    pub play: (f32, f32, f32),
    pub next: (f32, f32, f32),
    pub times: bool,       // the times under the seek line
}

pub fn music(page: Page) -> Music {
    match page {
        Page::Balanced => Music {
            art: None,
            text_x: 148.0,
            title_y: 76.0,
            artist_y: 96.0,
            room: 276.0,
            seek: (148.0, 424.0, 150.0),
            previous: (162.0, 124.0, 13.0),
            play: (198.0, 124.0, 16.0),
            next: (234.0, 124.0, 13.0),
            times: true,
        },
        _ => Music {
            art: Some(R::new(14.0, 263.0, 28.0, 28.0)),
            text_x: 52.0,
            title_y: 270.0,
            artist_y: 284.0,
            room: 262.0,
            seek: (14.0, 426.0, 259.0),
            previous: (336.0, 277.0, 11.0),
            play: (368.0, 277.0, 13.0),
            next: (400.0, 277.0, 11.0),
            times: false,
        },
    }
}

// ---- the moving hollows ----

/// The hollows as they are right now: each springs toward where its page wants it, so a page
/// change reshapes them and a hover stretches one and makes its neighbours give way.
pub struct Pool {
    cur: [[f32; 4]; MAX],
    vel: [[f32; 4]; MAX],
    goal: [[f32; 4]; MAX],
    round: [f32; MAX],
    live: [bool; MAX],
}

const SPRING: f32 = 420.0;

impl Default for Pool {
    fn default() -> Pool {
        Pool { cur: [[0.0; 4]; MAX], vel: [[0.0; 4]; MAX], goal: [[0.0; 4]; MAX], round: [0.0; MAX], live: [false; MAX] }
    }
}

impl Pool {
    pub fn set_goals(&mut self, wanted: &[Hollow]) {
        for i in 0..MAX {
            match wanted.get(i) {
                Some((r, round)) => {
                    if !self.live[i] {
                        // a new hollow grows out of its own middle
                        let (mx, my) = r.mid();
                        self.cur[i] = [mx, my, 0.0, 0.0];
                        self.vel[i] = [0.0; 4];
                    }
                    self.live[i] = true;
                    self.goal[i] = [r.x, r.y, r.w, r.h];
                    self.round[i] = *round;
                }
                None => {
                    // one that is no longer wanted folds into its own middle
                    let c = self.cur[i];
                    self.live[i] = false;
                    self.goal[i] = [c[0] + c[2] / 2.0, c[1] + c[3] / 2.0, 0.0, 0.0];
                }
            }
        }
    }

    /// Moves everything on. True while anything is still moving.
    pub fn step(&mut self, dt: f32) -> bool {
        let damping = 2.0 * SPRING.sqrt() * 0.8;
        let steps = ((dt / 0.004).ceil() as usize).clamp(1, 24);
        let h = dt.min(0.1) / steps as f32;
        let mut moving = false;
        for i in 0..MAX {
            for k in 0..4 {
                for _ in 0..steps {
                    let pull = SPRING * (self.goal[i][k] - self.cur[i][k]) - damping * self.vel[i][k];
                    self.vel[i][k] += pull * h;
                    self.cur[i][k] += self.vel[i][k] * h;
                }
                if (self.goal[i][k] - self.cur[i][k]).abs() < 0.05 && self.vel[i][k].abs() < 0.5 {
                    self.cur[i][k] = self.goal[i][k];
                    self.vel[i][k] = 0.0;
                } else {
                    moving = true;
                }
            }
        }
        moving
    }

    /// Everything where it wants to be, at once (the pictures).
    pub fn settle(&mut self) {
        self.cur = self.goal;
        self.vel = [[0.0; 4]; MAX];
    }

    /// Folded away, for when the island closes.
    pub fn collapse(&mut self) {
        *self = Pool::default();
    }

    /// Where hollow `i` is right now, if it has any size.
    pub fn at(&self, i: usize) -> Option<(R, f32)> {
        let c = self.cur.get(i)?;
        (c[2] >= 1.0 && c[3] >= 1.0).then(|| (R::new(c[0], c[1], c[2], c[3]), self.round[i]))
    }
}

// ---- the footer ----

pub const FOOTER_Y: f32 = 314.0;
pub const VOLUME_X: f32 = 40.0;
pub const VOLUME_W: f32 = 56.0;
/// The page switch: the middle of page `i` of `n`.
pub fn switch_x(i: usize, n: usize) -> f32 {
    164.0 + 96.0 / (n.max(2) - 1) as f32 * i as f32
}
pub const MASCOT_X: f32 = 300.0;
pub const WORDS_RIGHT: f32 = 424.0;
pub const WORDS_LEFT: f32 = 316.0;

#[cfg(test)]
mod tests {
    use super::*;

    fn pages() -> Vec<Page> {
        vec![Page::Balanced, Page::Gaming, Page::School, Page::Create, Page::Play]
    }

    fn every_context() -> Vec<Ctx> {
        let mut all = Vec::new();
        for open in 0..4 {
            for rows in 1..=4 {
                for restart in [false, true] {
                    for hours in [0, 9, 24, 25, 48, 49, 200] {
                        all.push(Ctx { open, rows, restart, hours });
                    }
                }
            }
        }
        all
    }

    #[test]
    fn hollows_stay_on_the_sheet_and_apart() {
        for page in pages() {
            for ctx in every_context() {
                let all = hollows(page, &ctx);
                assert!(all.len() <= MAX, "{page:?} has too many hollows");
                for (i, (a, _)) in all.iter().enumerate() {
                    assert!(a.x >= 0.0 && a.y >= 46.0 && a.right() <= SHEET.0 && a.bottom() <= 296.0, "{page:?} {ctx:?} hollow {i} is off the sheet: {a:?}");
                    for (j, (b, _)) in all.iter().enumerate().skip(i + 1) {
                        let apart = a.right() <= b.x + 0.01 || b.right() <= a.x + 0.01 || a.bottom() <= b.y + 0.01 || b.bottom() <= a.y + 0.01;
                        assert!(apart, "{page:?} {ctx:?} hollows {i} and {j} overlap: {a:?} {b:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_music_stays_inside_the_sheet() {
        for page in pages() {
            let m = music(page);
            for (x, y, r) in [m.previous, m.play, m.next] {
                assert!(x - r >= 0.0 && x + r <= SHEET.0 && y - r >= 46.0 && y + r <= 296.0, "{page:?}");
            }
            assert!(m.seek.0 >= 0.0 && m.seek.1 <= SHEET.0);
            assert!(m.text_x + m.room <= m.previous.0 - m.previous.2 + 1.0 || page == Page::Balanced);
        }
    }

    #[test]
    fn the_footer_has_room() {
        for n in [4, 5] {
            let last = switch_x(n - 1, n);
            assert!(last + 18.0 < MASCOT_X - 10.0);
        }
        assert!(switch_x(0, 4) - 18.0 > VOLUME_X + VOLUME_W + 38.0);
    }
}
