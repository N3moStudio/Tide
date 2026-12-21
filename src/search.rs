//! The query only selects items from an index. It is never a command or path.
use crate::art::Canvas;
use std::time::Instant;
#[cfg(any(windows, test))]
use std::{collections::HashSet, fs, path::Path};

pub const W: i32 = 568;
pub const H: i32 = 396;
const TOP: i32 = 88;
const ROW: i32 = 44;
const VISIBLE: usize = 6;
#[cfg(any(windows, test))]
const LIMIT: usize = 4096;

struct Entry {
    name: String,
    target: String,
    folded: String,
    kind: &'static str,
}

impl Entry {
    fn new(name: &str, target: &str, kind: &'static str) -> Self {
        Self {
            name: name.to_owned(),
            folded: name.to_lowercase(),
            target: target.to_owned(),
            kind,
        }
    }

    fn icon(&self, c: &mut Canvas, y: f32) {
        const WHITE: u32 = 0xfffffff8;
        let tint = match self.target.as_str() {
            "shell:MyComputerFolder" => 0x227deaff,
            "ms-settings:bluetooth" => 0x066deaff,
            "ms-settings:display" => 0x262c3aff,
            "ms-settings:" => 0x5b7188ff,
            _ if self.kind == "Folder" => 0x29aeffff,
            _ => 0x7e5ce1ff,
        };
        c.rect(24., y - 13., 26., 26., 7., tint);
        c.rect(25., y - 12., 24., 12., 6., 0xffffff32);
        match self.target.as_str() {
            "shell:MyComputerFolder" => {
                c.rect(28., y - 7., 8., 4., 1.5, 0xffb432ff);
                c.rect(28., y - 5., 18., 12., 2., 0xffc143ff);
                c.rect(29., y - 3., 16., 8., 1., WHITE);
                c.rect(28., y - 1., 18., 8., 2., 0xffda67ff);
                c.rect(33., y + 1., 8., 2.5, 1., 0x986126ff);
            }
            "ms-settings:" => {
                for (dy, x) in [(-5., 33.), (0., 40.), (5., 36.)] {
                    c.line(30., y + dy, 44., y + dy, 1.4, WHITE);
                    c.rect(x - 2.2, y + dy - 2.2, 4.4, 4.4, 2.2, WHITE);
                }
            }
            "shell:Downloads" => {
                c.line(37., y - 7., 37., y + 3., 1.9, WHITE);
                for x in [32., 42.] {
                    c.line(x, y - 1., 37., y + 4., 1.9, WHITE);
                }
                c.line(30., y + 7., 44., y + 7., 1.9, WHITE);
            }
            "shell:Personal" => {
                c.rect(30., y - 8., 14., 16., 2., WHITE);
                for dy in [-4., 0., 4.] {
                    c.line(
                        33.,
                        y + dy,
                        if dy == 4. { 38. } else { 41. },
                        y + dy,
                        1.3,
                        tint,
                    );
                }
            }
            "ms-settings:bluetooth" => {
                for d in [-1., 1.] {
                    c.line(32., y + 5. * d, 42., y - 4. * d, 1.6, WHITE);
                    c.line(42., y - 4. * d, 37., y - 8. * d, 1.6, WHITE);
                }
                c.line(37., y - 8., 37., y + 8., 1.6, WHITE);
            }
            "ms-settings:display" => {
                c.rect(28., y - 7., 18., 12., 2., WHITE);
                c.rect(29.5, y - 5.5, 15., 9., 1., 0x4f95f5ff);
                c.rect(36., y + 4., 2., 3., 0., WHITE);
                c.rect(32.5, y + 6., 9., 1.5, 0.75, WHITE);
            }
            _ => {
                let initial = self
                    .name
                    .chars()
                    .next()
                    .unwrap_or('?')
                    .to_uppercase()
                    .to_string();
                c.center(37., y, 15., &initial, WHITE);
            }
        }
    }

