//! One snapshot per reveal. The lower edge groups apps while the left edge
//! lists individual windows. Both pick by snapshot index, never by title.
use crate::art::Canvas;
use std::collections::HashMap;
use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};

const INK: u32 = 0xffff_ffff;
const MUTED: u32 = 0xf0f3_ffcb;
const MARGIN: i32 = 10;
const ROW: i32 = 50;
const HEADER: i32 = 46;
const FOOTER: i32 = 40;
const RAIL_WIDTH: i32 = 260;
const BAR_HEIGHT: i32 = 72;
const BACK: i32 = 66;
const ARROW: i32 = 38;

pub struct Window {
    #[cfg_attr(not(windows), allow(dead_code))]
    pub id: usize,
    #[cfg_attr(not(windows), allow(dead_code))]
    pub pid: u32,
    pub key: String,
    pub name: String,
    pub title: String,
    pub icon: Option<Pixmap>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    None,
    Redraw,
    Close,
    Activate(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Group(usize),
    Window(usize),
    Back,
    Prev,
    Next,
    Close,
}

struct Button {
    target: Target,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}
impl Button {
    fn contains(&self, x: i32, y: i32) -> bool {
        (self.x..self.x + self.w).contains(&x) && (self.y..self.y + self.h).contains(&y)
    }
    fn preview_rect(&self) -> (i32, i32, i32, i32) {
        (self.x + 7, self.y + self.h / 2 - 18, 50, 36)
    }
}

pub struct Switcher {
    pub windows: Vec<Window>,
    groups: Vec<Vec<usize>>,
    side: bool,
    selected: Option<usize>,
    page: usize,
    pages: usize,
    apps_page: usize,
    hot: Option<Target>,
    size: (i32, i32),
    buttons: Vec<Button>,
}

impl Default for Switcher {
    fn default() -> Self {
        Self::new(Vec::new(), false, 620, 520)
    }
}

impl Switcher {
    pub fn new(windows: Vec<Window>, side: bool, screen_w: i32, screen_h: i32) -> Self {
        let mut groups: Vec<Vec<usize>> = Vec::new();
        if !side {
            let mut keys = HashMap::new();
            for (i, win) in windows.iter().enumerate() {
                let g = keys.entry(win.key.as_str()).or_insert_with(|| {
                    groups.push(Vec::new());
                    groups.len() - 1
                });
                groups[*g].push(i);
            }
        }
        let size = if side {
            let available = (screen_h - 140 - 2 * MARGIN - HEADER).max(ROW + FOOTER);
            let rows = windows.len().max(1) as i32;
            let height = if rows <= available / ROW {
                rows * ROW
            } else {
                (available - FOOTER) / ROW * ROW + FOOTER
            };
            (RAIL_WIDTH, 2 * MARGIN + HEADER + height)
        } else {
            // Keep the same bounds while drilling into a group. This avoids
            // moving the bar away from the mouse when its contents change.
            let min_w = match groups.iter().map(Vec::len).max() {
                Some(3..) => 548,
                Some(2) => 404,
                _ => 204,
            };
            let w = (groups.len() as i32 * 144 + 32).clamp(min_w, 1000);
            (w.min((screen_w - 16).max(300)), BAR_HEIGHT)
        };
        let mut result = Self {
            windows,
            groups,
            side,
            selected: None,
            page: 0,
            pages: 1,
            apps_page: 0,
            hot: None,
            size,
            buttons: Vec::new(),
        };
        result.layout();
        result
    }
    pub fn size(&self) -> (i32, i32) {
        self.size
    }

    /// Visible rail slots in logical coordinates. DWM can layer thumbnails on
    /// top of the fallback icons without Tide reading any window contents.
    #[cfg(any(windows, test))]
    pub fn previews(&self) -> Vec<(usize, i32, i32, i32, i32)> {
        if !self.side {
            return Vec::new();
        }
        self.buttons
            .iter()
            .filter_map(|b| {
                let Target::Window(i) = b.target else {
                    return None;
                };
                let (x, y, w, h) = b.preview_rect();
                Some((i, x, y, w, h))
            })
            .collect()
    }

