//! Control Center geometry and rendering. Coordinates are logical, relative to the panel.
use crate::art::Canvas;
use tiny_skia::{FillRule, Paint, PathBuilder, Transform};

pub const W: i32 = 328;
pub const H: i32 = 398;
const WHITE: u32 = 0xffff_ffff;
const BLUE: u32 = 0x1576_eaff;
const LEFT: i32 = 26;
const RIGHT: i32 = 273;
const DISPLAY: i32 = 276;
const SOUND: i32 = 338;
const DISCS: [(i32, i32, Action); 6] = [
    (43, 170, Action::Night),
    (124, 170, Action::Display),
    (205, 170, Action::Project),
    (286, 170, Action::Settings),
    (43, 238, Action::Screenshot),
    (124, 238, Action::Power),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Bluetooth,
    Wifi,
    Display,
    Project,
    Focus,
    Night,
    Settings,
    Play,
    Next,
    Prev,
    Mute,
    Volume(u8),
    Brightness(u8),
    Power,
    Screenshot,
}

#[derive(Default)]
pub struct State {
    pub volume: u8,
    pub brightness: u8,
    pub muted: bool,
    pub playing: bool,
    pub title: String,
    pub artist: String,
    pub brightness_available: bool,
}

fn inside(x: i32, y: i32, left: i32, top: i32, w: i32, h: i32, radius: i32) -> bool {
    let dx = x - x.clamp(left + radius, left + w - radius);
    let dy = y - y.clamp(top + radius, top + h - radius);
    dx * dx + dy * dy <= radius * radius
}

fn percent(x: i32) -> u8 {
    let len = RIGHT - LEFT;
    (((x.clamp(LEFT, RIGHT) - LEFT) * 100 + len / 2) / len) as u8
}

pub fn hit(x: i32, y: i32) -> Option<Action> {
    use Action::*;
    if !(0..W).contains(&x) || !(0..H).contains(&y) {
        return None;
    }
    for (top, action) in [(6, Bluetooth), (72, Wifi)] {
        if inside(x, y, 6, top, 153, 58, 29) {
            return Some(action);
        }
    }
    if inside(x, y, 167, 6, 155, 124, 30) {
        return Some(match (x, y) {
            (_, ..=83) => Play,
            (..=221, _) => Prev,
            (268.., _) => Next,
            _ => Play,
        });
    }
    for (cx, cy, action) in DISCS {
        if (x - cx).pow(2) + (y - cy).pow(2) <= 30 * 30 {
            return Some(action);
        }
    }
    if inside(x, y, 169, 208, 153, 60, 30) {
        return Some(Focus);
    }
    for (top, is_sound) in [(DISPLAY, false), (SOUND, true)] {
        if inside(x, y, 6, top, 316, 54, 26) {
            if x >= 282 {
                return Some(if is_sound { Mute } else { Display });
            }
            return Some(if is_sound {
                Volume(percent(x))
            } else {
                Brightness(percent(x))
            });
        }
    }
    None
}