    fn rank(&self, query: &str) -> Option<u8> {
        let label = self.folded.as_str();
        if query.is_empty() || label == query {
            Some(0)
        } else if label.starts_with(query) {
            Some(1)
        } else if label.split_whitespace().any(|s| s.starts_with(query)) {
            Some(2)
        } else if query.split_whitespace().all(|q| label.contains(q)) {
            Some(3)
        } else {
            None
        }
    }
}

fn favorites() -> Vec<Entry> {
    vec![
        Entry::new("File Explorer", "shell:MyComputerFolder", "System"),
        Entry::new("Settings", "ms-settings:", "System"),
        Entry::new("Downloads", "shell:Downloads", "Folder"),
        Entry::new("Documents", "shell:Personal", "Folder"),
        Entry::new("Bluetooth", "ms-settings:bluetooth", "Settings"),
        Entry::new("Display", "ms-settings:display", "Settings"),
        Entry::new("Pictures", "shell:My Pictures", "Folder"),
        Entry::new("Recycle Bin", "shell:RecycleBinFolder", "System"),
        Entry::new("Sound", "ms-settings:sound", "Settings"),
        Entry::new("Wi-Fi", "ms-settings:network-wifi", "Settings"),
        Entry::new(
            "Advanced display",
            "ms-settings:display-advanced",
            "Settings",
        ),
        Entry::new("Screen snip", "ms-screenclip:", "System"),
        Entry::new("Power and battery", "ms-settings:powersleep", "Settings"),
        Entry::new("Windows Update", "ms-settings:windowsupdate", "Settings"),
    ]
}

#[cfg(windows)]
fn index_windows(items: &mut Vec<Entry>) {
    use windows_sys::Win32::{
        System::SystemInformation::GetSystemDirectoryW,
        UI::Shell::{SHGetFolderPathW, CSIDL_COMMON_PROGRAMS, CSIDL_PROGRAMS},
    };
    let mut buf = [0u16; 260];
    // Windows writes at most the specified number of UTF-16 code units.
    let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n > 0 && n < buf.len() {
        if let Ok(sys) = String::from_utf16(&buf[..n]) {
            for (name, file) in [("Calculator", "calc.exe"), ("Notepad", "notepad.exe")] {
                items.push(Entry::new(name, &format!(r"{sys}\{file}"), "App"));
            }
        }
    }

    let mut seen: HashSet<_> = items.iter().map(|e| e.folded.clone()).collect();
    for folder in [CSIDL_PROGRAMS, CSIDL_COMMON_PROGRAMS] {
        // A MAX_PATH buffer is required by SHGetFolderPathW. Use current
        // paths so redirected Start menus work without guessing the locale.
        let result = unsafe {
            SHGetFolderPathW(
                std::ptr::null_mut(),
                folder as i32,
                std::ptr::null_mut(),
                0,
                buf.as_mut_ptr(),
            )
        };
        if result == 0 {
            if let Some(n) = buf.iter().position(|&c| c == 0) {
                if let Ok(path) = String::from_utf16(&buf[..n]) {
                    scan(Path::new(&path), 8, items, &mut seen);
                }
            }
        }
    }
}

#[cfg(any(windows, test))]
fn scan(folder: &Path, depth: usize, items: &mut Vec<Entry>, seen: &mut HashSet<String>) {
    if depth == 0 || items.len() >= LIMIT || !folder.is_absolute() {
        return;
    }
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for file in entries.flatten() {
        if items.len() >= LIMIT {
            break;
        }
        let Ok(ty) = file.file_type() else { continue };
        if ty.is_symlink() {
            continue;
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
            if file.metadata().map_or(true, |m| {
                m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
            }) {
                continue;
            }
        }
        let path = file.path();
        if ty.is_dir() {
            scan(&path, depth - 1, items, seen);
        } else if ty.is_file()
            && path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("lnk"))
        {
            if let (Some(name), Some(target)) =
                (path.file_stem().and_then(|s| s.to_str()), path.to_str())
            {
                if !name.is_empty()
                    && !name.chars().any(char::is_control)
                    && seen.insert(name.to_lowercase())
                {
                    items.push(Entry::new(name, target, "App"));
                }
            }
        }
    }
}

