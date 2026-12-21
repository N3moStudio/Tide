//! All UI mutations happen in the message pump. The app sleeps in GetMessageW
//! between input, clock changes and desktop notifications.
mod apps;
use crate::prefs::Preferences;
mod native;
use crate::reveal::{self, Edge, Intent};
use crate::{
    art::Canvas,
    bar,
    controls::{self, Action},
    device, dock, search, wall,
};
use native::*;
use std::time::Instant;
use std::{
    ptr::{null, null_mut},
    sync::mpsc::{channel, Receiver, Sender},
};
use windows_sys::Win32::{
    Foundation::*,
    System::{Com::*, Power::*, SystemInformation::GetLocalTime, Threading::CreateMutexW},
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};
const BAR: usize = 0;
const DOCK: usize = 1;
const PANEL: usize = 2;
const SEARCH: usize = 3;
const CLOCK: usize = 4;
const SIDE: usize = 5;
const SWITCH: usize = 6;
const COUNT: usize = 7;
const TIME: usize = 1;
const FRAME: usize = 2;
const LAYOUT: usize = 3;
const CHECK_DESKTOP: usize = 4;
const TRACK: usize = 5;
const ARM: usize = 6;
const DRAG: usize = 7;
const MEASURE: usize = 8;
const HIDE: usize = 9;

struct Motion {
    since: Instant,
    opening: bool,
    start: f32,
}
fn edge(i: usize) -> Option<Edge> {
    match i {
        DOCK => Some(Edge::Bottom),
        SIDE => Some(Edge::Left),
        _ => None,
    }
}

enum Reply {
    Light(Option<u8>),
    Track(Option<(bool, String, String)>),
    Wall(Result<(), String>),
}
struct Ui {
    h: [HWND; COUNT],
    buf: [Option<Surface>; COUNT],
    xy: [(i32, i32); COUNT],
    scale: f32,
    w: i32,
    hgt: i32,
    search: search::Search,
    state: controls::State,
    overlay: Option<usize>,
    hover: Option<Action>,
    drag: Option<Action>,
    intent: Intent,
    switch: dock::Switcher,
    prefs: Preferences,
    clear: bool,
    thumbs: Vec<Thumbnail>,
    bottom: i32,
    transition: Option<Motion>,
    progress: f32,
    // If Tide changed auto-hide, restore it on a normal exit provided
    // the user has not since changed the same setting in Windows.
    prior_auto: Option<bool>,
    blocked: Option<(i32, i32)>,
    full: bool,
    registered: bool,
    reserved: Option<(i32, i32, i32)>,
    hotkey: bool,

    tx: Sender<Reply>,
    rx: Receiver<Reply>,
    wall_busy: bool,
    light_busy: bool,
    media_busy: bool,