fn dot(c: &mut Canvas, x: f32, y: f32, r: f32, col: u32) {
    c.rect(x - r, y - r, 2. * r, 2. * r, r, col);
}
fn path(c: &mut Canvas, x: f32, y: f32, pts: &[(f32, f32)], width: f32, col: u32) {
    for p in pts.windows(2) {
        c.line(x + p[0].0, y + p[0].1, x + p[1].0, y + p[1].1, width, col);
    }
}
fn arc(c: &mut Canvas, x: f32, y: f32, r: f32, start: f32, end: f32, width: f32, col: u32) {
    let mut p = (x + r * start.cos(), y + r * start.sin());
    let n = ((end - start) * r * 0.4).ceil().max(3.) as i32;
    for i in 1..=n {
        let a = start + (end - start) * i as f32 / n as f32;
        let q = (x + r * a.cos(), y + r * a.sin());
        c.line(p.0, p.1, q.0, q.1, width, col);
        p = q;
    }
}
fn sun(c: &mut Canvas, x: f32, y: f32, k: f32) {
    dot(c, x, y, k * 5., WHITE);
    for i in 0..8 {
        let a = std::f32::consts::FRAC_PI_4 * i as f32;
        let (s, t) = a.sin_cos();
        c.line(
            x + k * s * 8.,
            y + k * t * 8.,
            x + k * s * 11.,
            y + k * t * 11.,
            1.9,
            WHITE,
        );
    }
}
fn icon(c: &mut Canvas, x: f32, y: f32, a: Action) {
    use std::f32::consts::{PI, TAU};
    use Action::*;
    match a {
        Bluetooth => path(
            c,
            x,
            y,
            &[
                (-6., -6.),
                (5., 5.),
                (0., 10.),
                (0., -10.),
                (5., -5.),
                (-6., 6.),
            ],
            2.3,
            BLUE,
        ),
        Wifi => {
            for r in [7., 12.] {
                arc(c, x, y + 6., r, PI + 0.78, TAU - 0.78, 2.6, BLUE);
            }
            dot(c, x, y + 5.5, 2.3, BLUE);
        }
        Display => sun(c, x, y, 1.),
        Night => {
            arc(c, x, y, 9., 0., TAU, 2., WHITE);
            for i in -8..=8 {
                let d = (72. - (i * i) as f32).sqrt();
                c.line(x, y + i as f32, x + d, y + i as f32, 1.2, WHITE);
            }
        }
        Project => {
            path(
                c,
                x,
                y,
                &[(-10., 2.), (-10., -7.), (5., -7.), (5., -3.)],
                1.9,
                WHITE,
            );
            path(
                c,
                x,
                y,
                &[(-5., -3.), (10., -3.), (10., 7.), (-5., 7.), (-5., -3.)],
                1.9,
                WHITE,
            );
        }
        Settings => {
            arc(c, x, y, 7.5, 0., TAU, 2.3, WHITE);
            arc(c, x, y, 3., 0., TAU, 1.5, WHITE);
            for i in 0..8 {
                let (s, t) = (i as f32 * PI / 4.).sin_cos();
                c.line(x + 8. * s, y + 8. * t, x + 10. * s, y + 10. * t, 3., WHITE);
            }
        }
        Screenshot => {
            for dx in [-1., 1.] {
                for dy in [-1., 1.] {
                    path(
                        c,
                        x,
                        y,
                        &[(dx * 9., dy * 4.), (dx * 9., dy * 8.), (dx * 5., dy * 8.)],
                        2.,
                        WHITE,
                    );
                }
            }
            arc(c, x, y, 3.8, 0., TAU, 2., WHITE);
        }
        Power => {
            path(
                c,
                x,
                y,
                &[(-10., -5.), (8., -5.), (8., 5.), (-10., 5.), (-10., -5.)],
                1.8,
                WHITE,
            );
            c.rect(x - 8., y - 3., 10., 6., 1., WHITE);
            c.line(x + 11., y - 1., x + 11., y + 1., 2., WHITE);
        }
        Focus => {
            let mut b = PathBuilder::new();
            b.move_to(x - 1., y - 10.);
            b.cubic_to(x - 13., y - 8., x - 12., y + 10., x, y + 10.);
            b.cubic_to(x + 5., y + 10., x + 8., y + 7., x + 9., y + 4.);
            b.cubic_to(x + 1., y + 6., x - 5., y - 2., x - 1., y - 10.);
            silhouette(c, b);
        }
        _ => {}
    }
}

fn tile(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32, r: f32, hot: bool) {
    c.glass(x, y, w, h, r);
    c.rect(
        x + 1.,
        y + 1.,
        w - 2.,
        h - 2.,
        r - 1.,
        if hot { 0xabda_ff44 } else { 0x0415_282d },
    );
}

fn silhouette(c: &mut Canvas, mut b: PathBuilder) {
    b.close();
    if let Some(path) = b.finish() {
        let scale = c.pix.width() as f32 / W as f32;
        let mut fill = Paint::default();
        fill.set_color_rgba8(255, 255, 255, 255);
        c.pix.fill_path(
            &path,
            &fill,
            FillRule::Winding,
            Transform::from_scale(scale, scale),
            None,
        );
    }
}

