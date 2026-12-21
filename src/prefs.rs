//! Only Tide preferences. Window titles, paths and thumbnails stay in memory.
use crate::reveal::Edge;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Preferences {
    pub bottom: bool,
    pub left: bool,
    pub previews: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            bottom: true,
            left: true,
            previews: true,
        }
    }
}

impl Preferences {
    pub fn line(&self, edge: Edge, desktop_clear: bool, fullscreen: bool) -> bool {
        desktop_clear
            && !fullscreen
            && match edge {
                Edge::Left => self.left,
                Edge::Bottom => self.bottom,
            }
    }

    fn bytes(self) -> [u8; 4] {
        [1, self.bottom as u8, self.left as u8, self.previews as u8]
    }
    fn parse(data: &[u8]) -> Self {
        match *data {
            [1, b @ 0..=1, l @ 0..=1, p @ 0..=1] => Self {
                bottom: b == 1,
                left: l == 1,
                previews: p == 1,
            },
            _ => Self::default(),
        }
    }
    #[cfg(windows)]
    fn path() -> Option<std::path::PathBuf> {
        let base = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
        base.is_absolute()
            .then(|| base.join("Tide").join("appearance.v1"))
    }
    #[cfg(windows)]
    pub fn load() -> Self {
        use std::io::Read;
        let Some(mut file) = Self::path().and_then(|p| std::fs::File::open(p).ok()) else {
            return Self::default();
        };
        let mut bytes = [0; 4];
        if file.read_exact(&mut bytes).is_err() {
            return Self::default();
        }
        Self::parse(&bytes)
    }
    #[cfg(windows)]
    pub fn save(&self) -> std::io::Result<()> {
        use std::{fs, io::Write};
        let path =
            Self::path().ok_or_else(|| std::io::Error::other("Local AppData unavailable"))?;
        fs::create_dir_all(path.parent().unwrap())?;
        let mut f = fs::File::create(path)?;
        f.write_all(&self.bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_lines_obey_the_desktop_and_individual_choices() {
        for mask in 0..8 {
            let p = Preferences {
                bottom: mask & 1 != 0,
                left: mask & 2 != 0,
                previews: mask & 4 != 0,
            };
            assert_eq!(Preferences::parse(&p.bytes()), p);
            for (edge, flag) in [(Edge::Left, p.left), (Edge::Bottom, p.bottom)] {
                assert_eq!(p.line(edge, true, false), flag);
                assert!(!p.line(edge, false, false));
                assert!(!p.line(edge, true, true));
                assert!(!p.line(edge, false, true));
            }
        }
    }
    #[test]
    fn missing_or_damaged_options_are_recoverable() {
        for data in [&[][..], &[1, 0], &[1, 0, 9, 1], &[8, 0, 1, 0]] {
            assert_eq!(Preferences::parse(data), Preferences::default());
        }
    }
}
