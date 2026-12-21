//! Event-driven, CPU-only art for small, premultiplied RGBA windows.
//! Coordinates are logical pixels. Glass samples our own procedural wallpaper,
//! never screenshots or another application's windows.
use fontdue::Font;
use std::{cell::RefCell, collections::VecDeque, sync::OnceLock};
use tiny_skia::{FillRule, LineCap, Paint, PathBuilder, Pixmap, PixmapPaint, Stroke, Transform};

fn unit(x: f32) -> f32 {
    x.clamp(0., 1.)
}

// The same normalized skyline drives the glass samples and the optional BMP.
// Store only silhouettes, plus a small low-frequency cloud map. No allocation
// on resize and no full-sized wallpaper texture kept in the process.
type Rgb = [f32; 3];
const COLS: usize = 4096;
const AIR: usize = 256;
struct Landscape {
    height: Vec<[f32; 8]>,
    clouds: Vec<u8>,
    mist: [[(f32, f32); 5]; 7],
    birds: [(f32, f32, f32); 6],
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
fn tint(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|k| mix(a[k], b[k], t))
}

impl Landscape {
    fn new() -> Self {
        let mut seed = 4587u32;
        let mut random = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed as f32 / 4294967296.
        };
        let mut clouds = vec![0u8; (AIR + 1) * (AIR + 1)];
        for _ in 0..60 {
            let (x, y) = (random(), random() * 0.56);
            let sy = 0.02 + random() * 0.06;
            let radius = 0.12 + random() * 0.27;
            for (row, strip) in clouds
                .as_chunks_mut::<{ AIR + 1 }>()
                .0
                .iter_mut()
                .enumerate()
            {
                let dy = (row as f32 / AIR as f32 - y) * 0.58 / sy;
                if dy.abs() >= radius {
                    continue;
                }
                for (col, alpha) in strip.iter_mut().enumerate() {
                    let dx = col as f32 / AIR as f32 - x;
                    let edge = unit(1. - (dx * dx + dy * dy).sqrt() / radius);
                    *alpha = mix(f32::from(*alpha), 255., 0.075 * edge).round() as u8;
                }
            }
        }
        let mut height = vec![[0.; 8]; COLS + 1];
        let mut mist = [[(0., 0.); 5]; 7];
        // Fixed design coordinates keep the ridges, valley and flocks in the
        // same place across previews, monitors, and different display scales.
        const W: usize = 1024;
        const H: f32 = 594.;
        for layer in 0..8 {
            let k = layer as f32;
            let base = 0.495 + k * 0.065;
            let (a, b) = (random() * 8., random() * 9.);
            let mut ridge = [0.; W + 1];
            for octave in 0..=10 {
                let frequency = 1 << octave;
                let strength = 0.077 / (frequency as f32).powf(0.79);
                let (mut last, mut next) = (random() - 0.5, random() - 0.5);
                for (x, h) in ridge.iter_mut().enumerate() {
                    let phase = x * frequency * 4;
                    if x > 0 && phase / W != (phase - frequency * 4) / W {
                        last = next;
                        next = random() - 0.5;
                    }
                    *h += mix(last, next, (phase % W) as f32 / W as f32) * strength;
                }
            }
            for (x, h) in ridge.iter_mut().enumerate() {
                let u = x as f32 / W as f32;
                *h += base
                    + (a + u * 6. + k).sin() * (0.066 + k * 0.006)
                    + (b + u * 10.).cos() * 0.024
                    - (u - 0.36).abs() * 0.22;
            }
            for (i, h) in height.iter_mut().enumerate() {
                let at = (i * W / COLS).min(W - 1);
                let local = i as f32 * W as f32 / COLS as f32 - at as f32;
                h[layer] = mix(ridge[at], ridge[at + 1], local);
            }
            if layer > 4 {
                let size = H * 0.003 * (1. + k * k / 8.);
                let mut x = 0.;
                while x < W as f32 {
                    let top = ridge[x as usize];
                    let tree = size * (0.35 + random());
                    let start = ((x - tree * 0.15) * 4.) as usize;
                    let end = (((x + tree * 0.15) * 4.).ceil() as usize).min(COLS);
                    for (j, h) in height[start..=end].iter_mut().enumerate() {
                        let dx = ((start + j) as f32 * 0.25 - x).abs();
                        h[layer] = h[layer].min(top + (dx / 0.15 - tree) / H);
                    }
                    x += 1. + random() * size * 0.09;
                }
            }
            if let Some(bank) = mist.get_mut(layer) {
                *bank = std::array::from_fn(|_| (random(), base + 0.089 + random() * 0.05));
            }
        }
        let birds = std::array::from_fn(|_| {
            (
                0.21 + random() * 0.128,
                0.31 + random() * 0.12,
                0.002 + random() * 0.003,
            )
        });
        Self {
            height,
            clouds,
            mist,
            birds,
        }
    }

    fn sky(&self, u: f32, v: f32, aspect: f32, h: f32) -> Rgb {
        let colors = [
            [53., 71., 107.],
            [137., 111., 143.],
            [220., 156., 154.],
            [255., 200., 151.],
            [182., 132., 139.],
        ];
        let dx = 0.05 * aspect;
        let phase = unit(((u - 0.3) * aspect * dx + v * 0.74) / (dx * dx + 0.74 * 0.74)) * 4.;
        let i = (phase as usize).min(3);
        let mut col = tint(colors[i], colors[i + 1], phase - i as f32);
        let radius = (((u - 0.34) * aspect).powi(2) + (v - 0.41).powi(2)).sqrt();
        let dist = radius / aspect;
        let haze = unit(dist / 0.23);
        col = tint(
            col,
            tint([255., 179., 103.], [255., 240., 217.], haze),
            mix(0.74, 0.16, haze) * unit(2. - dist / 0.23),
        );
        let halo = unit(1. - dist / 0.12);
        col = tint(col, [255., 238., 196.], halo * 0.79);
        col = tint(col, [255., 245., 216.], unit(0.5 + (0.035 - radius) * h));
        let x = u * AIR as f32;
        let y = v * AIR as f32;
        let at = (x as usize).min(AIR - 1) + (y as usize).min(AIR - 1) * (AIR + 1);
        let row = |i| {
            mix(
                f32::from(self.clouds[i]),
                f32::from(self.clouds[i + 1]),
                x.fract(),
            ) / 255.
        };
        col = tint(
            col,
            [255., 246., 228.],
            mix(row(at), row(at + AIR + 1), y.fract()),
        );
        if (0.30..0.44).contains(&v) && (0.2..0.35).contains(&u) {
            for &(x, y, size) in &self.birds {
                let z = (u - x) / size;
                if z.abs() < 1. {
                    let dy = (0.72 * z.abs() - 0.18 * z * z + 0.1 * z) * size * aspect;
                    let ink = unit((0.00049 * aspect - (v - y + dy).abs()) * h + 0.5);
                    col = tint(col, [29., 36., 51.], ink * 0.6);
                }
            }
        }
        col
    }

    fn sample(&self, u: f32, v: f32, aspect: f32, h: f32) -> Rgb {
        const LAYERS: [Rgb; 8] = [
            [195., 137., 137.],
            [181., 121., 123.],
            [152., 102., 114.],
            [124., 84., 107.],
            [96., 73., 97.],
            [67., 60., 88.],
            [45., 48., 76.],
            [24., 31., 56.],
        ];
        let x = u * COLS as f32;
        let i = (x as usize).min(COLS - 1);
        let mut front = [0.; 3];
        let mut through = 1.;
        // Walk near to far. Most pixels need one color, except for a narrow
        // anti-aliased strip at the horizon of each mountain range.
        for k in (0..8).rev() {
            let edge = mix(self.height[i][k], self.height[i + 1][k], x - i as f32);
            // Widen the antialias band along steep pine silhouettes.
            let coverage_scale = if k >= 5 {
                let slope =
                    (self.height[i + 1][k] - self.height[i][k]).abs() * COLS as f32 / aspect;
                h / slope.max(1.)
            } else {
                h
            };
            let cover = unit((v - edge) * coverage_scale + 0.5);
            if cover == 0. {
                continue;
            }
            let mut color = LAYERS[k];
            if let Some(bank) = self.mist.get(k) {
                for &(x, y) in bank {
                    let dy = (v - y) * 10. / aspect;
                    if dy.abs() < 0.38 {
                        let strength = unit(1. - ((u - x).powi(2) + dy * dy).sqrt() / 0.38);
                        color = tint(color, [255., 230., 211.], strength * 0.165);
                    }
                }
            }
            front =
                std::array::from_fn(|channel| front[channel] + color[channel] * through * cover);
            through *= 1. - cover;
            if through == 0. {
                return front;
            }
        }
        let sky = self.sky(u, v, aspect, h);
        std::array::from_fn(|k| front[k] + sky[k] * through)
    }
}