fn triangle(c: &mut Canvas, x: f32, y: f32, k: f32, dir: f32) {
    let dx = 5.1 * k * dir;
    let mut b = PathBuilder::new();
    b.move_to(x - dx, y - 6.5 * k);
    b.line_to(x + dx, y);
    b.line_to(x - dx, y + 6.5 * k);
    silhouette(c, b);
}

fn label(c: &Canvas, value: &str, fallback: &str, size: f32) -> String {
    let mut chars = value.trim().chars().filter(|ch| !ch.is_control());
    let mut text: String = chars.by_ref().take(80).collect();
    if text.is_empty() {
        return fallback.into();
    }
    if chars.next().is_some() || c.measure(size, &text) > 78. {
        let allowed = 78. - c.measure(size, "…");
        let mut width = 0.;
        let mut buf = [0u8; 4];
        for (i, ch) in text.char_indices() {
            width += c.measure(size, ch.encode_utf8(&mut buf));
            if width > allowed {
                text.truncate(i);
                break;
            }
        }
        text.push('…');
    }
    text
}

fn player(c: &mut Canvas, state: &State, hover: Option<Action>) {
    use Action::*;
    tile(c, 167., 6., 155., 124., 30., false);
    // A sunset badge in place of placeholder album art.
    c.rect(183., 22., 38., 38., 12., 0x5844_acff);
    for (j, col) in [0xcd5c_91ff, 0xf880_68ff, 0xfdac_61ff].iter().enumerate() {
        let top = 27. + j as f32 * 5.;
        c.rect(183., top, 38., 60. - top, 11., *col);
    }
    dot(c, 202., 44., 7., 0xffed_b3ff);
    c.rect(184., 47., 36., 13., 6.5, 0xeb6b_46ff);
    c.text(230., 34., 13., &label(c, &state.title, "Media", 13.), WHITE);
    c.text(
        230.,
        51.,
        11.,
        &label(c, &state.artist, "Playback", 11.),
        0xe7f2_ffdf,
    );
    for (a, x) in [(Prev, 199.), (Play, 245.), (Next, 291.)] {
        if hover == Some(a) {
            dot(c, x, 101., 18., 0xffff_ff32);
        }
        match a {
            Play if state.playing => {
                for d in [-5., 5.] {
                    c.rect(x + d - 3., 92., 6., 18., 1.8, WHITE);
                }
            }
            Play => triangle(c, x + 1., 101., 1.45, 1.),
            _ => {
                for d in [-4., 4.] {
                    triangle(c, x + d, 101., 0.78, if a == Prev { -1. } else { 1. });
                }
            }
        }
    }
}
fn speaker(c: &mut Canvas, x: f32, y: f32, muted: bool) {
    c.rect(x - 9., y - 3., 6., 6., 1., WHITE);
    let mut b = PathBuilder::new();
    b.move_to(x - 6., y - 3.);
    b.line_to(x - 1., y - 7.);
    b.line_to(x - 1., y + 7.);
    b.line_to(x - 6., y + 3.);
    silhouette(c, b);
    if muted {
        for k in [-3., 3.] {
            c.line(x + 2., y - k, x + 8., y + k, 1.7, WHITE);
        }
    } else {
        for r in [5., 9.] {
            arc(c, x - 1., y, r, -0.78, 0.78, 1.8, WHITE);
        }
    }
}

