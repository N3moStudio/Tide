//! All UI mutations happen in the message pump. The app sleeps in GetMessageW
//! between input, clock changes and desktop notifications.
mod native;
use crate::{
    art::Canvas,
    bar,
    controls::{self, Action},
    device, dock, search, wall,
};
use native::*;
use std::{
    mem::size_of,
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
const TIME: usize = 1;
const FRAME: usize = 2;
const LAYOUT: usize = 3;
const APPS: usize = 4;
const TRACK: usize = 5;
const FADE: usize = 6;
const DRAG: usize = 7;
const MEASURE: usize = 8;
enum Reply {
    Light(Option<u8>),
    Track(Option<(bool, String, String)>),
    Wall(Result<(), String>),
}
struct Ui {
    h: [HWND; 4],
    buf: [Option<Surface>; 4],
    xy: [(i32, i32); 4],
    scale: f32,
    w: i32,
    hgt: i32,
    search: search::Search,
    state: controls::State,
    overlay: Option<usize>,
    hover: Option<Action>,
    drag: Option<Action>,
    pointer: Option<f32>,
    strength: f32,
    focus_x: Option<f32>,
    base: Option<tiny_skia::Pixmap>,
    magnify: bool,
    hidden: bool,
    full: bool,
    registered: bool,
    reserved: Option<(i32, i32, i32)>,
    hotkey: bool,
    apps: Apps,
    tx: Sender<Reply>,
    rx: Receiver<Reply>,
    wall_busy: bool,
    light_busy: bool,
    media_busy: bool,
    alpha: u8,
    motion: bool,
    sample: Option<(std::time::Instant, u64)>,
}
impl Ui {
    unsafe fn layout(&mut self) {
        let width = GetSystemMetrics(SM_CXSCREEN).max(1);
        let height = GetSystemMetrics(SM_CYSCREEN).max(1);
        self.scale = (GetDpiForSystem() as f32 / 96.)
            .min(width as f32 / dock::W as f32)
            .min(height as f32 / 550.)
            .max(0.25);
        self.w = (width as f32 / self.scale).round() as i32;
        self.hgt = (height as f32 / self.scale).round() as i32;
        let y = if self.registered {
            let bh = self.phys(bar::H);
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
        self.xy = [
            (0, top),
            ((self.w - dock::W) / 2, self.logical(bottom) - dock::H - 3),
            (self.w - controls::W - 8, top + 36),
            (
                (self.w - search::W) / 2,
                ((self.hgt - search::H) / 3).max(top + 34),
            ),
        ];
        self.base = None;
        self.dismiss();
        self.refresh();
        self.paint(BAR);
        self.paint(DOCK);
        self.visibility();
    }
    fn phys(&self, v: i32) -> i32 {
        (v as f32 * self.scale).round() as i32
    }
    fn logical(&self, v: i32) -> i32 {
        (v as f32 / self.scale).floor() as i32
    }
    unsafe fn visibility(&self) {
        for i in [BAR, DOCK] {
            ShowWindow(
                self.h[i],
                if self.full || (i == DOCK && self.hidden) {
                    SW_HIDE
                } else {
                    SW_SHOWNOACTIVATE
                },
            );
        }
    }
    unsafe fn refresh(&mut self) {
        self.apps = running();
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
    unsafe fn paint(&mut self, i: usize) {
        let (w, h) = [
            (self.w, bar::H),
            (dock::W, dock::H),
            (controls::W, controls::H),
            (search::W, search::H),
        ][i];
        let (x, y) = self.xy[i];
        let mut c = Canvas::new(w, h, self.scale, x, y, self.w, self.hgt);
        match i {
            BAR => {
                let (date, power, delay) = clock();
                bar::draw(&mut c, w, &date, power);
                SetTimer(self.h[BAR], TIME, delay, None);
            }
            DOCK => {
                if let Some(b) = &self.base {
                    c.pix.data_mut().copy_from_slice(b.data());
                } else {
                    dock::base(&mut c);
                    self.base = Some(c.pix.clone());
                }
                dock::draw(
                    &mut c,
                    self.focus_x,
                    self.strength,
                    &self.apps.map(|v| !v.is_null()),
                );
            }
            PANEL => controls::draw(&mut c, &self.state, self.hover),
            _ => self.search.draw(&mut c),
        }
        let p = POINT {
            x: self.phys(x),
            y: self.phys(y),
        };
        if !Surface::present(
            &mut self.buf[i],
            self.h[i],
            &c,
            p,
            if i >= PANEL { self.alpha } else { 255 },
        ) {
            PostMessageW(self.h[BAR], EXIT, 1, 0);
        }
    }
    unsafe fn dismiss(&mut self) {
        if let Some(i) = self.overlay.take() {
            self.drag = None;
            self.hover = None;
            if GetCapture() == self.h[i] {
                ReleaseCapture();
            }
            KillTimer(self.h[BAR], FADE);
            KillTimer(self.h[BAR], DRAG);
            ShowWindow(self.h[i], SW_HIDE);
            self.buf[i] = None;
        }
    }
    unsafe fn toggle(&mut self, i: usize) {
        let same = self.overlay == Some(i);
        self.dismiss();
        if same {
            return;
        }
        self.overlay = Some(i);
        self.alpha = if self.motion { 145 } else { 255 };
        if i == SEARCH {
            self.search.reset();
        } else {
            self.volume();
            self.light(None);
            self.track();
        }
        self.paint(i);
        ShowWindow(self.h[i], SW_SHOW);
        SetForegroundWindow(self.h[i]);
        SetFocus(self.h[i]);
        if self.alpha < 255 {
            SetTimer(self.h[BAR], FADE, 16, None);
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
            "Apply the blue Tide wallpaper to all displays? ",
            "Tide saves your current picture path for Restore. ",
            "The wallpaper stays in place after you quit."
        );
        let about = concat!(
            "Tide 0.1   ·   Native Rust for Windows 11\n\n",
            "Click the sliders in the top bar for Control Center. Right-click the bar or dock ",
            "for this menu. Esc closes panels.\n\n",
            "For the closest match, apply Tide wallpaper and enable taskbar auto-hide. ",
            "Use the same menu to undo both changes before quitting."
        );
        match menu(self.h[BAR], restore, self.magnify, self.hidden, self.hotkey) {
            1 => self.toggle(SEARCH),
            2 => self.toggle(PANEL),
            3 => {
                self.magnify = !self.magnify;
                self.pointer = None;
                self.animate();
            }
            4 => {
                self.hidden = !self.hidden;
                self.visibility();
            }
            5 => open("ms-settings:taskbar"),
            9 => {
                let old = appbar(self.h[BAR], ABM_GETSTATE) as u32;
                let mut data = APPBARDATA {
                    cbSize: size_of::<APPBARDATA>() as u32,
                    hWnd: self.h[BAR],
                    lParam: (old ^ ABS_AUTOHIDE) as isize,
                    ..Default::default()
                };
                if SHAppBarMessage(ABM_SETSTATE, &mut data) == 0 {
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
            7 => tell(about),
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
            Project => "ms-settings:display-advanced",
            Night => "ms-settings:nightlight",
            Settings => "ms-settings:",
            Focus => "ms-settings:quiethours",
            Screenshot => "ms-screenclip:",
            Power => "ms-settings:powersleep",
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
            BAR => match bar::hit(x, self.w) {
                bar::Item::Menu | bar::Item::View => self.menu(),
                bar::Item::Search => self.toggle(SEARCH),
                bar::Item::Controls => self.toggle(PANEL),
                item => {
                    self.dismiss();
                    open(match item {
                        bar::Item::Battery => "ms-settings:powersleep",
                        bar::Item::Files => "shell:MyComputerFolder",
                        _ => "ms-settings:dateandtime",
                    });
                }
            },
            DOCK => {
                if let Some(k) =
                    dock::hit_hover(x, y, self.focus_x, self.strength).or_else(|| dock::hit(x, y))
                {
                    if k == 1 {
                        self.toggle(SEARCH);
                    } else {
                        self.dismiss();
                        self.apps = running();
                        activate(k, &self.apps);
                    }
                }
            }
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
        let y = match self.drag {
            Some(Action::Volume(_)) => 373,
            Some(Action::Brightness(_)) => 311,
            _ => return,
        };
        if let Some(a) = controls::hit(x.clamp(26, 273), y) {
            match a {
                Action::Volume(v) => self.state.volume = v,
                Action::Brightness(v) => self.state.brightness = v,
                _ => return,
            }
            self.drag = Some(a);
        }
    }
    unsafe fn animate(&mut self) {
        let goal = if self.pointer.is_some() && self.magnify {
            1.0
        } else {
            0.0
        };
        self.strength += (goal - self.strength).clamp(-0.2, 0.2);
        if !self.motion || (self.strength - goal).abs() < 0.01 {
            self.strength = goal;
        }
        if self.pointer.is_some() || self.strength == 0. {
            self.focus_x = self.pointer;
        }
        self.paint(DOCK);
        if self.strength == goal {
            KillTimer(self.h[BAR], FRAME);
        }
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
            TIME => self.paint(BAR),
            FRAME => self.animate(),
            LAYOUT => self.layout(),
            APPS => {
                let old = self.apps;
                self.refresh();
                if self.apps != old {
                    self.paint(DOCK);
                }
            }
            TRACK => {
                if self.overlay == Some(PANEL) {
                    self.track();
                }
            }
            FADE => {
                if let Some(i) = self.overlay {
                    self.alpha = self.alpha.saturating_add(30);
                    self.paint(i);
                    if self.alpha < 255 {
                        SetTimer(h, FADE, 16, None);
                    }
                }
            }
            DRAG => {
                if self.drag.is_some() {
                    self.paint(PANEL);
                }
            }
            _ => {}
        }
    }
    unsafe fn pump(&mut self) {
        let bar = self.h[BAR];
        let shell = RegisterWindowMessageW(wide("SHELLHOOK").as_ptr());
        RegisterShellHookWindow(bar);
        let mut msg = MSG::default();
        let mut pending_frame = false;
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
                        self.full = l != 0;
                        self.visibility();
                        if self.full {
                            self.dismiss();
                        }
                    }
                    ABN_POSCHANGED => {
                        SetTimer(bar, LAYOUT, 150, None);
                    }
                    _ => {}
                },
                WM_HOTKEY => self.toggle(SEARCH),
                WM_TIMER => {
                    if w == FRAME {
                        pending_frame = false;
                    }
                    if w == DRAG {
                        pending_drag = false;
                    }
                    self.timer(w);
                }
                WM_LBUTTONDOWN => {
                    pending_drag = false;
                    self.click(i, x, y);
                }
                WM_RBUTTONUP => self.menu(),
                WM_CLOSE => {
                    PostMessageW(bar, EXIT, 0, 0);
                }
                WM_MOUSEMOVE if i == DOCK => {
                    if self.pointer.is_none() {
                        leave(msg.hwnd);
                    }
                    self.pointer = Some(x as f32);
                    if !pending_frame {
                        SetTimer(bar, FRAME, 16, None);
                        pending_frame = true;
                    }
                }
                LEAVE if i == DOCK => {
                    self.pointer = None;
                    SetTimer(bar, FRAME, 16, None);
                    pending_frame = true;
                }
                WM_MOUSEMOVE if i == PANEL => {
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
                        w as u32,
                        HSHELL_WINDOWCREATED | HSHELL_WINDOWDESTROYED | HSHELL_WINDOWACTIVATED
                    ) {
                        SetTimer(bar, APPS, 180, None);
                    }
                }
                _ => {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
        DeregisterShellHookWindow(bar);
    }
}
unsafe fn start() -> Result<(), String> {
    let h = create()?;
    let (tx, rx) = channel();
    let mut app = Ui {
        h,
        buf: Default::default(),
        xy: [(0, 0); 4],
        scale: 1.,
        w: 1,
        hgt: 1,
        search: search::Search::new(),
        state: Default::default(),
        overlay: None,
        hover: None,
        drag: None,
        pointer: None,
        strength: 0.,
        focus_x: None,
        base: None,
        magnify: true,
        hidden: false,
        full: false,
        reserved: None,
        registered: appbar(h[BAR], ABM_NEW) != 0,
        hotkey: RegisterHotKey(
            h[BAR],
            1,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            VK_SPACE as u32,
        ) != 0,
        apps: [null_mut(); 10],
        tx,
        rx,
        wall_busy: false,
        light_busy: false,
        media_busy: false,
        alpha: 255,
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
            tell("Tide is already running. Right-click its dock for options.");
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