    motion: bool,
    sample: Option<(std::time::Instant, u64)>,
}
unsafe fn cursor() -> Option<(i32, i32)> {
    let mut p = POINT::default();
    (GetCursorPos(&mut p) != 0).then_some((p.x, p.y))
}
impl Ui {
    unsafe fn layout(&mut self) {
        let width = GetSystemMetrics(SM_CXSCREEN).max(1);
        let height = GetSystemMetrics(SM_CYSCREEN).max(1);
        self.scale = (GetDpiForSystem() as f32 / 96.)
            .min(width as f32 / 620.)
            .min(height as f32 / 550.)
            .max(0.25);
        self.w = (width as f32 / self.scale).round() as i32;
        self.hgt = (height as f32 / self.scale).round() as i32;
        let y = if self.registered {
            let bh = self.phys(bar::H + 12);
            let top = reserve(self.h[BAR], width, bh, self.reserved);
            self.reserved = Some((width, bh, top));
            top
        } else {
            0
        };
        let mut work = RECT::default();
        let bottom =
            if SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut RECT).cast(), 0) != 0 {
                work.bottom.min(height)
            } else {
                height
            };
        let top = self.logical(y);
        self.bottom = self.logical(bottom).min(self.hgt);
        self.xy = [
            (8, top + 8),
            Edge::Bottom.at(self.w, self.bottom, Edge::Bottom.grip()),
            (self.w - controls::W - 6, top + bar::H + 6),
            (
                (self.w - search::W) / 2,
                ((self.hgt - search::H) / 3).max(top + bar::H + 6),
            ),
            (self.w - bar::RIGHT - 8, top + 8),
            Edge::Left.at(self.w, self.bottom, Edge::Left.grip()),
            (0, 0),
        ];
        self.dismiss();
        self.refresh();
        self.full = apps::fullscreen();
        self.clear = apps::desktop_clear();
        for i in [BAR, CLOCK, DOCK, SIDE] {
            self.paint(i);
        }
        self.visibility();
    }
    fn phys(&self, v: i32) -> i32 {
        (v as f32 * self.scale).round() as i32
    }
    fn logical(&self, v: i32) -> i32 {
        (v as f32 / self.scale).floor() as i32
    }
    unsafe fn visibility(&self) {
        for i in [BAR, CLOCK, DOCK, SIDE] {
            let hidden = self.full || (edge(i).is_some() && edge(i) == self.intent.shown);
            let want = !hidden;
            if (IsWindowVisible(self.h[i]) != 0) != want {
                // A launcher can supply a hidden STARTUPINFO show state.
                // Establish our explicit visibility without taking focus.
                let visibility = if want { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW };
                SetWindowPos(
                    self.h[i],
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | visibility,
                );
            }
        }
    }
    unsafe fn set_fullscreen(&mut self, full: bool) {
        if self.full != full {
            self.full = full;
            if full {
                self.dismiss();
            }
            self.visibility();
        }
    }
    unsafe fn check_desktop(&mut self) {
        let full = apps::fullscreen();
        let clear = !full && apps::desktop_clear();
        if self.clear != clear || self.full != full {
            self.clear = clear;
            self.set_fullscreen(full);
            self.paint(DOCK);
            self.paint(SIDE);
        }
    }
    unsafe fn refresh(&mut self) {
        let mut enabled = 1i32;
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut enabled as *mut i32).cast(),
            0,
        );
        let mut b = SYSTEM_POWER_STATUS::default();
        self.motion =
            enabled != 0 && !(GetSystemPowerStatus(&mut b) != 0 && b.SystemStatusFlag == 1);
    }
    fn place(&self, i: usize) -> (POINT, u8) {
        let (x, y) = self.xy[i];
        let mut p = POINT {
            x: self.phys(x),
            y: self.phys(y),
        };
        if self.overlay != Some(i) {
            return (p, 255);
        }
        let remaining = 1. - self.progress;
        let travel = |distance: f32| (distance * remaining * self.scale).round() as i32;
        match i {
            SWITCH if self.intent.shown == Some(Edge::Left) => p.x -= travel(18.),
            SWITCH => p.y += travel(20.),
            _ => p.y -= travel(12.),
        }
        (p, (255. * self.progress).round().clamp(1., 255.) as u8)
    }
    unsafe fn paint(&mut self, i: usize) {
        let (w, h) = match i {
            BAR => (bar::LEFT, bar::H),
            CLOCK => (bar::RIGHT, bar::H),
            PANEL => (controls::W, controls::H),
            SEARCH => (search::W, search::H),
            SWITCH => self.switch.size(),
            _ => edge(i).unwrap().grip(),
        };
        let (x, y) = self.xy[i];
        let mut c = Canvas::new(w, h, self.scale, x, y, self.w, self.hgt);
        match i {
            BAR => bar::left(&mut c),
            CLOCK => {
                let (time, power, delay) = clock();
                bar::right(&mut c, &time, power);
                SetTimer(self.h[BAR], TIME, delay, None);
            }
            DOCK | SIDE => bar::grip(
                &mut c,
                i == SIDE,
                self.prefs.line(edge(i).unwrap(), self.clear, self.full),
            ),
            SWITCH => self.switch.draw(&mut c),
            PANEL => controls::draw(&mut c, &self.state, self.hover),
            _ => self.search.draw(&mut c),
        }
        let (pos, alpha) = self.place(i);
        if !Surface::present(&mut self.buf[i], self.h[i], &c, pos, alpha) {
            PostMessageW(self.h[BAR], EXIT, 1, 0);
        }
    }
    unsafe fn sync_previews(&mut self) {
        self.thumbs.clear();
        if self.prefs.previews && self.intent.shown == Some(Edge::Left) && self.transition.is_none()
        {
            self.thumbs = thumbnails(self.h[SWITCH], &self.switch, self.scale);
        }
    }
    unsafe fn dismiss(&mut self) {
        for timer in [FRAME, ARM, HIDE, DRAG, TRACK] {
            KillTimer(self.h[BAR], timer);
        }
        self.transition = None;
        self.intent = Intent::default();
        if let Some(i) = self.overlay.take() {
            self.drag = None;
            self.hover = None;
            if GetCapture() == self.h[i] {
                ReleaseCapture();
            }
            self.thumbs.clear();
            ShowWindow(self.h[i], SW_HIDE);
            self.buf[i] = None;
            if i == SWITCH {
                self.switch = dock::Switcher::default();
                // When a surface vanishes beneath the pointer, Win32 can
                // synthesize WM_MOUSEMOVE on the newly exposed grip.
                self.blocked = cursor();
                self.visibility();
            }
        }
    }
    unsafe fn open_surface(&mut self, i: usize) {
        self.overlay = Some(i);
        self.progress = if self.motion { 0.08 } else { 1. };
        self.paint(i);
        if i == SWITCH {
            self.visibility();
            ShowWindow(self.h[i], SW_SHOWNOACTIVATE);
        } else {
            ShowWindow(self.h[i], SW_SHOW);
            SetForegroundWindow(self.h[i]);
            SetFocus(self.h[i]);
        }
        if self.motion {
            self.transition = Some(Motion {
                opening: true,
                since: Instant::now(),
                start: self.progress,
            });
            SetTimer(self.h[BAR], FRAME, 15, None);
        } else {
            self.sync_previews();
        }
    }
    unsafe fn toggle(&mut self, i: usize) {
        let same = self.overlay == Some(i);
        self.dismiss();
        if same || self.full {
            return;
        }
        if i == SEARCH {
            self.search.reset();
        } else {
            self.volume();
            self.light(None);
            self.track();
        }
        self.open_surface(i);
    }
    unsafe fn reveal(&mut self, e: Edge) {
        if !self.full && apps::fullscreen() {
            self.set_fullscreen(true);
            return;
        }
        if self.full || self.intent.shown == Some(e) {
            return;
        }
        self.dismiss();
        self.intent.show(e);
        self.switch = dock::Switcher::new(apps::collect(), e == Edge::Left, self.w, self.bottom);
        self.xy[SWITCH] = e.at(self.w, self.bottom, self.switch.size());
        self.open_surface(SWITCH);
        // The cursor may have moved off while preparing the first frame.
        // This single check also bridges the gap between grip and panel.
        SetTimer(self.h[BAR], HIDE, reveal::GRACE, None);
        leave(self.h[SWITCH]);
    }
    unsafe fn move_on_switch(&mut self, x: i32, y: i32) {
        if self.overlay != Some(SWITCH) {
            return;
        }
        KillTimer(self.h[BAR], HIDE);
        leave(self.h[SWITCH]);
        if self.transition.as_ref().is_some_and(|a| !a.opening) {
            self.transition = Some(Motion {
                opening: true,
                since: Instant::now(),
                start: self.progress,
            });
        }
        if self.switch.hover(x, y) {
            self.paint(SWITCH);
        }
    }
    unsafe fn hide_switch(&mut self) {
        if self.overlay != Some(SWITCH) {
            return;
        }
        if self.pointer_window() == Some(SWITCH) {
            leave(self.h[SWITCH]);
            return;
        }
        if !self.motion {
            self.dismiss();
            return;
        }
        self.thumbs.clear();
        self.transition = Some(Motion {
            opening: false,
            since: Instant::now(),
            start: self.progress,
        });
        SetTimer(self.h[BAR], FRAME, 15, None);
    }
    unsafe fn pointer_window(&self) -> Option<usize> {
        let (x, y) = cursor()?;
        let h = WindowFromPoint(POINT { x, y });
        self.h.iter().position(|&v| v == h)
    }
    unsafe fn animate(&mut self) {
        let (Some(i), Some(t)) = (self.overlay, self.transition.as_ref()) else {
            KillTimer(self.h[BAR], FRAME);
            return;
        };
        let ms = t.since.elapsed().as_millis().min(1000) as u32;
        let opening = t.opening;
        let f = reveal::eased(ms, opening);
        self.progress = if opening {
            t.start + (1. - t.start) * f
        } else {
            t.start * f
        };
        let (p, alpha) = self.place(i);
        if let Some(b) = &self.buf[i] {
            b.move_to(self.h[i], p, alpha);
        }
        if ms
            >= if opening {
                reveal::ENTER
            } else {
                reveal::EXIT_MS
            }
        {
            KillTimer(self.h[BAR], FRAME);
            self.transition = None;
            if !opening {
                self.dismiss();
            } else if i == SWITCH {
                self.sync_previews();
            }
        }
    }
    unsafe fn volume(&mut self) {
        if let Some((v, m)) = device::volume() {
            self.state.volume = v;
            self.state.muted = m;
        }
    }
    fn work(&self, job: impl FnOnce() -> Reply + Send + 'static) {
        let tx = self.tx.clone();
        let h = self.h[BAR] as usize;
        std::thread::spawn(move || unsafe {
            use windows::Win32::System::WinRT::{
                RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED,
            };
            let init = RoInitialize(RO_INIT_MULTITHREADED).is_ok();
            let reply = job();
            if init {
                RoUninitialize();
            }
            if tx.send(reply).is_ok() {
                PostMessageW(h as HWND, UPDATE, 0, 0);
            }
        });
    }
    fn light(&mut self, v: Option<u8>) {
        if self.light_busy {
            return;
        }
        self.light_busy = true;
        self.work(move || {
            if let Some(n) = v {
                if !device::set_brightness(n) {
                    return Reply::Light(None);
                }
            }
            Reply::Light(device::brightness())
        });
    }
    fn track(&mut self) {
        if self.media_busy {
            return;
        }
        self.media_busy = true;
        self.work(|| Reply::Track(device::playback()));
    }
    unsafe fn receive(&mut self) {
        while let Ok(r) = self.rx.try_recv() {
            match r {
                Reply::Light(n) => {
                    self.light_busy = false;
                    self.state.brightness_available = n.is_some();
                    if let Some(b) = n {
                        self.state.brightness = b;
                    }
                }
                Reply::Track(t) => {
                    self.media_busy = false;
                    let (playing, title, artist) = t.unwrap_or_default();
                    self.state.playing = playing;
                    self.state.title = title;
                    self.state.artist = artist;
                }
                Reply::Wall(r) => {
                    self.wall_busy = false;
                    if let Err(msg) = r {
                        tell(&msg);
                    }
                }
            }
        }
        if self.overlay == Some(PANEL) {
            self.paint(PANEL);
        }
    }
    unsafe fn menu(&mut self) {
        self.dismiss();
        let restore = wall::can_restore();
        let explanation = concat!(
            "Apply the Tide sunset wallpaper to all displays? ",
            "Tide saves your current picture path for Restore. ",
            "The wallpaper stays in place after you quit."
        );
        let about = format!(
            "Tide 0.2   ·   Native Rust for Windows 11\n\nLeft line for windows, bottom line for apps. Select a counted app to choose its window below. Click the clock for controls. {}\n\nAuto-hide resets when you quit normally. Restore the wallpaper from the Tide menu.",
            if self.hotkey {"Ctrl+Alt+Space opens search."}else{"Use the magnifying glass to search."});
        match menu(self.h[BAR], restore, self.prefs) {
            choice @ (3 | 11 | 12) => {
                match choice {
                    11 => self.prefs.bottom = !self.prefs.bottom,
                    12 => self.prefs.left = !self.prefs.left,
                    _ => self.prefs.previews = !self.prefs.previews,
                }
                self.paint(DOCK);
                self.paint(SIDE);
                if self.prefs.save().is_err() {
                    tell("Your choice applies for this session. Tide could not save it in Local AppData.")
                }
            }
            5 => open("ms-settings:taskbar"),
            9 => {
                let old = auto_hidden(self.h[BAR]);
                if set_auto(self.h[BAR], !old) {
                    if self.prior_auto == Some(!old) {
                        self.prior_auto = None;
                    } else {
                        self.prior_auto = Some(old);
                    }
                } else {
                    open("ms-settings:taskbar");
                }
                SetTimer(self.h[BAR], LAYOUT, 500, None);
            }
            6 => {
                if self.wall_busy {
                    tell("A wallpaper change is still in progress.");
                    return;
                }
                if !restore
                    && MessageBoxW(
                        self.h[BAR],
                        wide(explanation).as_ptr(),
                        wide("Tide wallpaper").as_ptr(),
                        MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
                    ) != IDYES
                {
                    return;
                }
                self.wall_busy = true;
                let tx = self.tx.clone();
                let hwnd = self.h[BAR] as usize;
                let (w, h) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
                std::thread::spawn(move || {
                    let r = if CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) >= 0 {
                        let r = if restore {
                            wall::restore()
                        } else {
                            wall::apply(w, h)
                        };
                        CoUninitialize();
                        r
                    } else {
                        Err("Windows wallpaper services unavailable.".into())
                    };
                    if tx.send(Reply::Wall(r)).is_ok() {
                        PostMessageW(hwnd as HWND, UPDATE, 0, 0);
                    }
                });
            }
            10 => {
                if let Some((ticks, _, _)) = counters() {
                    self.sample = Some((std::time::Instant::now(), ticks));
                    SetTimer(self.h[BAR], MEASURE, 10000, None);
                } else {
                    tell("Windows process counters unavailable.")
                }
            }
            7 => tell(&about),
            8 => {
                PostMessageW(self.h[BAR], EXIT, 0, 0);
            }
            _ => {}
        }
    }
    unsafe fn action(&mut self, a: Action) {
        use Action::*;
        let uri = match a {
            Bluetooth => "ms-settings:bluetooth",
            Wifi => "ms-settings:network-wifi",
            Display | Brightness(_) => "ms-settings:display",
            Close => {
                self.dismiss();
                return;
            }
            Search => {
                self.toggle(SEARCH);
                return;
            }
            Sound => "ms-settings:sound",
            Night => "ms-settings:nightlight",
            Settings => "ms-settings:",
            Focus => "ms-settings:quiethours",

            Volume(v) => {
                if device::set_volume(v) {
                    self.volume();
                    self.paint(PANEL);
                    return;
                }
                "ms-settings:sound"
            }
            Mute => {
                if device::mute() {
                    self.volume();
                    self.paint(PANEL);
                    return;
                }
                "ms-settings:sound"
            }
            Play | Next | Prev => {
                device::media(match a {
                    Next => "next",
                    Prev => "prev",
                    _ => "play",
                });
                SetTimer(self.h[BAR], TRACK, 420, None);
                return;
            }
        };
        self.dismiss();
        open(uri);
    }
    unsafe fn click(&mut self, i: usize, x: i32, y: i32) {
        match i {
            BAR if bar::search_hit(x) => self.toggle(SEARCH),
            BAR => self.menu(),
            CLOCK => self.toggle(PANEL),
            DOCK | SIDE => self.reveal(edge(i).unwrap()),
            SWITCH if self.overlay == Some(SWITCH) => match self.switch.click(x, y) {
                dock::Outcome::None => {}
                dock::Outcome::Close => self.dismiss(),
                dock::Outcome::Redraw => {
                    self.paint(SWITCH);
                    self.sync_previews();
                }
                dock::Outcome::Activate(k) => {
                    let snapshot = std::mem::take(&mut self.switch);
                    self.dismiss();
                    // A window may have exited. Never launch a duplicate.
                    apps::activate(&snapshot.windows[k]);
                }
            },
            PANEL => {
                if let Some(a) = controls::hit(x, y) {
                    if matches!(a, Action::Volume(_))
                        || matches!(a, Action::Brightness(_))
                            && self.state.brightness_available
                            && !self.light_busy
                    {
                        SetCapture(self.h[PANEL]);
                        self.drag = Some(a);
                        self.drag_to(x);
                        self.paint(PANEL);
                    } else {
                        self.action(a);
                    }
                }
            }
            SEARCH => {
                if let Some(target) = self
                    .search
                    .hit(x, y)
                    .and_then(|row| self.search.at(row))
                    .map(str::to_owned)
                {
                    self.dismiss();
                    open(&target);
                } else if (505..545).contains(&x) && (21..45).contains(&y) {
                    self.dismiss();
                }
            }
            _ => {}
        }
    }
    fn drag_to(&mut self, x: i32) {
        let Some(action) = self.drag else { return };
        let a = controls::drag(action, x);
        match a {
            Action::Volume(v) => self.state.volume = v,
            Action::Brightness(v) => self.state.brightness = v,
            _ => return,
        }
        self.drag = Some(a);
    }
    unsafe fn timer(&mut self, id: usize) {
        let h = self.h[BAR];
        if id != FRAME {
            KillTimer(h, id);
        }
        match id {
            MEASURE => {
                if let (Some((start, before)), Some((after, ws, private))) =
                    (self.sample.take(), counters())
                {
                    let elapsed = start.elapsed().as_secs_f64().max(0.001);
                    let cpu = after.saturating_sub(before) as f64 / 100_000. / elapsed;
                    let mb = |n: usize| n as f64 / 1048576.;
                    tell(&format!("Tide over {elapsed:.1} seconds\n\nCPU   {cpu:.2}% of one logical core\nWorking set   {:.1} MiB\nPrivate commit   {:.1} MiB\n\nExcludes Windows Desktop Window Manager and other processes.",mb(ws),mb(private)));
                }
            }
            TIME => self.paint(CLOCK),
            FRAME => self.animate(),
            LAYOUT => self.layout(),
            CHECK_DESKTOP => self.check_desktop(),
            ARM => {
                let under = self.pointer_window().and_then(edge);
                if let Some(e) = self.intent.confirm(under) {
                    self.reveal(e);
                }
            }
            HIDE => self.hide_switch(),
            TRACK if self.overlay == Some(PANEL) => self.track(),
            DRAG if self.drag.is_some() => self.paint(PANEL),
            _ => {}
        }
    }
    unsafe fn pump(&mut self) {
        let bar = self.h[BAR];
        let _watch = DesktopWatch::new(bar);
        let shell = RegisterWindowMessageW(wide("SHELLHOOK").as_ptr());
        RegisterShellHookWindow(bar);
        let mut msg = MSG::default();

        let mut pending_drag = false;
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            let msgid = msg.message;
            let Some(i) = self.h.iter().position(|&v| v == msg.hwnd) else {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
                continue;
            };
            let w = msg.wParam;
            let l = msg.lParam;
            let x = self.logical(l as i16 as i32);
            let y = self.logical((l >> 16) as i16 as i32);
            match msgid {
                EXIT => {
                    if self.wall_busy {
                        tell("Wait for Tide to finish changing the wallpaper before quitting.");
                        continue;
                    }
                    if w != 0 {
                        tell("Windows could not display a Tide surface. Try restarting Tide.");
                    }
                    break;
                }
                RESTART if i == BAR => {
                    self.reserved = None;
                    self.registered = appbar(bar, ABM_NEW) != 0;
                    RegisterShellHookWindow(bar);
                    SetTimer(bar, LAYOUT, 200, None);
                }
                RELAYOUT => {
                    SetTimer(bar, LAYOUT, 150, None);
                }
                DISMISS => {
                    if !self.h.contains(&GetForegroundWindow()) {
                        self.dismiss();
                    }
                }
                LOST => {
                    if GetCapture() != self.h[PANEL] {
                        self.drag = None;
                    }
                }
                UPDATE => self.receive(),
                APPBAR => match w as u32 {
                    ABN_FULLSCREENAPP => {
                        self.set_fullscreen(l != 0);
                        if l == 0 {
                            self.check_desktop();
                        }
                    }
                    ABN_POSCHANGED => {
                        SetTimer(bar, LAYOUT, 150, None);
                    }
                    _ => {}
                },
                WM_HOTKEY => self.toggle(SEARCH),
                WM_TIMER => {
                    if w == DRAG {
                        pending_drag = false;
                    }
                    self.timer(w);
                }
                WM_LBUTTONDOWN if !self.full && IsWindowVisible(msg.hwnd) != 0 => {
                    pending_drag = false;
                    self.click(i, x, y);
                }
                WM_RBUTTONUP => self.menu(),
                WM_CLOSE => {
                    PostMessageW(bar, EXIT, 0, 0);
                }
                WM_MOUSEMOVE if matches!(i, DOCK | SIDE) && !self.full => {
                    if self.blocked.is_some() && self.blocked == cursor() {
                        continue;
                    }
                    self.blocked = None;
                    if matches!(self.overlay, None | Some(SWITCH))
                        && self.intent.arm(edge(i).unwrap())
                    {
                        leave(msg.hwnd);
                        SetTimer(bar, ARM, reveal::DWELL, None);
                    }
                }
                LEAVE if matches!(i, DOCK | SIDE) => self.intent.leave(edge(i).unwrap()),
                WM_MOUSEMOVE if i == SWITCH => self.move_on_switch(x, y),
                LEAVE if i == SWITCH && self.overlay == Some(SWITCH) => {
                    SetTimer(bar, HIDE, reveal::GRACE, None);
                }
                WM_MOUSEWHEEL if self.overlay == Some(SWITCH) => {
                    if self.switch.page(if (w >> 16) as i16 > 0 { -1 } else { 1 }) {
                        self.paint(SWITCH);
                        self.sync_previews();
                    }
                }
                WM_MOUSEMOVE if i == PANEL && self.overlay == Some(PANEL) => {
                    if self.drag.is_some() {
                        self.drag_to(x);
                        if !pending_drag {
                            SetTimer(bar, DRAG, 16, None);
                            pending_drag = true;
                        }
                    } else {
                        let a = controls::hit(x, y);
                        if self.hover.map(|v| std::mem::discriminant(&v))
                            != a.map(|v| std::mem::discriminant(&v))
                        {
                            self.hover = a;
                            self.paint(PANEL);
                            leave(msg.hwnd);
                        }
                    }
                }
                LEAVE if i == PANEL => {
                    self.hover = None;
                    if self.overlay == Some(PANEL) {
                        self.paint(PANEL);
                    }
                }
                WM_LBUTTONUP if i == PANEL => {
                    self.drag_to(x);
                    if let Some(a) = self.drag.take() {
                        ReleaseCapture();
                        pending_drag = false;
                        if let Action::Brightness(v) = a {
                            self.light(Some(v));
                            self.paint(PANEL);
                        } else {
                            self.action(a);
                        }
                    }
                }
                WM_KEYDOWN if w == VK_ESCAPE as usize => self.dismiss(),
                WM_KEYDOWN if i == SEARCH => match w as u16 {
                    VK_UP | VK_DOWN => {
                        self.search.step(if w == VK_UP as usize { -1 } else { 1 });
                        self.paint(SEARCH);
                    }
                    VK_RETURN => {
                        if let Some(target) = self.search.selected().map(str::to_owned) {
                            self.dismiss();
                            open(&target);
                        }
                    }
                    _ => {
                        TranslateMessage(&msg);
                    }
                },
                WM_CHAR if i == SEARCH => {
                    if let Some(ch) = char::from_u32(w as u32) {
                        self.search.input(ch);
                        self.paint(SEARCH);
                    }
                }
                n if n != 0 && n == shell => {
                    if matches!(
                        w as u32 & 0x7fff,
                        HSHELL_WINDOWACTIVATED | HSHELL_WINDOWDESTROYED | HSHELL_WINDOWCREATED
                    ) {
                        SetTimer(bar, CHECK_DESKTOP, 120, None);
                    }
                }
                _ => {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
        self.dismiss();
        DeregisterShellHookWindow(bar);
        if let Some(prior) = self.prior_auto {
            if auto_hidden(bar) != prior {
                set_auto(bar, prior);
            }
        }
    }
}
unsafe fn start() -> Result<(), String> {
    let h = create()?;
    let (tx, rx) = channel();
    let mut app = Ui {
        h,
        buf: Default::default(),
        xy: [(0, 0); COUNT],
        scale: 1.,
        w: 1,
        hgt: 1,
        search: search::Search::new(),
        state: Default::default(),
        overlay: None,
        hover: None,
        drag: None,
        intent: Intent::default(),
        switch: dock::Switcher::default(),
        thumbs: Vec::new(),
        prefs: Preferences::load(),
        clear: false,
        bottom: 1,
        prior_auto: None,
        transition: None,
        progress: 1.,
        blocked: cursor(),
        full: false,
        reserved: None,
        registered: appbar(h[BAR], ABM_NEW) != 0,
        hotkey: RegisterHotKey(
            h[BAR],
            1,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            VK_SPACE as u32,
        ) != 0,

        tx,
        rx,
        wall_busy: false,
        light_busy: false,
        media_busy: false,

        motion: true,
        sample: None,
    };
    app.layout();
    app.pump();
    if app.hotkey {
        UnregisterHotKey(h[BAR], 1);
    }
    if app.registered {
        appbar(h[BAR], ABM_REMOVE);
    }
    for hwnd in h.into_iter().rev() {
        DestroyWindow(hwnd);
    }
    Ok(())
}
pub fn run() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let lock = CreateMutexW(null(), 0, wide("Local\\Tide.Desktop.0.1").as_ptr());
        if lock.is_null() {
            tell("Could not create Tide's session lock.");
            return;
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            tell("Tide is already running. Click its upper-left menu for options.");
            CloseHandle(lock);
            return;
        }
        let init = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) >= 0;
        if let Err(msg) = start() {
            tell(&msg);
        }
        if init {
            CoUninitialize();
        }
        CloseHandle(lock);
    }
}