pub struct Search {
    entries: Vec<Entry>,
    indexed: Option<Instant>,
    query: String,
    results: Vec<(u8, usize)>,
    cursor: usize,
    offset: usize,
}

impl Search {
    pub fn new() -> Self {
        let mut this = Self {
            entries: favorites(),
            indexed: None,
            query: String::new(),
            results: Vec::new(),
            cursor: 0,
            offset: 0,
        };
        this.filter();
        this
    }

    pub fn reset(&mut self) {
        if self.indexed.is_none_or(|t| t.elapsed().as_secs() >= 300) {
            self.entries = favorites();
            #[cfg(windows)]
            {
                let start = self.entries.len();
                index_windows(&mut self.entries);
                self.entries[start..].sort_unstable_by(|a, b| a.folded.cmp(&b.folded));
            }
            self.indexed = Some(Instant::now());
        }
        self.query.clear();
        self.filter();
    }

    fn filter(&mut self) {
        self.cursor = 0;
        self.offset = 0;
        self.results.clear();
        let query = self.query.trim().to_lowercase();
        for (i, entry) in self.entries.iter().enumerate() {
            if let Some(rank) = entry.rank(&query) {
                self.results.push((rank, i));
            }
        }
        self.results.sort_unstable();
    }

    pub fn input(&mut self, ch: char) {
        match ch {
            '\x08' => {
                self.query.pop();
            }
            c if !c.is_control() && self.query.chars().count() < 64 => self.query.push(c),
            _ => return,
        }
        self.filter();
    }

    pub fn step(&mut self, delta: i32) {
        let n = self.results.len() as i64;
        if n == 0 {
            return;
        }
        self.cursor = (self.cursor as i64 + delta as i64).rem_euclid(n) as usize;
        self.offset = self
            .offset
            .clamp((self.cursor + 1).saturating_sub(VISIBLE), self.cursor);
    }

    pub fn hit(&self, x: i32, y: i32) -> Option<usize> {
        if !(12..W - 12).contains(&x) || !(TOP..TOP + ROW * VISIBLE as i32).contains(&y) {
            return None;
        }
        let row = ((y - TOP) / ROW) as usize;
        self.at(row).map(|_| row)
    }

    pub fn at(&self, row: usize) -> Option<&str> {
        if row >= VISIBLE {
            return None;
        }
        let (_, i) = *self.results.get(self.offset + row)?;
        Some(&self.entries[i].target)
    }

    pub fn selected(&self) -> Option<&str> {
        self.at(self.cursor - self.offset)
    }

