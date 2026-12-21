//! Individual glass corners. Transparent space between them belongs to Windows.
use crate::art::Canvas;
use tiny_skia::{LineCap, LineJoin, Paint, PathBuilder, Stroke, Transform};

pub const LEFT: i32 = 159;
pub const RIGHT: i32 = 160;
pub const H: i32 = 58;
const PAD: f32 = 8.;
const MID: f32 = H as f32 / 2.;
const DIVIDER: i32 = 108;
const INK: u32 = 0xffff_fff7;

fn pill(c: &mut Canvas, width: i32) {
    let height = H as f32 - PAD * 2.;
    c.glass(PAD, PAD, width as f32 - PAD * 2., height, height * 0.5);
}

fn stroke(c: &mut Canvas, path: PathBuilder) {
    let Some(path) = path.finish() else { return };
    let mut brush = Paint::default();
    brush.set_color_rgba8(255, 255, 255, 242);
    let style = Stroke {
        width: 1.25,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Default::default()
    };
    c.pix.stroke_path(
        &path,
        &brush,
        &style,
        Transform::from_scale(c.scale, c.scale),
        None,
    );
}

pub fn search_hit(x: i32) -> bool {
    (DIVIDER..LEFT).contains(&x)
}

pub fn left(c: &mut Canvas) {
    pill(c, LEFT);
    let mut path = PathBuilder::new();
    for y in [MID - 4.6, MID, MID + 4.6] {
        path.move_to(23., y);
        for x in [23., 30.5] {
            path.cubic_to(x + 3., y - 3.1, x + 4.5, y + 3.1, x + 7.5, y);
        }
    }
    path.move_to(84., MID - 1.75);
    path.line_to(87.5, MID + 1.75);
    path.line_to(91., MID - 1.75);
    path.push_circle(128., MID - 1., 5.45);
    path.move_to(132., MID + 3.);
    path.line_to(136., MID + 7.);
    stroke(c, path);
    c.center(60.5, MID, 13., "Tide", INK);
    c.rect(DIVIDER as f32, MID - 8., 1., 16., 0., 0xffff_ff38);
}

pub fn right(c: &mut Canvas, time: &str, battery: Option<u8>) {
    pill(c, RIGHT);
    let mut path = PathBuilder::new();
    let time_x = if let Some(level) = battery {
        // The battery outline stays legible on both wallpaper and open apps.
        path.move_to(26., MID - 4.5);
        path.line_to(38., MID - 4.5);
        path.quad_to(40., MID - 4.5, 40., MID - 2.5);
        path.line_to(40., MID + 2.5);
        path.quad_to(40., MID + 4.5, 38., MID + 4.5);
        path.line_to(26., MID + 4.5);
        path.quad_to(24., MID + 4.5, 24., MID + 2.5);
        path.line_to(24., MID - 2.5);
        path.quad_to(24., MID - 4.5, 26., MID - 4.5);
        path.close();
        path.move_to(42.5, MID - 1.);
        path.line_to(42.5, MID + 1.);
        let fill = if level < 15 { 0xff94_8fff } else { INK };
        c.rect(
            26.,
            MID - 2.5,
            12. * level.min(100) as f32 / 100.,
            5.,
            0.8,
            fill,
        );
        82.
    } else {
        69.
    };
    for (y, knob) in [(MID - 5., 131.), (MID, 124.), (MID + 5., 129.)] {
        path.move_to(121., y);
        path.line_to(135., y);
        path.move_to(knob, y - 1.5);
        path.line_to(knob, y + 1.5);
    }
    stroke(c, path);
    c.center(time_x, MID, 13., time, INK);
}

/// Win32 passes clicks through fully transparent pixels. Keep a single alpha
/// unit across the grip, including fractional pixels rounded up at high DPI.
pub fn grip(c: &mut Canvas, side: bool, line: bool) {
    let (width, height, x, y, w, h) = if side {
        (24., 94., 10.5, 18., 3., 58.)
    } else {
        (120., 26., 18., 11.5, 84., 3.)
    };
    c.rect(-1., -1., width + 2., height + 2., 0., 0x0000_0001);
    if !line {
        return;
    }
    for (spread, shade) in [(2., 0x0710_2d0d), (1., 0x0710_2d1c)] {
        c.rect(
            x - spread,
            y + 0.7 - spread,
            w + 2. * spread,
            h + 2. * spread,
            1.5 + spread,
            shade,
        );
    }
    c.rect(x, y, w, h, 1.5, 0xffff_ffe0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_starts_at_the_divider() {
        for x in [23, 60, 88, DIVIDER - 1] {
            assert!(!search_hit(x));
        }
        for x in [DIVIDER, 128, 146] {
            assert!(search_hit(x));
        }
        assert!(!search_hit(LEFT));
    }

    #[test]
    fn entire_grip_is_interactive_at_fractional_dpi() {
        for scale in [1., 1.25, 1.5, 1.75, 2.] {
            for (side, w, h) in [(true, 24, 94), (false, 120, 26)] {
                let mut c = Canvas::new(w, h, scale, 0, 0, 1440, 900);
                grip(&mut c, side, false);
                assert!(c
                    .pix
                    .pixels()
                    .iter()
                    .all(|p| p.alpha() == 1 && p.red() == 0 && p.green() == 0 && p.blue() == 0));
                c.pix.data_mut().fill(0);
                grip(&mut c, side, true);
                let pixels = c.pix.pixels();
                assert!(pixels.iter().all(|p| p.alpha() > 0));
                assert_eq!(pixels[0].alpha(), 1);
                assert_eq!(pixels.last().unwrap().alpha(), 1);
                let center = (c.pix.height() / 2 * c.pix.width() + c.pix.width() / 2) as usize;
                assert!(pixels[center].alpha() >= 220);
            }
        }
    }

    #[test]
    fn corners_keep_transparent_margins_and_allow_missing_battery() {
        for scale in [1., 1.25, 1.5, 1.75, 2.] {
            for battery in [None, Some(0), Some(100)] {
                let mut c = Canvas::new(RIGHT, H, scale, 1256, 8, 1440, 900);
                right(&mut c, "12:59 PM", battery);
                assert_eq!(c.pix.pixels()[0].alpha(), 0);
                assert!(c.pix.pixels().iter().any(|p| p.alpha() > 220));
            }
            let mut c = Canvas::new(LEFT, H, scale, 8, 8, 1440, 900);
            left(&mut c);
            assert_eq!(c.pix.pixels()[0].alpha(), 0);
            assert!(c.pix.pixels().iter().any(|p| p.alpha() > 220));
        }
    }
}
