//! The dock uses ten small rasterized vector tiles. The static background and
//! tiles survive a whole hover gesture, so only transforms change each frame.
use crate::art::Canvas;
use std::f32::consts::TAU;
use std::sync::OnceLock;
use tiny_skia::{
    Color, FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Paint, Path, PathBuilder,
    Pixmap, Point, SpreadMode, Stroke, Transform,
};

pub const W: i32 = 672;
pub const H: i32 = 132;
pub const APPS: &[&str] = &[
    "Files", "Search", "Browser", "Mail", "Photos", "Music", "Terminal", "Store", "Settings",
    "Trash",
];
const PITCH: f32 = 54.;
const GAP: f32 = 14.;
const LEFT: f32 = (W as f32 - PITCH * APPS.len() as f32 - GAP) / 2.;
const TOP: i32 = 62;
const BOTTOM: f32 = 118.;

fn center(i: usize) -> f32 {
    LEFT + (i as f32 + 0.5) * PITCH + if i + 1 == APPS.len() { GAP } else { 0. }
}

pub fn hit(x: i32, y: i32) -> Option<usize> {
    if !(TOP..H).contains(&y) {
        return None;
    }
    let x = x as f32;
    (0..APPS.len()).find(|&i| (center(i) - PITCH * 0.5..center(i) + PITCH * 0.5).contains(&x))
}

#[derive(Clone, Copy)]
struct Tile {
    x: f32,
    y: f32,
    size: f32,
}

// Shift neighbors away from the pointer, tapering towards the ends. A stable
// set of horizontal hit zones prevents oscillation as icons move underneath.
fn layout(i: usize, mouse: Option<f32>, strength: f32) -> Tile {
    let home = center(i);
    let t = if mouse.is_some() {
        strength.clamp(0., 1.)
    } else {
        0.
    };
    let d = (home - mouse.unwrap_or(home)) / PITCH;
    let weight = (-0.76 * d * d).exp() * t;
    let offset = 31. * (d * 0.86).tanh() / (1. + 0.061 * d * d);
    let size = 45. + 25. * weight;
    Tile {
        x: home + offset * t,
        y: BOTTOM - size - 4. * weight,
        size,
    }
}

/// Accept the lifted portion of a magnified tile as well as its resting slot.
pub fn hit_hover(x: i32, y: i32, mouse: Option<f32>, strength: f32) -> Option<usize> {
    hit(x, y).or_else(|| {
        (0..APPS.len()).find(|&i| {
            let tile = layout(i, mouse, strength);
            (x as f32 - tile.x).abs() <= tile.size / 2.
                && (tile.y..=tile.y + tile.size).contains(&(y as f32))
        })
    })
}

pub fn base(c: &mut Canvas) {
    c.glass(LEFT - 12., TOP as f32, W as f32 - 2. * LEFT + 24., 69., 24.);
}

pub fn draw(c: &mut Canvas, mouse: Option<f32>, strength: f32, running: &[bool]) {
    static ATLAS: OnceLock<[Pixmap; APPS.len()]> = OnceLock::new();
    let atlas = ATLAS.get_or_init(|| std::array::from_fn(icon));
    let sx = c.pix.width() as f32 / W as f32;
    let sy = c.pix.height() as f32 / H as f32;
    let tiles: [Tile; APPS.len()] = std::array::from_fn(|i| layout(i, mouse, strength));
    let last = tiles.len() - 1;
    let divider = (tiles[last - 1].x + tiles[last - 1].size / 2. + tiles[last].x
        - tiles[last].size / 2.)
        / 2.;
    c.line(divider, 76., divider, 117., 1., 0xffffff56);
    for (i, &tile) in tiles.iter().enumerate() {
        let k = tile.size / 56.;
        blit(
            &mut c.pix,
            &atlas[i],
            (tile.x - 32. * k) * sx,
            (tile.y - 4. * k) * sy,
            k * sx / DENSITY,
            k * sy / DENSITY,
        );
        if running.get(i).copied().unwrap_or(false) {
            c.rect(tile.x - 2., 122., 4., 4., 2., 0xffffffe8);
        }
    }
    if let Some(i) = mouse.and_then(|x| hit(x.round() as i32, TOP)) {
        if strength > 0.5 {
            let tile = tiles[i];
            let w = c.measure(13., APPS[i]) + 25.;
            let y = tile.y - 24.;
            c.rect(tile.x - w / 2., y - 12., w, 27., 12., 0x040b1540);
            c.rect(tile.x - w / 2., y - 13., w, 26., 12., 0xffffff70);
            c.rect(tile.x - w / 2. + 1., y - 12., w - 2., 24., 11., 0x101c2aed);
            c.center(tile.x, y, 13., APPS[i], 0xffffffff);
        }
    }
}