    pub fn draw(&self, c: &mut Canvas) {
        const WHITE: u32 = 0xffffffff;
        const SOFT: u32 = 0xe4f1ffc8;
        let w = W as f32;
        c.glass(2., 2., w - 4., H as f32 - 4., 27.);
        c.rect(3., 3., w - 6., H as f32 - 6., 26., 0x04132552);
        // Magnifying glass and steady caret. No idle redraw timer.
        for i in 0..24 {
            let point = |n: i32| {
                let (s, co) = (n as f32 * std::f32::consts::TAU / 24.).sin_cos();
                (33. + co * 8.4, 30. + s * 8.4)
            };
            let (x, y) = point(i);
            let (u, v) = point(i + 1);
            c.line(x, y, u, v, 2.2, WHITE);
        }
        c.line(39., 36., 46., 43., 2.8, WHITE);
        let mut text = self.query.as_str();
        while !text.is_empty() && c.measure(21., text) > w - 140. {
            text = &text[text.chars().next().unwrap().len_utf8()..];
        }
        let caret = 59. + c.measure(21., text);
        c.rect(caret, 21., 2., 24., 1., 0xe3edffff);
        if self.query.is_empty() {
            c.text(65., 32., 21., "Search apps and settings", SOFT);
        } else {
            c.text(58., 32., 21., text, WHITE);
        }
        c.rect(w - 63., 21., 40., 22., 7., 0xffffff20);
        c.center(w - 43., 32., 12., "esc", SOFT);
        c.rect(16., 60., w - 32., 1., 0., 0xffffff32);
        c.text(
            24.,
            75.,
            12.,
            if self.query.trim().is_empty() {
                "Quick access"
            } else {
                "Results"
            },
            SOFT,
        );

        if self.results.is_empty() {
            c.center(w / 2., 196., 18., "No matches", WHITE);
            c.center(w / 2., 224., 14., "Try part of an app name", SOFT);
        }
        for (row, &(_, index)) in self
            .results
            .iter()
            .skip(self.offset)
            .take(VISIBLE)
            .enumerate()
        {
            let entry = &self.entries[index];
            let y = (TOP + row as i32 * ROW + ROW / 2) as f32;
            let active = self.cursor == self.offset + row;
            if active {
                c.rect(12., y - 21., w - 24., 42., 12., 0xe4efff37);
                c.rect(19., y - 20., w - 38., 1., 0.5, 0xffffff48);
            }
            entry.icon(c, y);
            let mut label = entry.name.clone();
            if c.measure(16., &label) > w - 192. {
                while !label.is_empty() && c.measure(16., &label) > w - 210. {
                    label.pop();
                }
                label.push('…');
            }
            c.text(64., y, 16., &label, WHITE);
            c.text(
                w - 28. - c.measure(12., entry.kind),
                y,
                12.,
                entry.kind,
                if active { WHITE } else { SOFT },
            );
        }
        c.rect(16., 357., w - 32., 1., 0., 0xffffff32);
        c.text(
            24.,
            374.,
            12.,
            "Arrow keys to navigate       Enter to open",
            SOFT,
        );
        if !self.results.is_empty() {
            let count = format!("{} of {}", self.cursor + 1, self.results.len());
            c.text(w - 24. - c.measure(12., &count), 374., 12., &count, SOFT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejected_command_and_recovered_selection() {
        let mut s = Search::new();
        for c in "cmd.exe /c echo".chars() {
            s.input(c)
        }
        s.step(-1);
        assert_eq!(s.selected(), None);
        assert_eq!(s.hit(40, TOP + 1), None);
        for _ in 0..25 {
            s.input('\x08')
        }
        assert_eq!(s.selected(), Some("shell:MyComputerFolder"));
        for c in "dIsP".chars() {
            s.input(c)
        }
        assert_eq!(s.selected(), Some("ms-settings:display"));
        assert_eq!(s.hit(40, TOP + ROW), Some(1));
        assert_eq!(s.at(1), Some("ms-settings:display-advanced"));
    }

    #[test]
    fn keyboard_scroll_keeps_clicks_aligned() {
        let mut s = Search::new();
        s.step(-1);
        assert_eq!(s.selected(), Some("ms-settings:windowsupdate"));
        assert_eq!(s.at(s.hit(32, TOP + ROW * 5).unwrap()), s.selected());
        s.step(1);
        assert_eq!(s.selected(), s.at(0));
        assert_eq!(s.hit(32, TOP - 1), None);
        assert_eq!(s.hit(W - 12, TOP), None);
        assert_eq!(s.hit(32, TOP + ROW * 6), None);
        assert_eq!(s.at(usize::MAX), None);
    }

    #[test]
    fn filter_prefers_exact_matches_and_accepts_unicode() {
        let mut s = Search::new();
        s.entries.push(Entry::new("Tést Suite", "a", "App"));
        s.entries.push(Entry::new("Tést", "b", "App"));
        for ch in "TÉst!".chars() {
            s.input(ch)
        }
        assert_eq!(s.selected(), None);
        s.input('\x08');
        assert_eq!(s.selected(), Some("b"));
        s.step(1);
        assert_eq!(s.selected(), Some("a"));
    }

    #[test]
    fn index_only_links_and_skip_duplicates() {
        let dir = std::env::temp_dir().join(format!("tide-test-search-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        fs::create_dir(dir.join("tools")).unwrap();
        for f in [
            "test.LNK",
            "tools/Test.lnk",
            "other.exe",
            "other.url",
            "other.lnk.exe",
        ] {
            fs::write(dir.join(f), []).unwrap();
        }
        let mut items = Vec::new();
        scan(&dir, 8, &mut items, &mut HashSet::new());
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].folded, "test");
    }
}
