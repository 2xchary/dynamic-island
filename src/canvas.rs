// A small drawing surface: smooth shapes and text on a see-through picture.
// All coordinates given to it are in screen-independent units; it applies the screen scaling.

use crate::media::Art;
use crate::win::*;
use std::mem::{size_of, zeroed};
use std::ptr::null_mut;

pub type Rgb = (u8, u8, u8);
pub const WHITE: Rgb = (255, 255, 255);

struct Bitmap { dc: Handle, bitmap: Handle, old: Handle, bits: *mut u32, len: usize, w: i32, h: i32 }

impl Bitmap {
    fn new(w: i32, h: i32) -> Bitmap {
        unsafe {
            let header = BitmapHeader { size: size_of::<BitmapHeader>() as u32, width: w, height: -h, planes: 1, bits: 32, ..zeroed() };
            let dc = CreateCompatibleDC(0);
            let mut bits: *mut u32 = null_mut();
            let bitmap = CreateDIBSection(dc, &header, 0, &mut bits, 0, 0);
            assert!(bitmap != 0 && !bits.is_null());
            let old = SelectObject(dc, bitmap);
            Bitmap { dc, bitmap, old, bits, len: (w * h) as usize, w, h }
        }
    }
    fn pixels(&mut self) -> &mut [u32] {
        unsafe { std::slice::from_raw_parts_mut(self.bits, self.len) }
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

pub struct Canvas {
    picture: Bitmap,
    // text is drawn here first; its brightness becomes the opacity. It only has to hold
    // one piece of text at a time, so it grows to the largest one instead of matching the picture.
    mask: Bitmap,
    pub w: i32,
    pub h: i32,
    pub scale: f32,
    pub shift_x: f32, // moves everything sideways (used while opening)
    pub fade: f32,    // multiplies every opacity
    pub shift_y: f32, // moves everything down (cards sliding in)
    pub ink: Rgb,     // the colour text is drawn in
    pub light: bool,  // light theme: greys are flipped and colours deepened (see `themed`)
    pub mono: bool,   // text in letters of one width, for commands
    raw: bool,        // draw colours exactly as given, for the light theme's white glass
}

/// The drawing is written for the dark theme. In the light one every grey turns into its
/// opposite (white text becomes near-black, a white wash becomes a dark one) and colours
/// are deepened so they still read on a pale background.
fn themed(rgb: Rgb, light: bool) -> Rgb {
    if !light {
        return rgb;
    }
    let (r, g, b) = rgb;
    if r.max(g).max(b) - r.min(g).min(b) <= 8 {
        // white turns into a soft near-black rather than pure black
        let flip = |v: u8, floor: u8| (255 - v).max(floor);
        return (flip(r, 22), flip(g, 22), flip(b, 26));
    }
    let deep = |v: u8| (v as f32 * 0.72) as u8;
    (deep(r), deep(g), deep(b))
}

/// Lays a colour over one pixel. Pixels are stored premultiplied.
fn blend(pixel: &mut u32, rgb: Rgb, alpha: f32) {
    let old = pixel.to_le_bytes(); // blue, green, red, alpha
    let keep = 1.0 - alpha;
    let mix = |new: u8, old: u8| (new as f32 * alpha + old as f32 * keep + 0.5) as u8;
    *pixel = u32::from_le_bytes([mix(rgb.2, old[0]), mix(rgb.1, old[1]), mix(rgb.0, old[2]), mix(255, old[3])]);
}

fn round_box(px: f32, py: f32, x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
    let qx = (px - (x + w / 2.0)).abs() - (w / 2.0 - r);
    let qy = (py - (y + h / 2.0)).abs() - (h / 2.0 - r);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

impl Canvas {
    pub fn new(w: i32, h: i32, scale: f32) -> Canvas {
        Canvas { picture: Bitmap::new(w, h), mask: Bitmap::new(64, 64), w, h, scale, shift_x: 0.0, fade: 1.0, shift_y: 0.0, ink: WHITE, light: false, mono: false, raw: false }
    }

    pub fn dc(&self) -> Handle {
        self.picture.dc
    }

    /// Writes the picture to a .bmp file over a plain colour (used for testing; it works
    /// even when the screen cannot be photographed). The real frost is not in it.
    pub fn save(&mut self, path: &str, behind: Rgb) -> std::io::Result<()> {
        let size = (self.w * self.h * 4) as u32;
        let mut file = b"BM".to_vec();
        for part in [54 + size, 0, 54, 40, self.w as u32, (-self.h) as u32, 1 | 32 << 16, 0, size, 0, 0, 0, 0] {
            file.extend_from_slice(&part.to_le_bytes());
        }
        for pixel in self.picture.pixels().iter() {
            let [b, g, r, a] = pixel.to_le_bytes();
            let keep = 1.0 - a as f32 / 255.0;
            let mix = |top: u8, under: u8| (top as f32 + under as f32 * keep).min(255.0) as u8;
            file.extend_from_slice(&[mix(b, behind.2), mix(g, behind.1), mix(r, behind.0), 255]);
        }
        std::fs::write(path, file)
    }

    /// Fills the whole picture with one grey (0 black .. 1 white) at the given strength.
    pub fn clear(&mut self, (grey, alpha): (f32, f32)) {
        let a = (alpha * 255.0 + 0.5) as u8;
        let v = (grey * alpha * 255.0 + 0.5) as u8; // premultiplied
        self.picture.pixels().fill(u32::from_le_bytes([v, v, v, a]));
    }

    /// Fills a shape given by its signed distance (negative inside), within a bounding box.
    fn shape(&mut self, bx: f32, by: f32, bw: f32, bh: f32, rgb: Rgb, alpha: f32, distance: impl Fn(f32, f32) -> f32) {
        let alpha = alpha * self.fade;
        if alpha <= 0.0 {
            return;
        }
        let rgb = if self.raw { rgb } else { themed(rgb, self.light) };
        let s = self.scale;
        let x0 =(((bx + self.shift_x) * s) as i32 - 1).max(0);
        let x1 = (((bx + bw + self.shift_x) * s) as i32 + 2).min(self.w);
        let y0 = (((by + self.shift_y) * s) as i32 - 1).max(0);
        let y1 = (((by + bh + self.shift_y) * s) as i32 + 2).min(self.h);
        let (w, shift, down) = (self.w, self.shift_x, self.shift_y);
        let pixels = self.picture.pixels();
        for y in y0..y1 {
            for x in x0..x1 {
                let lx = (x as f32 + 0.5) / s - shift;
                let ly = (y as f32 + 0.5) / s - down;
                let coverage = (0.5 - distance(lx, ly) * s).clamp(0.0, 1.0);
                if coverage > 0.0 {
                    blend(&mut pixels[(y * w + x) as usize], rgb, coverage * alpha);
                }
            }
        }
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, rgb: Rgb, alpha: f32) {
        self.shape(x, y, w, h, rgb, alpha, |px, py| round_box(px, py, x, y, w, h, r));
    }

    /// A frosted glass tile: faint fill, a thin edge, and a brighter top rim like light on glass.
    pub fn tile(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.glass(x, y, w, h, 16.0);
    }

    /// Any rounded glass shape (tiles, the page switch).
    pub fn glass(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        self.glass_lit(x, y, w, h, r, 0.0);
    }

    /// Glass that brightens by `lit` (0..1) while the mouse is over it.
    pub fn glass_lit(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, lit: f32) {
        if self.light {
            // light theme: milky white panes with a faint dark edge
            self.raw = true;
            self.rect(x, y, w, h, r, WHITE, 0.38 + 0.2 * lit);
            self.raw = false;
            self.outline(x, y, w, h, r, WHITE, 0.10 + 0.08 * lit);
            return;
        }
        self.rect(x, y, w, h, r, WHITE, 0.045 + 0.06 * lit);
        self.outline(x, y, w, h, r, WHITE, 0.11 + 0.10 * lit);
        // the upper rim catches more light, fading out downwards
        self.shape(x, y, w, r + 2.0, WHITE, 0.12, move |px, py| {
            let edge = (round_box(px, py, x, y, w, h, r) + 0.4).abs() - 0.4;
            if py < y + r { edge + (py - y) / r } else { 1.0 }
        });
    }

    /// A hollow carved into the sheet: a flat darker tone, a crisp 1px dark edge along the
    /// top and a 1px light one along the bottom. Nothing soft: no gradient, glow or shadow.
    pub fn hollow(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        if w < 2.0 || h < 2.0 {
            return;
        }
        let r = r.min(w / 2.0).min(h / 2.0);
        let (dark, fill, top, bottom) = if self.light { ((24, 24, 44), 0.07, 0.20, 0.8) } else { ((0, 0, 0), 0.26, 0.5, 0.12) };
        self.raw = true;
        self.rect(x, y, w, h, r, dark, fill);
        let half = h / 2.0;
        self.shape(x, y, w, h, dark, top, move |px, py| {
            let edge = (round_box(px, py, x, y, w, h, r) + 0.5).abs() - 0.5;
            edge + ((py - y) / half).max(0.0)
        });
        self.shape(x, y, w, h, WHITE, bottom, move |px, py| {
            let edge = (round_box(px, py, x, y, w, h, r) + 0.5).abs() - 0.5;
            edge + ((y + h - py) / half).max(0.0)
        });
        self.raw = false;
    }

    /// A level in a hollow: a flat fill (about a quarter strength) with a solid 2px line at
    /// its edge, clipped to the hollow's shape. `part` 0..1; `up` fills from the bottom,
    /// otherwise from the left.
    pub fn level(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, part: f32, up: bool, rgb: Rgb, alpha: f32) {
        self.level_from(x, y, w, h, r, part, up, rgb, alpha, f32::MIN);
    }

    /// Like `level`, but the edge line starts at `from` (so it can stop short of text): for a level
    /// that rises, at that x; for one that fills sideways, at that y.
    pub fn level_from(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, part: f32, up: bool, rgb: Rgb, alpha: f32, from: f32) {
        let part = part.clamp(0.0, 1.0);
        if part <= 0.003 || w < 2.0 || h < 2.0 {
            return;
        }
        let r = r.min(w / 2.0).min(h / 2.0);
        let line = if up { y + h * (1.0 - part) } else { x + w * part };
        let along = move |px: f32, py: f32| if up { line - py } else { px - line };
        self.shape(x, y, w, h, rgb, 0.26 * alpha, move |px, py| round_box(px, py, x, y, w, h, r).max(along(px, py)));
        self.shape(x, y, w, h, rgb, 0.9 * alpha, move |px, py| round_box(px, py, x, y, w, h, r).max(along(px, py).abs() - 1.0).max(if up { from - px } else { from - py }));
    }

    /// A hairline around a rounded box.
    pub fn outline(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, rgb: Rgb, alpha: f32) {
        self.shape(x, y, w, h, rgb, alpha, move |px, py| (round_box(px, py, x, y, w, h, r) + 0.4).abs() - 0.4);
    }

    /// A moon: a disc with a smaller one bitten out of its upper right.
    pub fn crescent(&mut self, cx: f32, cy: f32, r: f32, rgb: Rgb, alpha: f32) {
        let (bx, by, br) = (cx + r * 0.5, cy - r * 0.4, r * 0.8);
        self.shape(cx - r, cy - r, r * 2.0, r * 2.0, rgb, alpha, |px, py| ((px - cx).hypot(py - cy) - r).max(br - (px - bx).hypot(py - by)));
    }

    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, rgb: Rgb, alpha: f32) {
        self.shape(cx - r, cy - r, r * 2.0, r * 2.0, rgb, alpha, |px, py| (px - cx).hypot(py - cy) - r);
    }

    /// A progress ring, filled clockwise from the top.
    pub fn ring(&mut self, cx: f32, cy: f32, r: f32, thick: f32, part: f32, rgb: Rgb, alpha: f32) {
        let band = move |px: f32, py: f32| ((px - cx).hypot(py - cy) - r).abs() - thick / 2.0;
        let (bx, size) = (r + thick, (r + thick) * 2.0);
        self.shape(cx - bx, cy - bx, size, size, WHITE, 0.12, band);
        self.shape(cx - bx, cy - bx, size, size, rgb, alpha, move |px, py| {
            let turn = (px - cx).atan2(cy - py) / std::f32::consts::TAU;
            if (turn + 1.0) % 1.0 <= part { band(px, py) } else { 1.0 }
        });
    }

    pub fn line(&mut self, a: (f32, f32), b: (f32, f32), thick: f32, rgb: Rgb, alpha: f32) {
        let r = thick / 2.0;
        let (x, y) = (a.0.min(b.0) - r, a.1.min(b.1) - r);
        let (w, h) = ((a.0 - b.0).abs() + thick, (a.1 - b.1).abs() + thick);
        self.shape(x, y, w, h, rgb, alpha, move |px, py| {
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let t = (((px - a.0) * dx + (py - a.1) * dy) / (dx * dx + dy * dy).max(0.0001)).clamp(0.0, 1.0);
            (px - a.0 - dx * t).hypot(py - a.1 - dy * t) - r
        });
    }

    pub fn triangle(&mut self, p: [(f32, f32); 3], rgb: Rgb, alpha: f32) {
        let x = p.iter().map(|q| q.0).fold(f32::MAX, f32::min);
        let y = p.iter().map(|q| q.1).fold(f32::MAX, f32::min);
        let w = p.iter().map(|q| q.0).fold(f32::MIN, f32::max) - x;
        let h = p.iter().map(|q| q.1).fold(f32::MIN, f32::max) - y;
        let area = (p[1].0 - p[0].0) * (p[2].1 - p[0].1) - (p[1].1 - p[0].1) * (p[2].0 - p[0].0);
        let turn = area.signum();
        self.shape(x, y, w, h, rgb, alpha, move |px, py| {
            let mut worst = f32::MIN;
            for i in 0..3 {
                let (a, b) = (p[i], p[(i + 1) % 3]);
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                worst = worst.max(turn * (dy * (px - a.0) - dx * (py - a.1)) / dx.hypot(dy));
            }
            worst
        });
    }

    /// How wide a piece of text would be.
    pub fn width(&self, size: f32, weight: i32, text: &str) -> f32 {
        let chars = wide(text);
        unsafe {
            let face = wide(if self.mono { "Consolas" } else { "Segoe UI" });
            let font = CreateFontW(-(size * self.scale).round() as i32, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 4, 0, face.as_ptr());
            let previous = SelectObject(self.mask.dc, font);
            let mut extent: Size = zeroed();
            GetTextExtentPoint32W(self.mask.dc, chars.as_ptr(), chars.len() as i32 - 1, &mut extent);
            SelectObject(self.mask.dc, previous);
            DeleteObject(font);
            extent.cx as f32 / self.scale
        }
    }

    /// Left-aligned text that is cut off with "..." if wider than ``room``.
    pub fn text_in(&mut self, x: f32, y: f32, size: f32, weight: i32, alpha: f32, room: f32, text: &str) {
        if alpha * self.fade <= 0.0 {
            return;
        }
        if self.width(size, weight, text) <= room {
            return self.text(x, y, size, weight, alpha, 0, text);
        }
        let mut cut: String = text.chars().take(80).collect();
        while !cut.is_empty() && self.width(size, weight, &format!("{}\u{2026}", cut.trim_end())) > room {
            cut.pop();
        }
        self.text(x, y, size, weight, alpha, 0, &format!("{}\u{2026}", cut.trim_end()));
    }

    /// The middle square of a picture, drawn with rounded corners.
    pub fn picture(&mut self, x: f32, y: f32, side: f32, r: f32, art: &Art) {
        let alpha = self.fade;
        if alpha <= 0.0 {
            return;
        }
        let s = self.scale;
        let crop = art.w.min(art.h) as f32;
        let (left, top) = ((art.w as f32 - crop) / 2.0, (art.h as f32 - crop) / 2.0);
        let x0 = (((x + self.shift_x) * s) as i32).max(0);
        let x1 = (((x + side + self.shift_x) * s) as i32 + 1).min(self.w);
        let y0 = (((y + self.shift_y) * s) as i32).max(0);
        let y1 = (((y + side + self.shift_y) * s) as i32 + 1).min(self.h);
        let (w, shift, down) = (self.w, self.shift_x, self.shift_y);
        let pixels = self.picture.pixels();
        for py in y0..y1 {
            for px in x0..x1 {
                let lx = (px as f32 + 0.5) / s - shift;
                let ly = (py as f32 + 0.5) / s - down;
                let cover = (0.5 - round_box(lx, ly, x, y, side, side, r) * s).clamp(0.0, 1.0) * alpha;
                if cover <= 0.0 {
                    continue;
                }
                // blend the four nearest picture pixels
                let u = (left + (lx - x) / side * crop - 0.5).clamp(0.0, (art.w - 1) as f32);
                let v = (top + (ly - y) / side * crop - 0.5).clamp(0.0, (art.h - 1) as f32);
                let (u0, v0) = (u as usize, v as usize);
                let (u1, v1) = ((u0 + 1).min(art.w - 1), (v0 + 1).min(art.h - 1));
                let (fu, fv) = (u - u0 as f32, v - v0 as f32);
                let at = |i: usize, j: usize| art.pixels[j * art.w + i].to_le_bytes();
                let (a, b, c, d) = (at(u0, v0), at(u1, v0), at(u0, v1), at(u1, v1));
                let mut new = [0f32; 4];
                for k in 0..4 {
                    let upper = a[k] as f32 * (1.0 - fu) + b[k] as f32 * fu;
                    let lower = c[k] as f32 * (1.0 - fu) + d[k] as f32 * fu;
                    new[k] = upper * (1.0 - fv) + lower * fv;
                }
                let pixel = &mut pixels[(py * w + px) as usize];
                let old = pixel.to_le_bytes();
                let keep = 1.0 - new[3] / 255.0 * cover;
                let mix = |k: usize| (new[k] * cover + old[k] as f32 * keep + 0.5).min(255.0) as u8;
                *pixel = u32::from_le_bytes([mix(0), mix(1), mix(2), mix(3)]);
            }
        }
    }

    /// Text. `align`: 0 = starts at x, 1 = centred on x, 2 = ends at x. `y` is the middle line.
    pub fn text(&mut self, x: f32, y: f32, size: f32, weight: i32, alpha: f32, align: u8, text: &str) {
        let alpha = alpha * self.fade;
        if alpha <= 0.0 {
            return;
        }
        let s = self.scale;
        let chars = wide(text);
        let len = chars.len() as i32 - 1;
        let (w, h, ink) = (self.w, self.h, themed(self.ink, self.light));
        unsafe {
            let face = wide(if self.mono { "Consolas" } else { "Segoe UI" });
            let font = CreateFontW(-(size * s).round() as i32, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 4, 0, face.as_ptr());
            let mut previous = SelectObject(self.mask.dc, font);
            let mut extent: Size = zeroed();
            GetTextExtentPoint32W(self.mask.dc, chars.as_ptr(), len, &mut extent);
            let mut left = ((x + self.shift_x) * s) as i32;
            left -= match align { 1 => extent.cx / 2, 2 => extent.cx, _ => 0 };
            let top = ((y + self.shift_y) * s) as i32 - extent.cy / 2;
            let (x0, x1) = (left.max(0), (left + extent.cx + 2).min(w));
            let (y0, y1) = (top.max(0), (top + extent.cy).min(h));
            if x0 < x1 && y0 < y1 {
                // only the part that lands on the picture is needed: its corner is (x0, y0)
                let (need_w, need_h) = (x1 - x0, y1 - y0);
                GdiFlush();
                if need_w > self.mask.w || need_h > self.mask.h {
                    let (grown_w, grown_h) = (need_w.max(self.mask.w), need_h.max(self.mask.h));
                    SelectObject(self.mask.dc, previous);
                    self.mask = Bitmap::new(grown_w, grown_h);
                    previous = SelectObject(self.mask.dc, font);
                }
                SetBkMode(self.mask.dc, 1);
                SetTextColor(self.mask.dc, 0x00FF_FFFF);
                let stride = self.mask.w;
                for row in 0..need_h {
                    self.mask.pixels()[(row * stride) as usize..(row * stride + need_w) as usize].fill(0);
                }
                TextOutW(self.mask.dc, left - x0, top - y0, chars.as_ptr(), len);
                GdiFlush();
                for row in y0..y1 {
                    for col in x0..x1 {
                        let coverage = ((self.mask.pixels()[((row - y0) * stride + col - x0) as usize] >> 8) & 0xFF) as f32 / 255.0;
                        if coverage > 0.0 {
                            blend(&mut self.picture.pixels()[(row * w + col) as usize], ink, coverage * alpha);
                        }
                    }
                }
            }
            SelectObject(self.mask.dc, previous);
            DeleteObject(font);
        }
    }
}