// Scale premultiplied RGBA tiles directly into a clipped rectangle. The dock
// only needs axis-aligned scaling, so skip path masks and shader dispatch.
fn blit(dst: &mut Pixmap, src: &Pixmap, x: f32, y: f32, sx: f32, sy: f32) {
    let w = dst.width() as usize;
    let h = dst.height() as usize;
    let stride = src.width() as usize;
    let x0 = (x.ceil() as usize).min(w);
    let x1 = ((x + sx * (src.width() - 1) as f32) as usize).min(w);
    let y0 = (y.ceil() as usize).min(h);
    let y1 = ((y + sy * (src.height() - 1) as f32) as usize).min(h);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let source = src.data();
    let output = dst.data_mut();
    let at = |i: usize| u32::from_le_bytes(source[i..i + 4].try_into().unwrap());
    let step = (65536. / sx).round() as usize;
    let start = (((x0 as f32 + 0.5 - x) / sx - 0.5) * 65536.) as usize;
    let limit = ((stride - 1) << 16) - 1;
    for row in y0..y1 {
        let v = ((((row as f32 + 0.5 - y) / sy - 0.5) * 256.) as usize)
            .min(((src.height() as usize - 1) << 8) - 1);
        let i = (v >> 8) * stride;
        let f = (v & 255) as u32;
        let mut column = start;
        for p in output[(row * w + x0) * 4..(row * w + x1) * 4].chunks_exact_mut(4) {
            let u = column.min(limit);
            column += step;
            let j = (i + (u >> 16)) * 4;
            let g = ((u >> 8) & 255) as u32;
            let upper = mix(at(j), at(j + 4), g);
            let j = j + stride * 4;
            let lower = mix(at(j), at(j + 4), g);
            let color = mix(upper, lower, f);
            let a = color >> 24;
            if a != 0 {
                let back = u32::from_le_bytes((*p).try_into().unwrap());
                let out = color + attenuate(back, 255 - a);
                p.copy_from_slice(&out.to_le_bytes());
            }
        }
    }
}

// Blend two pairs of independent eight-bit channels at a time.
#[inline]
fn mix(a: u32, b: u32, t: u32) -> u32 {
    const MASK: u32 = 0x00ff00ff;
    let pair =
        |x: u32, y: u32| (((x & MASK) * (256 - t) + (y & MASK) * t + 0x00800080) >> 8) & MASK;
    pair(a, b) | (pair(a >> 8, b >> 8) << 8)
}

// Rounded multiplication by opacity/255. This preserves alpha = 255 on
// opaque backgrounds, including the areas directly under the shadows.
#[inline]
fn attenuate(pixel: u32, opacity: u32) -> u32 {
    const MASK: u32 = 0x00ff00ff;
    let pair = |x: u32| {
        let p = (x & MASK) * opacity + 0x00800080;
        ((p + ((p >> 8) & MASK)) >> 8) & MASK
    };
    pair(pixel) | (pair(pixel >> 8) << 8)
}