fn slider(
    c: &mut Canvas,
    top: i32,
    value: u8,
    available: bool,
    muted: bool,
    hover: Option<Action>,
) {
    let sound = top == SOUND;
    let y = top as f32;
    let active = matches!(
        (sound, hover),
        (true, Some(Action::Volume(_) | Action::Mute))
            | (false, Some(Action::Brightness(_) | Action::Display))
    );
    tile(c, 6., y, 316., 54., 26., active);
    c.text(
        24.,
        y + 15.,
        12.,
        if sound { "Sound" } else { "Display" },
        WHITE,
    );
    if sound {
        speaker(c, 299., y + 32., muted);
    } else {
        sun(c, 299., y + 32., 0.8);
    }
    if !available {
        c.text(24., y + 35., 12., "Open display settings", 0xe0f1_ffff);
        return;
    }
    let v = value.min(100);
    let num = format!("{}%", v);
    c.text(
        RIGHT as f32 - c.measure(11., &num),
        y + 15.,
        11.,
        &num,
        0xe0f1_ffff,
    );
    let x = LEFT as f32;
    let full = (RIGHT - LEFT) as f32;
    let progress = full * v as f32 / 100.;
    c.rect(x, y + 31., full, 8., 4., 0x000b_286e);
    if progress > 0. {
        c.rect(
            x,
            y + 31.,
            progress.max(8.),
            8.,
            4.,
            if muted { 0xffff_ff75 } else { 0xffff_fff2 },
        );
    }
    dot(c, x + progress, y + 36., 7.5, 0x0000_0033);
    dot(
        c,
        x + progress,
        y + 35.,
        if active { 7.5 } else { 6.5 },
        WHITE,
    );
}

pub fn draw(c: &mut Canvas, state: &State, hover: Option<Action>) {
    use Action::*;
    for (y, a, title, sub) in [
        (6., Bluetooth, "Bluetooth", "Devices"),
        (72., Wifi, "Wi-Fi", "Networks"),
    ] {
        tile(c, 6., y, 153., 58., 29., hover == Some(a));
        dot(c, 35., y + 29., 19., 0xfafc_ffff);
        icon(c, 35., y + 29., a);
        c.text(64., y + 21., 14., title, WHITE);
        c.text(64., y + 38., 11., sub, 0xe8f2_ffdd);
    }
    player(c, state, hover);
    for (x, y, a) in DISCS {
        let (x, y) = (x as f32, y as f32);
        tile(c, x - 30., y - 30., 60., 60., 30., hover == Some(a));
        icon(c, x, y, a);
    }
    tile(c, 169., 208., 153., 60., 30., hover == Some(Focus));
    icon(c, 208., 238., Focus);
    c.text(229., 238., 15., "Focus", WHITE);
    slider(
        c,
        DISPLAY,
        state.brightness,
        state.brightness_available,
        false,
        hover,
    );
    slider(c, SOUND, state.volume, true, state.muted, hover);
}

#[cfg(test)]
mod tests {
    use super::*;
    use Action::*;
    #[test]
    fn media_labels_fit_their_tile() {
        let c = Canvas::new(1, 1, 1., 0, 0, 1440, 900);
        assert_eq!(label(&c, "  ", "Media", 13.), "Media");
        let title = label(&c, &"東京 — 夏 🎶 ".repeat(50), "Media", 13.);
        assert!(title.ends_with('…'));
        assert!(c.measure(13., &title) <= 78.01);
    }
    #[test]
    fn controls_have_distinct_centers() {
        for (x, y, a) in DISCS.into_iter().chain([
            (24, 35, Bluetooth),
            (90, 101, Wifi),
            (199, 101, Prev),
            (245, 101, Play),
            (291, 101, Next),
            (208, 238, Focus),
            (299, 308, Display),
            (299, 370, Mute),
        ]) {
            assert_eq!(hit(x, y), Some(a));
        }
    }
    #[test]
    fn slider_mapping_is_monotone_and_clamped() {
        let mut last = 0;
        for x in 12..282 {
            let v = percent(x);
            assert!((last..=100).contains(&v));
            assert_eq!(hit(x, DISPLAY + 35), Some(Brightness(v)));
            assert_eq!(hit(x, SOUND + 35), Some(Volume(v)));
            last = v;
        }
        assert_eq!(percent(10), 0);
        assert_eq!(last, 100);
    }
    #[test]
    fn transparent_gaps_and_outside_are_inert() {
        for (x, y) in [
            (0, 0),
            (6, 6),
            (164, 90),
            (83, 170),
            (10, 273),
            (W, H),
            (-1, 17),
            (i32::MIN, i32::MAX),
        ] {
            assert_eq!(hit(x, y), None);
        }
    }
}