pub fn wallpaper(x: f32, y: f32, sw: f32, sh: f32) -> [u8; 3] {
    static SCENE: OnceLock<Landscape> = OnceLock::new();
    let (w, h) = (sw.max(1.), sh.max(1.));
    let scene = SCENE.get_or_init(Landscape::new);
    let col = scene.sample(unit(1. - (x + 0.5) / w), unit((y + 0.5) / h), w / h, h);
    let mut hash = (x as u32).wrapping_mul(0x9e3779b9) ^ (y as u32).wrapping_mul(0x85ebca6b);
    hash = (hash ^ (hash >> 16)).wrapping_mul(0x7feb352d);
    let grain = ((hash & 255) + (hash >> 24)) as f32 * 0.022 - 5.61;
    col.map(|v| (v * 0.882 + grain + 0.9) as u8)
}

pub struct Canvas {
    pub pix: Pixmap,
    pub scale: f32,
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
    const STEP: f32 = 12.;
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
        for step in [1, stride, 1, stride, 1, stride, 1, stride] {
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
    fn sample(&self, x: f32, y: f32) -> Rgb {
        let u = x.max(0.) / Self::STEP;
        let v = y.max(0.) / Self::STEP;
        let i = u as usize + v as usize * self.stride;
        let a = u.fract();
        let b = v.fract();
        let row = |p: usize| tint(self.rgb[p], self.rgb[p + 1], a);
        tint(row(i), row(i + self.stride), b)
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
        let bevel = (r * 0.4).clamp(3., 9.).min(w.min(h) * 0.5);
        for (i, pixel) in tile
            .data_mut()
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .enumerate()
        {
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
                over(pixel, [0, 9, 21], (shadow * shadow * 62.) as u8);
            }
            if coverage == 0. {
                continue;
            }
            let wash = unit(1. - 2. * (0.62 * u / w + 0.38 * v / h)) * 26.;
            let compose = |backdrop: Rgb, gain: f32, shine: f32| {
                // Lift deep blues and temper the lightest areas for white text.
                let light = unit((backdrop[1] - 35.) / 100.);
                let base = tint([18., 32., 55.], [11., 15., 29.], light);
                let glare = unit((backdrop[1] - 106.) / 72.);
                let gain = gain * (1. - 0.18 * glare);
                let rgb =
                    std::array::from_fn(|k| (base[k] + backdrop[k] * gain + shine + wash) as u8);
                (rgb, 196. + 32. * glare)
            };
            // Flat interior needs only one interpolation for all three channels.
            if depth >= bevel.max(3.) {
                let (rgb, alpha) = compose(frost.sample(u + 20., v + 20.), 0.43, 0.);
                over(pixel, rgb, alpha as u8);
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
            let spec = incident.powi(4) * if incident > 0. { 1. } else { 0.55 };
            let rim = unit((0.9 - depth) * scale + 0.5);
            let shine = rim * (40. + 69. * spec) + t.powi(4) * (4. + 11. * spec) + t * t * 5.;
            let backdrop: Rgb = std::array::from_fn(|k| {
                let offset = bend * (0.96 + k as f32 * 0.073);
                frost.sample(u + 20. - nx * offset, v + 20. - ny * offset)[k]
            });
            let (rgb, alpha) = compose(backdrop, 0.43 + 0.10 * t * t, shine);
            over(
                pixel,
                rgb,
                ((alpha + 26. * t + 33. * rim).min(255.) * coverage) as u8,
            );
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
            .as_chunks::<4>()
            .0
            .iter()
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
        let mut bright = Canvas::new(90, 72, 1., 856, 264, 1366, 768);
        bright.glass(12., 12., 66., 48., 18.);
        assert!(bright.pix.data()[(90 * 36 + 45) * 4 + 3] >= 220);
    }
    #[test]
    fn sunset_landmarks_and_resolution_independence() {
        for (w, h) in [
            (1024., 594.),
            (1920., 1080.),
            (2560., 1600.),
            (3840., 2160.),
        ] {
            let sample = |u: f32, v: f32| wallpaper(u * w, v * h, w, h);
            let sun = sample(0.66, 0.41);
            assert!(sun[0] > 210 && sun[1] > 200 && sun[2] > 175);
            let dusk = sample(0.94, 0.05);
            assert!(dusk[2] > dusk[0] && dusk[2] < 155);
            let forest = sample(0.88, 0.92);
            assert!(forest[0] < 35 && forest[2] < 65);
        }
    }
    #[test]
    fn glass_cache_stays_bounded_across_layouts() {
        for y in 0..16 {
            let mut c = Canvas::new(220, 158, 1.75, 0, y, 1440, 900);
            c.glass(6., 6., 208., 146., 18.);
        }
        GLASS.with(|cache| {
            let tiles = cache.borrow();
            assert!(tiles.len() < 16);
            assert!(tiles.iter().map(|(_, p)| p.data().len()).sum::<usize>() <= 6 * 1024 * 1024);
        });
    }
    #[test]
    fn alpha_composites() {
        let mut px = [0; 4];
        over(&mut px, [255, 0, 0], 128);
        over(&mut px, [0, 255, 0], 128);
        assert_eq!(px, [64, 128, 0, 192]);
    }
}