// The atlas occupies 640 KiB at all desktop scales. Draw on a 64-point
// grid, leaving 4 points around each 56-point icon for soft shadows.
const DENSITY: f32 = 2.;
const WHITE: u32 = 0xffffffff;
struct Glyph(Pixmap);
fn rgba(c: u32) -> Color {
    let [r, g, b, a] = c.to_be_bytes();
    Color::from_rgba8(r, g, b, a)
}
fn path(p: &[(f32, f32)], close: bool) -> Path {
    let mut b = PathBuilder::new();
    b.move_to(p[0].0, p[0].1);
    for &(x, y) in &p[1..] {
        b.line_to(x, y);
    }
    if close {
        b.close();
    }
    b.finish().unwrap()
}
fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
    let mut p = PathBuilder::new();
    let end = x + w;
    let bottom = y + h;
    let k = r * 0.3;
    p.move_to(x + r, y);
    p.line_to(end - r, y);
    p.cubic_to(end - k, y, end, y + k, end, y + r);
    p.line_to(end, bottom - r);
    p.cubic_to(end, bottom - k, end - k, bottom, end - r, bottom);
    p.line_to(x + r, bottom);
    p.cubic_to(x + k, bottom, x, bottom - k, x, bottom - r);
    p.line_to(x, y + r);
    p.cubic_to(x, y + k, x + k, y, x + r, y);
    p.close();
    p.finish().unwrap()
}
impl Glyph {
    fn fill(&mut self, p: &Path, top: u32, bottom: u32) {
        let mut paint = Paint::default();
        if top == bottom {
            paint.set_color(rgba(top));
        } else {
            paint.shader = LinearGradient::new(
                Point::from_xy(0., p.bounds().top()),
                Point::from_xy(0., p.bounds().bottom()),
                vec![
                    GradientStop::new(0., rgba(top)),
                    GradientStop::new(1., rgba(bottom)),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            )
            .unwrap();
        }
        self.0.fill_path(
            p,
            &paint,
            FillRule::Winding,
            Transform::from_scale(DENSITY, DENSITY),
            None,
        );
    }
    fn stroke(&mut self, p: &Path, w: f32, c: u32) {
        let mut paint = Paint::default();
        paint.set_color(rgba(c));
        let stroke = Stroke {
            width: w,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        self.0.stroke_path(
            p,
            &paint,
            &stroke,
            Transform::from_scale(DENSITY, DENSITY),
            None,
        );
    }
    fn lines(&mut self, p: &[(f32, f32)], w: f32, c: u32) {
        self.stroke(&path(p, false), w, c);
    }
    fn disk(&mut self, x: f32, y: f32, r: f32, c: u32) {
        self.fill(&PathBuilder::from_circle(x, y, r).unwrap(), c, c);
    }
    fn ring(&mut self, x: f32, y: f32, r: f32, w: f32, c: u32) {
        self.stroke(&PathBuilder::from_circle(x, y, r).unwrap(), w, c);
    }
}
fn icon(i: usize) -> Pixmap {
    let n = (64. * DENSITY) as u32;
    let mut g = Glyph(Pixmap::new(n, n).unwrap());
    let colors = [
        (0x63e5ffff, 0x006df7ff),
        (0x7ed4ffff, 0x6550eaff),
        (0xb3fffaff, 0x0b81f3ff),
        (0x1f89ffff, 0x1ddcffff),
        (WHITE, 0xe7eef9ff),
        (0xff6c77ff, 0xe9004bff),
        (0x435161ff, 0x13151cff),
        (0x3ce3ffff, 0x0068f5ff),
        (0xedf4ffff, 0x8e9cb0ff),
    ];
    if let Some(&(top, bottom)) = colors.get(i) {
        for j in 1..=3 {
            let s = j as f32;
            g.fill(
                &rounded(4. - s, 6. - s / 2., 56. + 2. * s, 56. + s, 17. + s),
                0x00001004,
                0x00011129,
            );
        }
        let p = rounded(4., 4., 56., 56., 17.);
        g.fill(&p, top, bottom);
        g.stroke(&rounded(4.6, 4.6, 54.8, 54.8, 16.4), 1.1, 0xffffff66);
        g.fill(&rounded(7., 6., 50., 22., 12.), 0xffffff36, 0xffffff00);
    }
    match i {
        0 => {
            // Two sheets of paper tucked into the curved front of a folder.
            g.fill(&rounded(11., 16., 19., 11., 3.), 0x186ceeff, 0x003da4ff);
            g.fill(&rounded(11., 20., 42., 28., 5.), 0x1268e6ff, 0x053499ff);
            g.fill(&rounded(15., 22., 33., 20., 3.), 0xb3e2ffff, 0x93c9ffff);
            g.fill(&rounded(18., 25., 32., 17., 3.), WHITE, 0x96d4ffff);
            let mut p = PathBuilder::new();
            p.move_to(9., 31.);
            p.quad_to(9., 28., 13., 28.);
            p.line_to(51., 28.);
            p.quad_to(55., 28., 55., 31.);
            p.line_to(53., 46.);
            p.quad_to(52., 49., 48., 49.);
            p.line_to(16., 49.);
            p.quad_to(12., 49., 11., 46.);
            p.close();
            let p = p.finish().unwrap();
            g.fill(&p, 0xe0faffff, 0x66cdffff);
            g.stroke(&p, 0.8, 0xffffffba);
        }
        1 => {
            g.disk(28., 28., 13., 0x2441bb50);
            g.lines(&[(38., 39.), (48., 49.)], 6., 0x21145560);
            g.lines(&[(38., 38.), (48., 48.)], 5.5, WHITE);
            g.ring(28., 28., 13., 4.2, WHITE);
            g.lines(
                &[(45., 13.), (45., 21.), (45., 17.), (41., 17.), (49., 17.)],
                2.7,
                WHITE,
            );
        }
        2 => {
            g.disk(32., 33., 23., 0x08479e60);
            g.fill(
                &PathBuilder::from_circle(32., 32., 21.).unwrap(),
                0x0eccefff,
                0x0e57e5ff,
            );
            g.ring(32., 32., 21., 2.8, WHITE);
            for k in 0..24 {
                let (s, c) = (TAU * k as f32 / 24.).sin_cos();
                let radius = if k % 3 == 0 { 14. } else { 16. };
                g.lines(
                    &[
                        (32. + s * radius, 32. + c * radius),
                        (32. + s * 18., 32. + c * 18.),
                    ],
                    1.15,
                    0xffffffcf,
                );
            }
            g.fill(
                &path(&[(18., 46.), (28., 28.), (36., 36.)], true),
                WHITE,
                0xbbd9ffff,
            );
            g.fill(
                &path(&[(46., 18.), (28., 28.), (36., 36.)], true),
                0xff293fff,
                0xff5045ff,
            );
        }
        3 => {
            let p = rounded(11., 18., 42., 29., 5.);
            g.fill(&p, 0xd0eaffff, WHITE);
            for (x, inner) in [(13., 25.), (51., 39.)] {
                g.lines(&[(x, 45.), (inner, 33.)], 1.7, 0x3592f5ff);
            }
            g.lines(&[(12., 21.), (32., 36.), (52., 21.)], 2.3, 0x3795edff);
        }
        4 => {
            let palette = [
                0xffaf02d8, 0xf34223d8, 0xe7116dd8, 0x9539bcd8, 0x407af9d8, 0x01c2dbd8, 0x53c820d8,
                0xfde214d8,
            ];
            for (k, col) in palette.iter().enumerate() {
                let (s, c) = (TAU * k as f32 / 8.).sin_cos();
                g.lines(
                    &[(32. + s * 6., 32. - c * 6.), (32. + s * 16., 32. - c * 16.)],
                    13.,
                    *col,
                );
            }
            g.disk(32., 32., 3.5, WHITE);
        }
        5 => {
            g.fill(
                &path(&[(23., 20.), (46., 15.), (46., 23.), (23., 28.)], true),
                WHITE,
                WHITE,
            );
            for (x, y) in [(25., 44.), (44., 39.)] {
                g.lines(&[(x, y - 22.), (x, y - 1.)], 4., WHITE);
                g.fill(&rounded(x - 11., y - 5., 13., 10., 5.), WHITE, WHITE);
            }
        }
        6 => {
            for (k, col) in [0xff655fff, 0xffbe43ff, 0x45da75ff].into_iter().enumerate() {
                g.disk(14. + k as f32 * 7., 14., 2.2, col);
            }
            g.lines(&[(17., 26.), (26., 34.), (17., 42.)], 3.5, WHITE);
            g.lines(&[(31., 43.), (44., 43.)], 3.5, 0x76eac7ff);
        }
        7 => {
            g.ring(32., 23., 8., 3., WHITE);
            g.fill(&rounded(14., 22., 36., 27., 5.), WHITE, 0xcaefffff);
            g.lines(&[(32., 28.), (32., 42.)], 3.4, 0x208bf7ff);
            g.lines(&[(26., 36.), (32., 42.), (38., 36.)], 3.4, 0x208bf7ff);
        }
        8 => {
            g.disk(32., 32., 22., 0x586475ff);
            g.ring(32., 32., 21.5, 1., WHITE);
            for k in 0..12 {
                let (s, c) = (TAU * k as f32 / 12.).sin_cos();
                g.lines(
                    &[
                        (32. + s * 13., 32. + c * 13.),
                        (32. + s * 17., 32. + c * 17.),
                    ],
                    4.7,
                    0xeaf1ffff,
                );
            }
            g.ring(32., 32., 11.7, 5.3, 0xd9e4f3ff);
            g.ring(32., 32., 6.8, 1., 0xb7c6deff);
        }
        _ => {
            let mut p = PathBuilder::new();
            p.move_to(12., 14.);
            p.line_to(52., 14.);
            p.line_to(48., 53.);
            p.cubic_to(48., 60., 16., 60., 16., 53.);
            p.close();
            let p = p.finish().unwrap();
            g.fill(&p, 0xf6fcffdf, 0x9fb3d1ba);
            g.stroke(&p, 1.4, 0xe8f4ffff);
            for k in -2..=2 {
                let d = k as f32;
                g.lines(
                    &[(32. + d * 6., 22.), (32. + d * 4.8, 50.)],
                    2.5,
                    0x17345549,
                );
            }
            let lid = rounded(10., 8., 44., 11., 5.);
            g.fill(&lid, WHITE, 0x9baac0ff);
            g.stroke(&lid, 1.4, WHITE);
            g.fill(&rounded(16., 11., 32., 4., 2.), 0x647b96ff, 0xb6c5d3ff);
        }
    }
    g.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_slots_and_separator() {
        for i in 0..APPS.len() {
            assert_eq!(hit(center(i) as i32, 90), Some(i));
        }
        assert_eq!(hit(0, 90), None);
        assert_eq!(hit(W / 2, 0), None);
        assert_eq!(hit(W / 2, H), None);
        assert_eq!(hit((center(8) + PITCH / 2. + GAP / 2.) as i32, 90), None);
        assert_eq!(
            hit_hover(center(3) as i32, 47, Some(center(3)), 1.),
            Some(3)
        );
    }

    #[test]
    fn magnification_fits_and_never_overlaps() {
        for x in 0..W {
            let mut right = 0.;
            for i in 0..APPS.len() {
                let t = layout(i, Some(x as f32), 1.);
                assert!(t.x - t.size / 2. >= right && t.y >= 37.);
                right = t.x + t.size / 2.;
                assert!(right < W as f32);
            }
        }
    }

    #[test]
    fn icon_tiles_have_alpha() {
        for i in 0..APPS.len() {
            let p = icon(i);
            assert_eq!(p.pixel(0, 0).unwrap().alpha(), 0);
            assert!(p.pixel(64, 64).unwrap().alpha() > 100);
        }
    }
    #[test]
    fn premultiplied_scaling_matches_reference() {
        let icon = icon(1);
        for scale in [0.38, 0.65, 1.33] {
            let mut expected = Pixmap::new(170, 178).unwrap();
            expected.fill(rgba(0x2f3441af));
            let mut actual = expected.clone();
            blit(&mut actual, &icon, -2.3, 3.1, scale, scale);
            let paint = tiny_skia::PixmapPaint {
                quality: tiny_skia::FilterQuality::Bilinear,
                ..Default::default()
            };
            expected.draw_pixmap(
                0,
                0,
                icon.as_ref(),
                &paint,
                Transform::from_scale(scale, scale).post_translate(-2.3, 3.1),
                None,
            );
            let diff: usize = actual
                .data()
                .iter()
                .zip(expected.data())
                .map(|(&a, &b)| a.abs_diff(b) as usize)
                .sum();
            assert!(
                diff < expected.data().len(),
                "mean channel difference exceeds one level"
            );
            assert!(actual
                .data()
                .chunks_exact(4)
                .all(|px| px[..3].iter().all(|&c| c <= px[3])));
        }
    }
}