    fn add(&mut self, target: Target, x: i32, y: i32, w: i32, h: i32) {
        self.buttons.push(Button { target, x, y, w, h });
    }

    // Layout runs only on open, page changes or drilling into a group.
    // Hit testing and drawing share these exact rectangles.
    fn layout(&mut self) {
        self.buttons.clear();
        self.hot = None;
        let (w, h) = self.size;
        let len = if self.side {
            self.windows.len()
        } else if let Some(g) = self.selected {
            self.groups[g].len()
        } else {
            self.groups.len()
        };
        let mut left = 16 + if self.selected.is_some() { BACK } else { 0 };
        let mut right = w - 16;
        let capacity = if self.side {
            let body = h - 2 * MARGIN - HEADER;
            let footer = if len > (body / ROW) as usize {
                FOOTER
            } else {
                0
            };
            (body - footer) / ROW
        } else {
            let pitch = if self.selected.is_some() { 140 } else { 128 };
            let space = right - left;
            let nav = if len > (space / pitch) as usize {
                2 * ARROW
            } else {
                0
            };
            (space - nav) / pitch
        }
        .max(1) as usize;
        self.pages = len.div_ceil(capacity).max(1);
        self.page = self.page.min(self.pages - 1);
        let start = self.page * capacity;
        let n = (len - start).min(capacity) as i32;
        if self.side {
            self.add(Target::Close, w - 52, 14, 36, 36);
            if self.pages > 1 {
                if self.page > 0 {
                    self.add(Target::Prev, 19, h - 50, 44, 36);
                }
                if self.page + 1 < self.pages {
                    self.add(Target::Next, w - 63, h - 50, 44, 36);
                }
            }
            for i in 0..n {
                self.add(
                    Target::Window(start + i as usize),
                    16,
                    MARGIN + HEADER + i * ROW,
                    w - 32,
                    ROW - 2,
                );
            }
        } else {
            if self.selected.is_some() {
                self.add(Target::Back, 16, 16, BACK - 4, 40);
            }
            if self.pages > 1 {
                if self.page > 0 {
                    self.add(Target::Prev, left, 16, ARROW - 2, 40);
                }
                if self.page + 1 < self.pages {
                    self.add(Target::Next, right - ARROW + 2, 16, ARROW - 2, 40);
                }
                left += ARROW;
                right -= ARROW;
            }
            for i in 0..n {
                let idx = start + i as usize;
                let t = match self.selected {
                    Some(g) => Target::Window(self.groups[g][idx]),
                    None => Target::Group(idx),
                };
                let x = left + (right - left) * i / n;
                let end = left + (right - left) * (i + 1) / n;
                self.add(t, x + 1, 16, end - x - 2, 40);
            }
        }
    }
    fn target(&self, x: i32, y: i32) -> Option<Target> {
        self.buttons
            .iter()
            .find(|b| b.contains(x, y))
            .map(|b| b.target)
    }
    pub fn hover(&mut self, x: i32, y: i32) -> bool {
        let next = self.target(x, y);
        if self.hot == next {
            return false;
        }
        self.hot = next;
        true
    }
    pub fn page(&mut self, delta: i32) -> bool {
        let dest = self
            .page
            .saturating_add_signed(delta as isize)
            .min(self.pages - 1);
        if dest == self.page {
            return false;
        }
        self.page = dest;
        self.layout();
        true
    }
    pub fn click(&mut self, x: i32, y: i32) -> Outcome {
        match self.target(x, y) {
            None => return Outcome::None,
            Some(Target::Close) => return Outcome::Close,
            Some(Target::Window(i)) => return Outcome::Activate(i),
            Some(Target::Group(g)) => {
                if self.groups[g].len() == 1 {
                    return Outcome::Activate(self.groups[g][0]);
                }
                self.selected = Some(g);
                self.apps_page = self.page;
                self.page = 0;
                self.layout();
            }
            Some(Target::Back) => {
                self.selected = None;
                self.page = self.apps_page;
                self.layout();
            }
            Some(Target::Prev) => {
                self.page(-1);
            }
            Some(Target::Next) => {
                self.page(1);
            }
        }
        self.hover(x, y);
        Outcome::Redraw
    }
    pub fn draw(&self, c: &mut Canvas) {
        let (w, h) = (self.size.0 as f32, self.size.1 as f32);
        // A one-alpha bridge keeps Win32 mouse tracking across the shadow.
        c.rect(0., 0., w, h, 0., 1);
        c.glass(
            10.,
            10.,
            w - 20.,
            h - 20.,
            if self.side { 22. } else { 20. },
        );
        if self.side {
            c.text(29., 34., 13., "Windows", INK);
            let count = self.windows.len().to_string();
            let width = c.measure(11.5, &count) + 13.;
            c.rect(100., 25., width, 18., 9., 0xffffff20);
            c.center(100. + width * 0.5, 34., 11.5, &count, MUTED);
            if self.pages > 1 {
                c.center(
                    w / 2.,
                    h - 32.,
                    12.,
                    &format!("{} / {}", self.page + 1, self.pages),
                    MUTED,
                );
            }
        }
        if self.windows.is_empty() {
            c.center(
                w / 2.,
                if self.side { 79. } else { 36. },
                13.,
                "No open windows",
                MUTED,
            );
        }
        for b in &self.buttons {
            let (x, y, width, height) = (b.x as f32, b.y as f32, b.w as f32, b.h as f32);
            let (cx, cy) = (x + width / 2., y + height / 2.);
            let hot = self.hot == Some(b.target);
            if hot {
                c.rect(x, y, width, height, 13., 0xffffff25);
            }
            match b.target {
                Target::Close => {
                    c.line(cx - 4., cy - 4., cx + 4., cy + 4., 1.4, INK);
                    c.line(cx - 4., cy + 4., cx + 4., cy - 4., 1.4, INK);
                }
                Target::Prev | Target::Next => {
                    chevron(c, cx, cy, b.target == Target::Next);
                }
                Target::Back => {
                    let g = self.selected.expect("back button needs a group");
                    chevron(c, x + 12., cy, false);
                    icon(c, &self.windows[self.groups[g][0]], x + 26., cy, 23.);
                    c.line(
                        x + width + 1.,
                        cy - 11.,
                        x + width + 1.,
                        cy + 11.,
                        1.,
                        0xffffff3a,
                    );
                }
                Target::Group(g) => {
                    let group = &self.groups[g];
                    let win = &self.windows[group[0]];
                    let badge = if group.len() > 1 {
                        group.len().to_string()
                    } else {
                        String::new()
                    };
                    let extra = if badge.is_empty() {
                        0.
                    } else {
                        c.measure(11., &badge) + 20.
                    };
                    let name = fit(c, &win.name, 13., width - 47. - extra);
                    let text = c.measure(13., &name);
                    let l = cx - (34. + text + extra) / 2.;
                    icon(c, win, l, cy, 25.);
                    c.text(l + 34., cy, 13., &name, INK);
                    if extra > 0. {
                        let start = l + 34. + text + 8.;
                        c.rect(start, cy - 9., extra - 8., 18., 9., 0xffffff24);
                        c.center(start + (extra - 8.) / 2., cy, 11., &badge, INK);
                    }
                }
                Target::Window(i) => {
                    let win = &self.windows[i];
                    if self.side {
                        let (ix, iy, iw, ih) = b.preview_rect();
                        c.rect(ix as f32, iy as f32, iw as f32, ih as f32, 8., 0xffffff19);
                        icon(c, win, ix as f32 + (iw as f32 - 26.) / 2., cy, 26.);
                        let title = fit(c, &win.title, 12.5, width - 76.);
                        let app = fit(c, &win.name, 11., width - 76.);
                        c.text(x + 67., cy - 8., 12.5, &title, INK);
                        c.text(x + 67., cy + 9., 11., &app, MUTED);
                    } else {
                        if !hot {
                            c.rect(x + 1., y + 2., width - 2., height - 4., 11., 0xffffff10);
                        }
                        let title = fit(c, &win.title, 12.5, width - 20.);
                        c.center(cx, cy, 12.5, &title, INK);
                    }
                }
            }
        }
    }
}

fn chevron(c: &mut Canvas, cx: f32, cy: f32, right: bool) {
    let d = if right { 2.5 } else { -2.5 };
    c.line(cx - d, cy - 5., cx + d, cy, 1.6, INK);
    c.line(cx + d, cy, cx - d, cy + 5., 1.6, INK);
}

fn icon(c: &mut Canvas, win: &Window, x: f32, cy: f32, size: f32) {
    let y = cy - size / 2.;
    if let Some(p) = &win.icon {
        let s = c.scale;
        let transform = Transform::from_row(
            size * s / p.width() as f32,
            0.,
            0.,
            size * s / p.height() as f32,
            (x * s).round(),
            (y * s).round(),
        );
        let paint = PixmapPaint {
            quality: FilterQuality::Bilinear,
            ..Default::default()
        };
        c.pix.draw_pixmap(0, 0, p.as_ref(), &paint, transform, None);
    } else {
        let palette = [
            0x1688cbee, 0xc67735ee, 0x6478ddee, 0xc64073ee, 0x088c85ee, 0x8459bfee,
        ];
        let i = win
            .key
            .bytes()
            .fold(0usize, |i, b| (i * 31 + b as usize) % palette.len());
        c.rect(x, y, size, size, 7., 0xffffff70);
        c.rect(x + 0.7, y + 0.7, size - 1.4, size - 1.4, 6.3, palette[i]);
        let letter = win
            .name
            .chars()
            .find(|c| c.is_alphanumeric())
            .unwrap_or('?');
        c.center(x + size / 2., cy, 13., &letter.to_string(), INK);
    }
}

fn fit(c: &Canvas, text: &str, size: f32, max: f32) -> String {
    let clean: String = text.chars().filter(|ch| !ch.is_control()).collect();
    if c.measure(size, &clean) <= max {
        return clean;
    }
    let limit = max - c.measure(size, "…");
    if limit < 0. {
        return String::new();
    }
    let mut width = 0.;
    let mut s = String::new();
    for ch in clean.chars() {
        width += c.measure(size, ch.encode_utf8(&mut [0; 4]));
        if width > limit {
            break;
        }
        s.push(ch)
    }
    s.push('…');
    s
}

// Stand-in glyphs for the offscreen preview. The Windows executable only
// renders icons supplied by the OS and the fallback monograms above.
#[cfg(any(not(windows), test))]
fn sample_icon(name: &str) -> Pixmap {
    let mut c = Canvas::new(24, 24, 2., 0, 0, 24, 24);
    let color = match name {
        "Edge" => 0x00a2caff,
        "Notes" => 0xff9c44ff,
        "Files" => 0x4e88ecff,
        _ => 0xe44876ff,
    };
    c.rect(0., 0., 24., 24., 7., 0xffffff97);
    c.rect(0.5, 0.5, 23., 23., 6.5, color);
    match name {
        "Edge" => {
            c.rect(5., 5., 14., 14., 7., INK);
            c.rect(6., 6., 12., 12., 6., color);
            c.rect(9., 5., 6., 14., 3., INK);
            c.rect(10., 6., 4., 12., 2., color);
            c.line(6., 12., 18., 12., 1., INK);
        }
        "Notes" => {
            c.rect(6., 5., 12., 14., 2., INK);
            c.rect(7., 6., 10., 12., 1., color);
            for y in [8., 12., 16.] {
                c.line(5., y, 8., y, 1., INK);
            }
            c.line(11.5, 13., 18., 6.5, 4., color);
            c.line(11.5, 13., 18., 6.5, 2., INK);
        }
        "Files" => {
            c.rect(5., 6., 6., 4., 1.5, INK);
            c.rect(5., 8., 14., 10., 2., INK);
            c.rect(6., 7., 4., 4., 0.5, color);
            c.rect(6., 9., 12., 8., 1., color);
        }
        _ => {
            c.rect(7., 14., 6., 5., 2.5, INK);
            c.line(12.3, 16., 12.3, 5., 1.4, INK);
            c.line(12.3, 5., 17., 8., 1.4, INK);
        }
    }
    c.pix
}

// Desktop preview fixture. No synthetic entries are included in Windows builds.
#[cfg(any(not(windows), test))]
pub fn sample(side: bool, screen_w: i32, screen_h: i32) -> Switcher {
    let windows = [
        ("Edge", "Trip planner"),
        ("Notes", "Ideas"),
        ("Files", "Documents"),
        ("Edge", "Research"),
        ("Music", "Now playing"),
    ]
    .into_iter()
    .enumerate()
    .map(|(id, (name, title))| Window {
        id,
        pid: id as u32,
        key: name.into(),
        name: name.into(),
        title: title.into(),
        icon: Some(sample_icon(name)),
    })
    .collect();
    Switcher::new(windows, side, screen_w, screen_h)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn many(n: usize, groups: usize, side: bool) -> Switcher {
        let windows = (0..n)
            .map(|id| Window {
                id,
                pid: id as u32,
                key: format!("key-{}", id % groups),
                name: "Identical name".into(),
                title: "Same title".into(),
                icon: None,
            })
            .collect();
        Switcher::new(windows, side, 620, 520)
    }
    fn click(s: &mut Switcher, t: Target) -> Outcome {
        let b = s
            .buttons
            .iter()
            .find(|b| b.target == t)
            .expect("missing button");
        s.click(b.x + b.w / 2, b.y + b.h / 2)
    }

    #[test]
    fn grouped_windows_stay_on_bottom_and_back_returns_to_apps() {
        let mut s = sample(false, 620, 520);
        let size = s.size();
        assert_eq!(s.groups, vec![vec![0, 3], vec![1], vec![2], vec![4]]);
        assert_eq!(s.buttons.len(), 4);
        assert_eq!(s.click(80, 36), Outcome::Redraw);
        assert_eq!(s.size(), size);
        assert!(s.previews().is_empty());
        assert_eq!(click(&mut s, Target::Window(3)), Outcome::Activate(3));
        assert_eq!(click(&mut s, Target::Back), Outcome::Redraw);
        assert_eq!(click(&mut s, Target::Group(3)), Outcome::Activate(4));
    }

    #[test]
    fn distinct_keys_and_nonadjacent_windows_survive_paging() {
        let mut s = many(50, 10, false);
        assert_eq!(s.groups.len(), 10);
        assert!(s.page(i32::MAX));
        let app_page = s.page;
        assert!(!s.page(1));
        assert_eq!(click(&mut s, Target::Group(9)), Outcome::Redraw);
        assert_eq!(s.page, 0);
        assert_eq!(click(&mut s, Target::Next), Outcome::Redraw);
        assert_eq!(click(&mut s, Target::Window(49)), Outcome::Activate(49));
        assert_eq!(click(&mut s, Target::Prev), Outcome::Redraw);
        assert!(!s.page(-1));
        assert_eq!(click(&mut s, Target::Back), Outcome::Redraw);
        assert_eq!(s.page, app_page);
    }

    #[test]
    fn rail_previews_match_every_window_across_pages() {
        let mut s = many(43, 2, true);
        let mut count = 0;
        loop {
            for (i, x, y, w, h) in s.previews() {
                assert_eq!(i, count);
                assert_eq!(s.click(x, y), Outcome::Activate(i));
                assert_eq!(s.click(x + w - 1, y + h - 1), Outcome::Activate(i));
                count += 1;
            }
            if !s.page(1) {
                break;
            }
        }
        assert_eq!(count, 43);
        assert_eq!(click(&mut s, Target::Close), Outcome::Close);
    }
    #[test]
    fn empty_state_and_hover_do_not_activate_anything() {
        let mut s = Switcher::default();
        assert_eq!(s.click(100, 36), Outcome::None);
        assert!(!s.page(1));
        let mut s = sample(true, 620, 520);
        assert!(!s.hover(0, 0));
        assert!(s.hover(40, 80));
        assert!(!s.hover(41, 82));
        assert!(s.hover(41, 130));
        assert!(s.hover(-1, -1));
        assert_eq!(s.click(1, 1), Outcome::None);
        assert_eq!(s.click(1000, 1000), Outcome::None);
    }
    #[test]
    fn load_1000_snapshots_and_large_groups() {
        for n in 0..1000 {
            let mut s = many(128, 16, n % 2 == 0);
            assert!(s.page(i32::MAX));
            assert!(!s.page(1));
            if s.side {
                assert_eq!(s.previews().last().unwrap().0, 127);
                assert_eq!(click(&mut s, Target::Window(127)), Outcome::Activate(127));
            } else {
                assert_eq!(click(&mut s, Target::Group(15)), Outcome::Redraw);
                assert!(s.page(i32::MAX));
                assert_eq!(click(&mut s, Target::Window(127)), Outcome::Activate(127));
            }
        }
    }

    #[test]
    fn buttons_in_bounds_and_nonoverlapping() {
        for n in 0..40 {
            for side in [true, false] {
                let mut s = many(n, 15, side);
                loop {
                    let (w, h) = s.size();
                    assert!(w <= 620 && h <= 380);
                    for (i, b) in s.buttons.iter().enumerate() {
                        assert!(
                            b.x >= MARGIN
                                && b.y >= MARGIN
                                && b.x + b.w <= w - MARGIN
                                && b.y + b.h <= h - MARGIN
                        );
                        for other in &s.buttons[..i] {
                            assert!(
                                b.x + b.w <= other.x
                                    || other.x + other.w <= b.x
                                    || b.y + b.h <= other.y
                                    || other.y + other.h <= b.y
                            );
                        }
                    }
                    if !s.page(1) {
                        break;
                    }
                }
            }
        }
    }

    #[test]
    fn unicode_labels_fit_and_native_icons_scale() {
        for scale in [1., 1.25, 1.5, 1.75, 2.] {
            let mut s = sample(true, 620, 520);
            let (w, h) = s.size();
            let mut c = Canvas::new(w, h, scale, 8, 80, 620, 520);
            let label = fit(
                &c,
                "音楽 🦀 café — A very long title with a newline\n",
                13.,
                68.,
            );
            assert!(label.ends_with('…'));
            assert!(c.measure(13., &label) <= 68.01);
            let mut p = Pixmap::new(48, 48).unwrap();
            p.fill(tiny_skia::Color::from_rgba8(10, 160, 32, 255));
            s.windows[0].icon = Some(p);
            s.draw(&mut c);
            let pos = (80. * scale) as usize * c.pix.width() as usize + (48. * scale) as usize;
            assert_eq!(&c.pix.data()[pos * 4..pos * 4 + 4], &[10, 160, 32, 255]);
            assert!(c
                .pix
                .data()
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| p[3] > 0 && p[..3].iter().all(|&v| v <= p[3])));
        }
    }
}
