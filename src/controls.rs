//! Quick settings. Drawing and hit testing share the same logical positions.
use crate::art::Canvas;
use std::f32::consts::{FRAC_PI_4, PI, TAU};
use tiny_skia::{FillRule, LineCap, LineJoin, Paint, PathBuilder, Stroke, Transform};

pub const W: i32 = 332;
pub const H: i32 = 388;
const WHITE: u32 = 0xffff_ffff;
const SOFT: u32 = 0xf5f7_ffe0;
const LEFT: i32 = 72;
const RIGHT: i32 = 247;
const SOUND: i32 = 174;
const DISPLAY: i32 = 223;
const OUTPUT: i32 = 270;
const MEDIA: i32 = 338;
const TITLE_W: f32 = 108.;
const TOOLS: [(i32, Action); 3] = [
    (201, Action::Settings),
    (245, Action::Search),
    (289, Action::Close),
];
const TILES: [(i32, Action, &str); 4] = [
    (59, Action::Wifi, "Wi-Fi"),
    (130, Action::Bluetooth, "Bluetooth"),
    (201, Action::Focus, "Focus"),
    (272, Action::Night, "Night light"),
];
const PLAYER: [(i32, Action); 3] = [
    (205, Action::Prev),
    (247, Action::Play),
    (289, Action::Next),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Bluetooth,
    Wifi,
    Display,
    Focus,
    Night,
    Settings,
    Search,
    Close,
    Play,
    Next,
    Prev,
    Mute,
    Volume(u8),
    Brightness(u8),
    Sound,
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

/// Apply the captured slider's own axis, even if the pointer has left the panel.
pub fn drag(a: Action, x: i32) -> Action {
    let len = RIGHT - LEFT;
    let percent = (((x.clamp(LEFT, RIGHT) - LEFT) * 100 + len / 2) / len) as u8;
    match a {
        Action::Volume(_) => Action::Volume(percent),
        Action::Brightness(_) => Action::Brightness(percent),
        _ => a,
    }
}

pub fn hit(x: i32, y: i32) -> Option<Action> {
    use Action::*;
    if !(0..W).contains(&x) || !(0..H).contains(&y) {
        return None;
    }
    if (20..60).contains(&y) {
        return TOOLS
            .into_iter()
            .find(|(cx, _)| (x - cx).abs() < 21)
            .map(|(_, a)| a);
    }
    if (66..140).contains(&y) {
        return TILES
            .into_iter()
            .find(|(cx, _, _)| (x - cx).abs() < 33)
            .map(|(_, a, _)| a);
    }
    for (cy, button, slider) in [(SOUND, Mute, Volume(0)), (DISPLAY, Display, Brightness(0))] {
        let dx = x - x.clamp(46, 286);
        if dx * dx + (y - cy).pow(2) <= 400 {
            return match x {
                ..=60 => Some(button),
                61..=257 => Some(drag(slider, x)),
                _ => None,
            };
        }
    }
    if (26..306).contains(&x) && (y - OUTPUT).abs() <= 20 {
        return Some(Sound);
    }
    if (y - MEDIA).abs() <= 21 {
        return PLAYER
            .into_iter()
            .find(|(cx, _)| (cx - 21..cx + 21).contains(&x))
            .map(|(_, a)| a);
    }
    None
}

fn dot(c: &mut Canvas, x: f32, y: f32, r: f32, col: u32) {
    c.rect(x - r, y - r, 2. * r, 2. * r, r, col);
}
fn stroke(c: &mut Canvas, b: PathBuilder, col: u32) {
    if let Some(path) = b.finish() {
        let [r, g, b, a] = col.to_be_bytes();
        let mut paint = Paint::default();
        paint.set_color_rgba8(r, g, b, a);
        let style = Stroke {
            width: 1.4,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Default::default()
        };
        c.pix.stroke_path(
            &path,
            &paint,
            &style,
            Transform::from_scale(c.scale, c.scale),
            None,
        );
    }
}
fn path(c: &mut Canvas, x: f32, y: f32, pts: &[(f32, f32)], col: u32) {
    let mut b = PathBuilder::new();
    b.move_to(x + pts[0].0, y + pts[0].1);
    for &(u, v) in &pts[1..] {
        b.line_to(x + u, y + v);
    }
    stroke(c, b, col);
}
fn arc(c: &mut Canvas, x: f32, y: f32, r: f32, start: f32, end: f32, col: u32) {
    let mut b = PathBuilder::new();
    b.move_to(x + r * start.cos(), y + r * start.sin());
    let n = ((end - start) * r * 0.55).ceil().max(4.) as i32;
    for i in 1..=n {
        let a = start + (end - start) * i as f32 / n as f32;
        b.line_to(x + r * a.cos(), y + r * a.sin());
    }
    stroke(c, b, col);
}
fn symbol(c: &mut Canvas, x: f32, y: f32, a: Action, col: u32) {
    use Action::*;
    match a {
        Wifi => {
            for r in [4., 7.5, 11.] {
                arc(c, x, y + 5., r, PI + 0.75, TAU - 0.75, col);
            }
            dot(c, x, y + 5., 1., col);
        }
        Bluetooth => path(
            c,
            x,
            y,
            &[
                (-4.5, -4.5),
                (4., 4.),
                (0., 8.),
                (0., -8.),
                (4., -4.),
                (-4.5, 4.5),
            ],
            col,
        ),
        Focus => {
            arc(c, x, y, 7., 0.34, 4.37, col);
            arc(c, x + 5., y - 5., 7.5, 1.36, 3.36, col);
        }
        Night => {
            arc(c, x, y + 2., 4., PI, TAU, col);
            for i in 0..5 {
                let (s, t) = (i as f32 * FRAC_PI_4).sin_cos();
                c.line(
                    x + 6. * t,
                    y + 2. - 6. * s,
                    x + 8. * t,
                    y + 2. - 8. * s,
                    1.3,
                    col,
                );
            }
            c.line(x - 7., y + 5., x + 7., y + 5., 1.4, col);
            c.line(x - 4., y + 8., x + 4., y + 8., 1.4, col);
        }
        Settings => {
            arc(c, x, y, 2., 0., TAU, col);
            arc(c, x, y, 5.5, 0., TAU, col);
            for i in 0..8 {
                let (s, t) = (i as f32 * FRAC_PI_4).sin_cos();
                c.line(x + 5.6 * t, y + 5.6 * s, x + 7. * t, y + 7. * s, 1.6, col);
            }
        }
        Search => {
            arc(c, x - 1., y - 1., 5., 0., TAU, col);
            c.line(x + 3., y + 3., x + 6., y + 6., 1.5, col);
        }
        Close => {
            for d in [-4.5, 4.5] {
                c.line(x - 4.5, y - d, x + 4.5, y + d, 1.5, col);
            }
        }
        Display => {
            arc(c, x, y, 3.5, 0., TAU, col);
            for i in 0..8 {
                let (s, t) = (i as f32 * FRAC_PI_4).sin_cos();
                c.line(x + 6. * s, y + 6. * t, x + 7.5 * s, y + 7.5 * t, 1.4, col);
            }
        }
        Sound => {
            arc(c, x, y, 6., PI, TAU, col);
            for d in [-1., 1.] {
                path(
                    c,
                    x,
                    y,
                    &[
                        (d * 6., 0.),
                        (d * 6., 5.),
                        (d * 3., 5.),
                        (d * 3., 1.),
                        (d * 6., 1.),
                    ],
                    col,
                );
            }
        }
        _ => {}
    }
}

fn speaker(c: &mut Canvas, x: f32, y: f32, muted: bool) {
    path(
        c,
        x,
        y,
        &[
            (-7., -2.5),
            (-4., -2.5),
            (-1., -5.5),
            (-1., 5.5),
            (-4., 2.5),
            (-7., 2.5),
            (-7., -2.5),
        ],
        WHITE,
    );
    if muted {
        for d in [-2.5, 2.5] {
            c.line(x + 2., y - d, x + 7., y + d, 1.4, WHITE);
        }
    } else {
        for r in [4., 7.5] {
            arc(c, x - 1., y, r, -0.70, 0.70, WHITE);
        }
    }
}

fn slider(c: &mut Canvas, cy: i32, value: u8, available: bool, muted: bool, hover: Option<Action>) {
    use Action::*;
    let y = cy as f32;
    let sound = cy == SOUND;
    let active = matches!(
        (sound, hover),
        (true, Some(Volume(_) | Mute)) | (false, Some(Brightness(_) | Display))
    );
    c.rect(
        26.,
        y - 20.,
        280.,
        40.,
        20.,
        if active { 0x060b_2045 } else { 0x060b_2033 },
    );
    if sound {
        speaker(c, 46., y, muted || value == 0);
    } else {
        symbol(c, 46., y, Display, SOFT);
    }
    if !available {
        c.text(72., y, 12., "Open display settings", SOFT);
        path(c, 244., y, &[(-2., -4.), (2., 0.), (-2., 4.)], SOFT);
        return;
    }
    let v = value.min(100);
    let num = format!("{v}%");
    c.text(294. - c.measure(12., &num), y, 12., &num, WHITE);
    let x = LEFT as f32;
    let width = (RIGHT - LEFT) as f32;
    let progress = width * v as f32 * 0.01;
    c.rect(x, y - 2.5, width, 5., 2.5, 0xffff_ff45);
    c.rect(
        x,
        y - 2.5,
        progress,
        5.,
        2.5,
        if muted { 0xffff_ff73 } else { 0xffff_fff2 },
    );
    dot(c, x + progress, y + 1., 8., 0x0507_191f);
    dot(c, x + progress, y, if active { 8. } else { 7. }, WHITE);
}

fn label(c: &Canvas, value: &str, fallback: &str, size: f32) -> String {
    let mut chars = value.trim().chars().filter(|ch| !ch.is_control());
    let mut text: String = chars.by_ref().take(80).collect();
    if text.is_empty() {
        return fallback.into();
    }
    if chars.next().is_some() || c.measure(size, &text) > TITLE_W {
        let allowed = TITLE_W - c.measure(size, "…");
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

// Tide landscape badge. No network artwork requests or album cache.
fn cover(c: &mut Canvas, y: f32) {
    c.rect(26., y - 22., 44., 44., 9., 0x6962_91ff);
    let mut fill_band = |points: &[(f32, f32)], rgb: [u8; 3]| {
        let mut b = PathBuilder::new();
        b.move_to(26. + points[0].0, y - 22. + points[0].1);
        for (x, t) in points.iter().skip(1) {
            b.line_to(26. + x, y - 22. + t);
        }
        b.close();
        if let Some(path) = b.finish() {
            let mut p = Paint::default();
            p.set_color_rgba8(rgb[0], rgb[1], rgb[2], 255);
            c.pix.fill_path(
                &path,
                &p,
                FillRule::Winding,
                Transform::from_scale(c.scale, c.scale),
                None,
            );
        }
    };
    fill_band(
        &[(0., 9.), (44., 12.), (44., 33.), (0., 33.)],
        [215, 143, 135],
    );
    fill_band(
        &[(0., 16.), (44., 21.), (44., 34.), (0., 34.)],
        [253, 186, 126],
    );
    fill_band(
        &[
            (0., 29.),
            (12., 22.),
            (26., 26.),
            (44., 21.),
            (44., 35.),
            (0., 35.),
        ],
        [157, 96, 110],
    );
    fill_band(
        &[
            (0., 34.),
            (23., 25.),
            (44., 30.),
            (44., 35.),
            (37., 42.),
            (7., 42.),
            (0., 35.),
        ],
        [79, 65, 97],
    );
    fill_band(
        &[
            (3., 40.),
            (33., 25.),
            (44., 22.),
            (44., 35.),
            (41., 41.),
            (36., 44.),
            (8., 44.),
        ],
        [40, 43, 72],
    );
    dot(c, 54., y - 5., 3.5, 0xfffa_cfff);
}

fn player(c: &mut Canvas, state: &State, hover: Option<Action>) {
    use Action::*;
    let y = MEDIA as f32;
    cover(c, y);
    c.text(
        78.,
        y - 8.,
        13.,
        &label(c, &state.title, "Media", 13.),
        WHITE,
    );
    c.text(
        78.,
        y + 9.,
        11.5,
        &label(
            c,
            &state.artist,
            if state.playing { "Playing" } else { "Playback" },
            11.5,
        ),
        SOFT,
    );
    for (a, x) in PLAYER.map(|(x, a)| (a, x as f32)) {
        if hover == Some(a) {
            dot(c, x, y, 17., 0xffff_ff25);
        }
        match a {
            Play if state.playing => {
                for d in [-3.5, 3.5] {
                    c.rect(x + d - 1.5, y - 6., 3., 12., 1., WHITE);
                }
            }
            _ => {
                let d = if a == Prev { -1. } else { 1. };
                let k = if a == Play { 1.15 } else { 1. };
                let t = if a == Play { 1. } else { 0. };
                path(
                    c,
                    x + t,
                    y,
                    &[
                        (-4. * d * k, -5.5 * k),
                        (4.5 * d * k, 0.),
                        (-4. * d * k, 5.5 * k),
                        (-4. * d * k, -5.5 * k),
                    ],
                    WHITE,
                );
                if a != Play {
                    c.line(x + 6. * d, y - 5.5, x + 6. * d, y + 5.5, 1.4, WHITE);
                }
            }
        }
    }
}

pub fn draw(c: &mut Canvas, state: &State, hover: Option<Action>) {
    c.glass(10., 10., 312., 366., 22.);
    c.text(26., 40., 15., "Quick settings", WHITE);
    for (x, a) in TOOLS {
        if hover == Some(a) {
            dot(c, x as f32, 40., 16., 0xffff_ff25);
        }
        symbol(c, x as f32, 40., a, SOFT);
    }
    for (x, a, name) in TILES {
        let hot = hover == Some(a);
        let x = x as f32;
        // Shortcuts to system pages. A hover accent does not assert radio state.
        dot(c, x, 93., 22., if hot { 0xe7f5_ffff } else { 0xffff_ff29 });
        symbol(c, x, 93., a, if hot { 0x182b_46ff } else { WHITE });
        c.center(x, 128., 11.5, name, WHITE);
    }
    slider(c, SOUND, state.volume, true, state.muted, hover);
    slider(
        c,
        DISPLAY,
        state.brightness,
        state.brightness_available,
        false,
        hover,
    );
    let y = OUTPUT as f32;
    if hover == Some(Action::Sound) {
        c.rect(26., y - 20., 280., 40., 20., 0xffff_ff1a);
    }
    symbol(c, 46., y, Action::Sound, SOFT);
    c.center(166., y, 12.5, "Audio output", WHITE);
    path(c, 291., y, &[(-2., -4.), (2., 0.), (-2., 4.)], SOFT);
    c.rect(26., 302., 280., 1., 0., 0xffff_ff3b);
    player(c, state, hover);
}

#[cfg(test)]
mod tests {
    use super::*;
    use Action::*;

    #[test]
    fn media_labels_fit_before_transport() {
        let c = Canvas::new(1, 1, 1., 0, 0, 1440, 900);
        assert_eq!(label(&c, "   ", "Media", 13.), "Media");
        for text in ["東京 — 夏 🎶 ", "An extremely long title ", "Z\nZ"] {
            let title = label(&c, &text.repeat(50), "Media", 13.);
            assert!(title.ends_with('…'));
            assert!(c.measure(13., &title) <= TITLE_W + 0.01);
            assert!(!title.chars().any(char::is_control));
        }
    }

    #[test]
    fn shortcuts_and_transport_match_artwork() {
        for (x, y, a) in TOOLS
            .map(|(x, a)| (x, 40, a))
            .into_iter()
            .chain(TILES.map(|(x, a, _)| (x, 93, a)))
            .chain(PLAYER.map(|(x, a)| (x, MEDIA, a)))
            .chain([
                (46, SOUND, Mute),
                (46, DISPLAY, Display),
                (166, OUTPUT, Sound),
            ])
        {
            assert_eq!(hit(x, y), Some(a));
        }
    }

    #[test]
    fn captured_sliders_are_monotone_and_clamped() {
        let mut last = 0;
        for x in 61..=257 {
            let Volume(v) = drag(Volume(42), x) else {
                panic!()
            };
            assert!((last..=100).contains(&v));
            assert_eq!(hit(x, SOUND), Some(Volume(v)));
            assert_eq!(hit(x, DISPLAY), Some(Brightness(v)));
            last = v;
        }
        assert_eq!(last, 100);
        assert_eq!(drag(Brightness(34), i32::MAX), Brightness(100));
        assert_eq!(drag(Volume(34), i32::MIN), Volume(0));
        assert_eq!(drag(Mute, i32::MAX), Mute);
    }

    #[test]
    fn gaps_and_read_only_percentages_are_inert() {
        for (x, y) in [
            (0, 0),
            (6, 6),
            (164, 144),
            (83, 199),
            (280, SOUND),
            (295, DISPLAY),
            (100, 302),
            (W, H),
            (-1, 17),
            (i32::MIN, i32::MAX),
        ] {
            assert_eq!(hit(x, y), None);
        }
    }
}
