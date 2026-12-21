//! Event-driven, CPU-only art for small, premultiplied RGBA windows.
//! Coordinates are logical pixels. Glass samples our own procedural wallpaper,
//! never screenshots or another application's windows.
use fontdue::Font;
use std::{cell::RefCell, collections::VecDeque, sync::OnceLock};
use tiny_skia::{FillRule, LineCap, Paint, PathBuilder, Pixmap, PixmapPaint, Stroke, Transform};

fn unit(x: f32) -> f32 {
    x.clamp(0., 1.)
}

/// Polar ribs with scalloped, staggered highlights. Normalized coordinates keep
/// this aligned with a stretched copy of the wallpaper at any desktop DPI.
pub fn wallpaper(x: f32, y: f32, sw: f32, sh: f32) -> [u8; 3] {
    let dx = 1.65 * (1.025 - x / sw.max(1.));
    let dy = 1.016 - y / sh.max(1.);
    let radius = (dx * dx + dy * dy).sqrt();
    let angle = dy.atan2(dx) * 10.2 + 0.26;
    let rib = angle.floor();
    let q = angle - rib;
    let bow = (4. * q * (1. - q)).sqrt();
    let phase = 0.20 * (rib * 1.48).sin() + 0.48 * rib + 0.15 * (rib * 0.83).cos();
    let ring =
        radius * 2.58 + phase - 0.10 * bow - 0.045 * (q * std::f32::consts::TAU).sin() - 0.12 * q;
    let u = ring - ring.floor();
    // Feather each discontinuity over approximately a pixel.
    let fade = unit((1. - u) * sh * 0.32);
    let mut l =
        ((-4. * u).exp() * fade + 1. - fade + 0.15 * q * q) * (0.52 + 0.38 * bow + 0.15 * q);
    l += 0.60 * (-21. * (1. - q)).exp() + 0.23 * (-21. * q).exp();
    l *= unit(q.min(1. - q) * 30.) * (0.02 + 0.98 * unit((radius - 0.14) * 1.25));
    [
        0.015 + 0.36 * l + 0.63 * l * l,
        0.028 + 0.96 * l + 0.14 * l * l,
        0.05 + 1.31 * l - 0.19 * l * l,
    ]
    .map(|k| (unit(k) * 255. + 0.5) as u8)
}

pub struct Canvas {
    pub pix: Pixmap,
    scale: f32,
    origin_x: i32,
    origin_y: i32,
    sw: i32,
    sh: i32,
}

fn font() -> Option<&'static Font> {
    static FONT: OnceLock<Option<Font>> = OnceLock::new();
    FONT.get_or_init(|| {
        #[cfg(windows)]
        let files = {
            let dir = std::path::PathBuf::from(
                std::env::var_os("WINDIR").unwrap_or_else(|| r"C:\Windows".into()),
            )
            .join("Fonts");
            ["segoeui.ttf", "arial.ttf"].map(|name| dir.join(name))
        };
        #[cfg(not(windows))]
        let files = [
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/liberation2/LiberationSans-Regular.ttf",
        ];
        files
            .iter()
            .find_map(|p| Font::from_bytes(std::fs::read(p).ok()?, Default::default()).ok())
    })
    .as_ref()
}

fn paint(color: u32) -> Paint<'static> {
    let [r, g, b, a] = color.to_be_bytes();
    let mut p = Paint::default();
    p.set_color_rgba8(r, g, b, a);
    p
}

// Source-over using straight source RGB and a premultiplied destination.
fn over(dst: &mut [u8], rgb: [u8; 3], a: u8) {
    let a = a as u32;
    for (d, s) in dst.iter_mut().zip([rgb[0], rgb[1], rgb[2], 255]) {
        *d = ((s as u32 * a + *d as u32 * (255 - a) + 127) / 255) as u8;
    }
}

