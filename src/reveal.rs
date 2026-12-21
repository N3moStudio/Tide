//! Bounds and timing shared by the native windows and the offscreen renderer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Bottom,
    Left,
}

pub const DWELL: u32 = 80;
pub const GRACE: u32 = 345;
pub const ENTER: u32 = 280;
pub const EXIT_MS: u32 = 205;
impl Edge {
    pub fn grip(self) -> (i32, i32) {
        match self {
            Self::Left => (24, 94),
            Self::Bottom => (120, 26),
        }
    }
    pub fn at(self, width: i32, bottom: i32, size: (i32, i32)) -> (i32, i32) {
        let (w, h) = size;
        match self {
            Self::Left => (0, (bottom - h) / 2),
            Self::Bottom => ((width - w) / 2, bottom - h),
        }
    }
}

pub fn eased(ms: u32, opening: bool) -> f32 {
    if opening {
        let t = (ms as f32 / ENTER as f32).min(1.);
        1. - (1. - t).powi(4)
    } else {
        let t = (ms as f32 / EXIT_MS as f32).min(1.);
        1. - t * t * (3. - 2. * t)
    }
}

/// A single pending edge and a single visible edge prevent cross-opening.
/// Always re-evaluate the physical pointer when a delayed message fires.
#[derive(Default, Debug)]
pub struct Intent {
    pending: Option<Edge>,
    pub shown: Option<Edge>,
}
impl Intent {
    pub fn arm(&mut self, edge: Edge) -> bool {
        if self.shown == Some(edge) || self.pending == Some(edge) {
            return false;
        }
        self.pending = Some(edge);
        true
    }
    pub fn leave(&mut self, edge: Edge) {
        if self.pending == Some(edge) {
            self.pending = None;
        }
    }
    pub fn confirm(&mut self, under: Option<Edge>) -> Option<Edge> {
        self.pending.take().filter(|&e| Some(e) == under)
    }
    pub fn show(&mut self, e: Edge) {
        self.pending = None;
        self.shown = Some(e);
    }
}
#[cfg(test)]
mod tests {
    use super::{Edge::*, *};
    #[test]
    fn pointer_must_stay_on_the_same_handle() {
        let mut u = Intent::default();
        assert!(u.arm(Left));
        assert!(!u.arm(Left));
        u.leave(Left);
        assert_eq!(u.confirm(Some(Left)), None);
        assert!(u.arm(Left));
        assert_eq!(u.confirm(Some(Bottom)), None);
        assert!(u.arm(Bottom));
        u.leave(Left);
        assert_eq!(u.confirm(Some(Bottom)), Some(Bottom));
        u.show(Bottom);
        assert!(!u.arm(Bottom));
        assert!(u.arm(Left));
        assert_eq!(u.confirm(Some(Left)), Some(Left));
        u.show(Left);
        assert_eq!(u.shown, Some(Left));
        assert_eq!(u.confirm(Some(Bottom)), None);
    }
    #[test]
    fn grips_are_local_and_fully_inside_the_revealed_panel() {
        for (width, height) in [(620, 470), (1366, 720), (1920, 1080), (2560, 1600)] {
            for (edge, panel) in [(Bottom, (204, 72)), (Left, (260, 116))] {
                let (w, h) = edge.grip();
                let (x, y) = edge.at(width, height, (w, h));
                let (a, b) = edge.at(width, height, panel);
                assert!(x >= a && y >= b && x + w <= a + panel.0 && y + h <= b + panel.1);
                assert!(w * h <= 3120 && w <= 120 && h <= 94);
            }
        }
    }
    #[test]
    fn transitions_finish_even_with_skipped_frames() {
        for opening in [false, true] {
            let mut previous = eased(0, opening);
            assert_eq!(previous, if opening { 0. } else { 1. });
            for ms in 1..400 {
                let value = eased(ms, opening);
                assert!((0.0..=1.).contains(&value));
                assert!(if opening {
                    value >= previous
                } else {
                    value <= previous
                });
                previous = value;
            }
            assert_eq!(previous, if opening { 1. } else { 0. });
        }
    }
}
