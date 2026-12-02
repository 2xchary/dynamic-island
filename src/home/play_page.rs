// ---- the Play page: the emulator and the controllers ----

use super::*;

const DRIVE_Y: f32 = 48.0;
const DRIVE_H: f32 = 66.0;
const PADS_Y: f32 = 122.0;
const PADS_H: f32 = 172.0;
const MINE_Y: f32 = PADS_Y + 26.0;
const MINE_H: f32 = 48.0;
const PAD_ROW: f32 = 24.0;

fn pad_row_y(i: usize) -> f32 {
    PADS_Y + 92.0 + i as f32 * PAD_ROW
}

pub fn play(c: &mut Canvas, state: &State, base: f32) {
    let e = &state.emu;
    let accent = state.preset.accent();

    // the drive: where the emulator is, and a click starts it
    enter(c, state, base, 1);
    let found = e.drive.as_ref();
    let hover = if found.is_some() { lit(state, 12.0, DRIVE_Y, 416.0, DRIVE_H) } else { 0.0 };
    c.hollow(12.0, DRIVE_Y, 416.0, DRIVE_H, 18.0);
    c.rect(12.0, DRIVE_Y, 416.0, DRIVE_H, 18.0, WHITE, 0.06 * hover);
    let mid = DRIVE_Y + DRIVE_H / 2.0;
    drive_glyph(c, 44.0, mid, if found.is_some() { accent } else { WHITE }, found.is_some());
    let (title, words) = match found {
        Some(d) => {
            let place = if d.label.is_empty() { format!("Drive {}:", d.letter) } else { format!("{} ({}:)", d.label, d.letter) };
            let words = match (&d.exe, e.starting()) {
                (Some(_), true) => format!("{place}, starting\u{2026}"),
                (Some(_), false) => format!("{place}, click to play"),
                (None, _) => format!("{place}, run from source, click to open it"),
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
    // no card: only the controller rows are carved in
    c.text(26.0, PADS_Y + 14.0, 11.0, 600, 0.7, 0, "Controllers");
    let count = match e.pads.len() {
        0 => "none plugged in".to_string(),
        n => format!("{n} connected"),
    };
    c.text(414.0, PADS_Y + 14.0, 11.0, 400, 0.55, 2, &count);

    let my = e.my_pad();
    let my_mid = MINE_Y + MINE_H / 2.0;
    let missing = my.is_none() && (e.has_mine() || e.pads.is_empty());
    let hover = if missing { lit(state, 18.0, MINE_Y, 404.0, MINE_H) } else { 0.0 };
    c.hollow(18.0, MINE_Y, 404.0, MINE_H, 14.0);
    c.rect(18.0, MINE_Y, 404.0, MINE_H, 14.0, WHITE, 0.06 * hover);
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
            (p.name.clone(), parts.join(", "), None)
        }
        // its dongle is plugged in with nothing on it: the controller only needs turning on
        (None, Some(name)) if !e.receivers.is_empty() => (name.to_string(), format!("{} plugged in, turn your controller on", e.receivers[0]), Some(YELLOW)),
        (None, Some(name)) => (
            name.to_string(),
            "Not connected, press its home button, or click for Bluetooth".into(),
            Some(YELLOW),
        ),
        (None, None) if e.pads.is_empty() && !e.receivers.is_empty() => ("No controller yet".into(), format!("{} plugged in, turn your controller on", e.receivers[0]), None),
        (None, None) if e.pads.is_empty() => ("No controller yet".into(), "Turn yours on or plug it in, click for Bluetooth".into(), None),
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
    let heading = if !e.has_mine() { "Plugged in" } else { "More players" };
    if !(others.is_empty() && !e.has_mine()) {
        c.text(26.0, PADS_Y + 86.0, 11.0, 600, 0.6, 0, heading);
    }
    if others.is_empty() {
        let words = if e.has_mine() { "No other controllers, connect one for player 2" } else { "" };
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
pub fn play_click(state: &mut State, x: f32, y: f32) -> Option<Command> {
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