impl Canvas {
    pub fn new(w: i32, h: i32, scale: f32, origin_x: i32, origin_y: i32, sw: i32, sh: i32) -> Self {
        let dim = |v: i32| (v as f32 * scale).round().max(1.) as u32;
        Self {
            pix: Pixmap::new(dim(w), dim(h)).expect("invalid canvas dimensions"),
            scale,
            origin_x,
            origin_y,
            sw,
            sh,
        }
    }
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, color: u32) {
        if w <= 0. || h <= 0. {
            return;
        }
        let r = r.clamp(0., w.min(h) * 0.5);
        let k = r * 0.5522848;
        let mut b = PathBuilder::new();
        b.move_to(x + r, y);
        b.line_to(x + w - r, y);
        b.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
        b.line_to(x + w, y + h - r);
        b.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
        b.line_to(x + r, y + h);
        b.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
        b.line_to(x, y + r);
        b.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
        b.close();
        if let Some(path) = b.finish() {
            self.pix.fill_path(
                &path,
                &paint(color),
                FillRule::Winding,
                Transform::from_scale(self.scale, self.scale),
                None,
            );
        }
    }
    pub fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, width: f32, color: u32) {
        let mut b = PathBuilder::new();
        b.move_to(x1, y1);
        b.line_to(x2, y2);
        if let Some(path) = b.finish() {
            let style = Stroke {
                width,
                line_cap: LineCap::Round,
                ..Default::default()
            };
            self.pix.stroke_path(
                &path,
                &paint(color),
                &style,
                Transform::from_scale(self.scale, self.scale),
                None,
            );
        }
    }
    pub fn measure(&self, size: f32, s: &str) -> f32 {
        let Some(f) = font() else { return 0. };
        s.chars()
            .map(|c| f.metrics(c, size * self.scale).advance_width)
            .sum::<f32>()
            / self.scale
    }
    pub fn center(&mut self, x: f32, center_y: f32, size: f32, s: &str, color: u32) {
        self.text(x - self.measure(size, s) * 0.5, center_y, size, s, color)
    }
    pub fn text(&mut self, x: f32, center_y: f32, size: f32, s: &str, color: u32) {
        let Some(f) = font() else { return };
        let em = size * self.scale;
        let baseline = (center_y * self.scale + em * 0.35).round() as i32;
        let mut pen = x * self.scale;
        let [r, g, b, a] = color.to_be_bytes();
        let w = self.pix.width() as i32;
        let h = self.pix.height() as i32;
        let data = self.pix.data_mut();
        for c in s.chars() {
            let (m, mask) = f.rasterize(c, em);
            let left = pen.round() as i32 + m.xmin;
            let top = baseline - m.ymin - m.height as i32;
            pen += m.advance_width;
            for (i, coverage) in mask.into_iter().enumerate() {
                if coverage == 0 {
                    continue;
                }
                let x = left + (i % m.width) as i32;
                let y = top + (i / m.width) as i32;
                if x < 0 || x >= w || y < 0 || y >= h {
                    continue;
                }
                let at = ((y * w + x) * 4) as usize;
                over(
                    &mut data[at..at + 4],
                    [r, g, b],
                    ((coverage as u16 * a as u16 + 127) / 255) as u8,
                );
            }
        }
    }
}

// One small downsampled backdrop per cold glass render; bilinear lookups in
// the inner loop, with slightly different offsets for R/G/B around the bevel.
struct Frost {
    stride: usize,
    rgb: Vec<[f32; 3]>,
}
impl Frost {
    const STEP: f32 = 3.;
    fn new(x: f32, y: f32, w: f32, h: f32, sw: f32, sh: f32) -> Self {
        let stride = (w / Self::STEP).ceil() as usize + 2;
        let rows = (h / Self::STEP).ceil() as usize + 2;
        let mut rgb = Vec::with_capacity(rows * stride);
        for j in 0..rows {
            for i in 0..stride {
                let u = (x + i as f32 * Self::STEP).clamp(0., sw);
                let v = (y + j as f32 * Self::STEP).clamp(0., sh);
                rgb.push(wallpaper(u, v, sw, sh).map(f32::from));
            }
        }
        let mut tmp = vec![[0.; 3]; rgb.len()];
        for step in [1, stride, 1, stride] {
            for (i, out) in tmp.iter_mut().enumerate() {
                let pos = if step == 1 { i % stride } else { i / stride };
                let end = if step == 1 { stride } else { rows };
                let a = if pos > 0 { i - step } else { i };
                let b = if pos + 1 < end { i + step } else { i };
                for k in 0..3 {
                    out[k] = (rgb[a][k] + rgb[i][k] * 2. + rgb[b][k]) * 0.25;
                }
            }
            std::mem::swap(&mut rgb, &mut tmp);
        }
        Self { stride, rgb }
    }
    fn sample(&self, x: f32, y: f32, k: usize) -> f32 {
        let u = x.max(0.) / Self::STEP;
        let v = y.max(0.) / Self::STEP;
        let i = u as usize + v as usize * self.stride;
        let a = u.fract();
        let b = v.fract();
        let row = |p: usize| self.rgb[p][k] * (1. - a) + self.rgb[p + 1][k] * a;
        row(i) * (1. - b) + row(i + self.stride) * b
    }
}

#[derive(PartialEq)]
struct Lens {
    xyz: [f32; 6],
    viewport: [i32; 4],
    clip: [i32; 4],
}
thread_local! {
    static GLASS:RefCell<VecDeque<(Lens,Pixmap)>>=const{RefCell::new(VecDeque::new())};
}

impl Canvas {
    pub fn glass(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        if w <= 0. || h <= 0. {
            return;
        }
        let scale = self.scale;
        let r = r.clamp(0., w.min(h) * 0.5);
        let left = ((x - 12.) * scale).floor().max(0.) as i32;
        let top = ((y - 12.) * scale).floor().max(0.) as i32;
        let right = (((x + w + 12.) * scale).ceil() as i32).min(self.pix.width() as i32);
        let bottom = (((y + h + 16.) * scale).ceil() as i32).min(self.pix.height() as i32);
        if left >= right || top >= bottom {
            return;
        }
        let key = Lens {
            xyz: [x, y, w, h, r, scale],
            viewport: [self.origin_x, self.origin_y, self.sw, self.sh],
            clip: [left, top, right, bottom],
        };
        GLASS.with(|cache| {
            let mut entries = cache.borrow_mut();
            let draw = |dst: &mut Pixmap, src: &Pixmap| {
                dst.draw_pixmap(
                    left,
                    top,
                    src.as_ref(),
                    &PixmapPaint::default(),
                    Transform::identity(),
                    None,
                );
            };
            if let Some(i) = entries.iter().position(|e| e.0 == key) {
                let entry = entries.remove(i).unwrap();
                draw(&mut self.pix, &entry.1);
                entries.push_back(entry);
                return;
            }
            let tile = key.render();
            draw(&mut self.pix, &tile);
            const MAX: usize = 6 * 1024 * 1024;
            if tile.data().len() <= MAX {
                let mut used = entries.iter().map(|e| e.1.data().len()).sum::<usize>();
                while used + tile.data().len() > MAX {
                    if let Some(old) = entries.pop_front() {
                        used -= old.1.data().len()
                    } else {
                        break;
                    }
                }
                entries.push_back((key, tile));
            }
        });
    }
}

impl Lens {
    fn render(&self) -> Pixmap {
        let [x, y, w, h, r, scale] = self.xyz;
        let [ox, oy, sw, sh] = self.viewport;
        let [left, top, right, bottom] = self.clip;
        let width = (right - left) as usize;
        let mut tile = Pixmap::new(width as u32, (bottom - top) as u32).unwrap();
        let frost = Frost::new(
            ox as f32 + x - 20.,
            oy as f32 + y - 20.,
            w + 40.,
            h + 40.,
            sw.max(1) as f32,
            sh.max(1) as f32,
        );
        let bevel = (r * 0.78).clamp(4., 16.).min(w.min(h) * 0.5);
        for (i, pixel) in tile.data_mut().chunks_exact_mut(4).enumerate() {
            let u = ((left as usize + i % width) as f32 + 0.5) / scale - x;
            let v = ((top as usize + i / width) as f32 + 0.5) / scale - y;
            let dx = u - 0.5 * w;
            let dy = v - 0.5 * h;
            let a = dx.abs() - w * 0.5 + r;
            let b = dy.abs() - h * 0.5 + r;
            let corner = (a.max(0.).powi(2) + b.max(0.).powi(2)).sqrt();
            let depth = r - corner - a.max(b).min(0.);
            let coverage = unit(0.5 + depth * scale);
            if depth < 1. {
                let shadow = unit(1. + depth / (11. + 4. * dy.signum()));
                over(pixel, [0, 9, 21], (shadow * shadow * 88.) as u8);
            }
            if coverage == 0. {
                continue;
            }
            let (nx, ny) = if corner > 0. {
                (
                    dx.signum() * a.max(0.) / corner,
                    dy.signum() * b.max(0.) / corner,
                )
            } else if a > b {
                (dx.signum(), 0.)
            } else {
                (0., dy.signum())
            };
            let t = unit(1. - depth / bevel);
            let bend = t * t * bevel;
            let incident = -0.49 * nx - 0.87 * ny;
            let spec = incident.powi(4);
            let rim = unit((0.9 - depth) * scale + 0.5);
            let shine = rim * (61. + 119. * spec) + t.powi(4) * (8. + 39. * spec) + t * t * 13.;
            let mut rgb = [0u8; 3];
            for k in 0..3 {
                let offset = bend * (0.96 + k as f32 * 0.073);
                let c = frost.sample(u + 20. - nx * offset, v + 20. - ny * offset, k);
                let tint = [17., 32., 46.][k];
                rgb[k] = (tint + c * (0.38 + 0.34 * t * t) + shine + 10. * unit(1. - v / h)) as u8;
            }
            over(pixel, rgb, ((196. + 26. * t + 33. * rim) * coverage) as u8);
        }
        tile
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dpi_and_clipping() {
        let mut c = Canvas::new(101, 50, 1.5, 0, 0, 1920, 1080);
        assert_eq!((c.pix.width(), c.pix.height()), (152, 75));
        c.glass(-10., -10., 130., 75., 25.);
        c.line(0., 0., 30., 20., 2., 0xffffffff);
        c.rect(30., 6., 64., 34., 20., 0x00224477);
        c.center(60., 20., 14., "A", 0xffffffff);
        assert!(c
            .pix
            .data()
            .chunks_exact(4)
            .all(|p| p[..3].iter().all(|c| *c <= p[3])));
    }
    #[test]
    fn glass_repeats_and_tracks_screen_position() {
        let render = |origin| {
            let mut c = Canvas::new(90, 72, 1., origin, 0, 1366, 768);
            c.glass(12., 12., 66., 48., 18.);
            c.pix
        };
        let a = render(40);
        assert_eq!(a.data(), render(40).data());
        assert!(a.data() != render(750).data());
        assert_eq!(a.data()[3], 0);
        assert_eq!(a.data()[(90 * 36 + 45) * 4 + 3], 196);
    }
    #[test]
    fn alpha_composites() {
        let mut px = [0; 4];
        over(&mut px, [255, 0, 0], 128);
        over(&mut px, [0, 255, 0], 128);
        assert_eq!(px, [64, 128, 0, 192]);
    }
}
