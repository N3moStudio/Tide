//! Win32 interop. The window procedure never borrows the Rust UI state. It
//! defers synchronous notifications to the owning thread's outer message pump.
use super::*;
use std::sync::atomic::{AtomicU32, Ordering};
use windows_sys::Win32::{
    Graphics::Gdi::*,
    System::{LibraryLoader::GetModuleHandleW, Threading::*},
};
pub const DISMISS: u32 = WM_APP + 1;
pub const RELAYOUT: u32 = WM_APP + 2;
pub const APPBAR: u32 = WM_APP + 3;
pub const EXIT: u32 = WM_APP + 4;
pub const RESTART: u32 = WM_APP + 5;
pub const LOST: u32 = WM_APP + 6;
pub const UPDATE: u32 = WM_APP + 7;
pub const LEAVE: u32 = 675;
static TASKBAR: AtomicU32 = AtomicU32::new(0);
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
unsafe extern "system" fn procedure(h: HWND, msg: u32, w: usize, l: isize) -> isize {
    let event = match msg {
        WM_CLOSE => EXIT,
        APPBAR => APPBAR,
        WM_SETTINGCHANGE if matches!(w as u32, SPI_SETWORKAREA | SPI_SETCLIENTAREAANIMATION) => {
            RELAYOUT
        }
        WM_POWERBROADCAST
            if matches!(w as u32, PBT_APMRESUMEAUTOMATIC | PBT_APMPOWERSTATUSCHANGE) =>
        {
            RELAYOUT
        }
        WM_TIMECHANGE => RELAYOUT,
        WM_DISPLAYCHANGE | WM_DPICHANGED => RELAYOUT,
        WM_ACTIVATEAPP if w == 0 => DISMISS,
        WM_CAPTURECHANGED => LOST,
        x if x != 0 && x == TASKBAR.load(Ordering::Relaxed) => RESTART,
        _ => return DefWindowProcW(h, msg, w, l),
    };
    PostMessageW(h, event, w, l);
    0
}
pub unsafe fn create() -> Result<[HWND; COUNT], String> {
    let class = wide("Tide.Glass.Shell.v1");
    let module = GetModuleHandleW(null());
    TASKBAR.store(
        RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
        Ordering::Relaxed,
    );
    let wc = WNDCLASSW {
        lpfnWndProc: Some(procedure),
        hInstance: module,
        lpszClassName: class.as_ptr(),
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        ..Default::default()
    };
    if RegisterClassW(&wc) == 0 {
        return Err("Could not register Tide windows.".into());
    }
    let mut handles = [null_mut(); COUNT];
    for (i, name) in [
        "Tide",
        "Tide Dock",
        "Tide Control Center",
        "Tide Search",
        "Tide Clock",
        "Tide Windows",
        "Tide Switcher",
    ]
    .iter()
    .enumerate()
    {
        handles[i] = CreateWindowExW(
            WS_EX_LAYERED
                | WS_EX_TOOLWINDOW
                | WS_EX_TOPMOST
                | if matches!(i, DOCK | SIDE | SWITCH) {
                    WS_EX_NOACTIVATE
                } else {
                    0
                },
            class.as_ptr(),
            wide(name).as_ptr(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            module,
            null(),
        );
        if handles[i].is_null() {
            return Err(format!("Unable to open {name}."));
        }
    }
    Ok(handles)
}

/// One reusable DIB per visible surface. UpdateLayeredWindow takes premultiplied
/// BGRA. Only the channel order needs changing for tiny-skia's premultiplied RGBA.
pub struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    size: SIZE,
}
impl Surface {
    unsafe fn new(w: i32, h: i32) -> Option<Self> {
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return None;
        }
        let mut ptr = null_mut();
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let bitmap = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut ptr, null_mut(), 0);
        if bitmap.is_null() {
            DeleteDC(dc);
            return None;
        }
        let old = SelectObject(dc, bitmap);
        if old.is_null() {
            DeleteObject(bitmap);
            DeleteDC(dc);
            return None;
        }
        Some(Self {
            dc,
            bitmap,
            old,
            bits: ptr.cast(),
            size: SIZE { cx: w, cy: h },
        })
    }
    pub unsafe fn present(
        slot: &mut Option<Self>,
        h: HWND,
        c: &Canvas,
        p: POINT,
        alpha: u8,
    ) -> bool {
        let (width, height) = (c.pix.width() as i32, c.pix.height() as i32);
        if slot
            .as_ref()
            .is_none_or(|a| a.size.cx != width || a.size.cy != height)
        {
            *slot = Self::new(width, height);
        }
        let Some(s) = slot.as_mut() else { return false };
        let buf = std::slice::from_raw_parts_mut(s.bits, c.pix.data().len());
        for (dst, src) in buf
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(c.pix.data().as_chunks::<4>().0)
        {
            dst.copy_from_slice(&[src[2], src[1], src[0], src[3]]);
        }
        s.move_to(h, p, alpha)
    }
    // Reuse the exact same DIB through the whole transition. The compositor
    // changes placement and opacity without text layout or per-frame raster.
    pub unsafe fn move_to(&self, h: HWND, p: POINT, alpha: u8) -> bool {
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: alpha,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        UpdateLayeredWindow(
            h,
            null_mut(),
            &p,
            &self.size,
            self.dc,
            &POINT::default(),
            0,
            &blend,
            ULW_ALPHA,
        ) != 0
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}
pub unsafe fn tell(s: &str) {
    MessageBoxW(
        null_mut(),
        wide(s).as_ptr(),
        wide("Tide").as_ptr(),
        MB_OK | MB_ICONINFORMATION | MB_TOPMOST,
    );
}
pub unsafe fn launch(s: &str) -> bool {
    let (s, args) = if s.starts_with("shell:") {
        (
            format!(
                "{}\\explorer.exe",
                std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into())
            ),
            Some(wide(&format!("\"{s}\""))),
        )
    } else {
        (s.to_string(), None)
    };
    let ret = ShellExecuteW(
        null_mut(),
        null(),
        wide(&s).as_ptr(),
        args.as_ref().map_or(null(), |p| p.as_ptr()),
        null(),
        SW_SHOWNORMAL,
    ) as isize;
    ret > 32
}
pub unsafe fn open(s: &str) {
    if !launch(s) {
        tell("No app is registered for that action. Check Windows Default apps.")
    }
}
pub unsafe fn appbar(h: HWND, op: u32) -> usize {
    let mut d = APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: h,
        uCallbackMessage: APPBAR,
        ..Default::default()
    };
    SHAppBarMessage(op, &mut d)
}
pub unsafe fn reserve(h: HWND, width: i32, height: i32, previous: Option<(i32, i32, i32)>) -> i32 {
    let mut d = APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: h,
        uEdge: ABE_TOP,
        rc: RECT {
            left: 0,
            top: 0,
            right: width,
            bottom: height,
        },
        ..Default::default()
    };
    SHAppBarMessage(ABM_QUERYPOS, &mut d);
    d.rc.bottom = d.rc.top + height;
    if previous != Some((width, height, d.rc.top)) {
        SHAppBarMessage(ABM_SETPOS, &mut d);
    }
    d.rc.top
}
pub unsafe fn clock() -> (String, Option<u8>, u32) {
    let mut t = SYSTEMTIME::default();
    GetLocalTime(&mut t);
    let date = format!(
        "{}:{:02} {}",
        (t.wHour + 11) % 12 + 1,
        t.wMinute,
        if t.wHour < 12 { "AM" } else { "PM" }
    );
    let mut b = SYSTEM_POWER_STATUS::default();
    let power = (GetSystemPowerStatus(&mut b) != 0 && b.BatteryLifePercent <= 100)
        .then_some(b.BatteryLifePercent);
    (
        date,
        power,
        60050 - (t.wSecond as u32 * 1000 + t.wMilliseconds as u32).min(60000),
    )
}
pub unsafe fn leave(h: HWND) {
    let mut e = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: h,
        dwHoverTime: 0,
    };
    TrackMouseEvent(&mut e);
}
pub unsafe fn menu(h: HWND, restore: bool, prefs: Preferences) -> i32 {
    let auto = appbar(h, ABM_GETSTATE) as u32 & ABS_AUTOHIDE != 0;
    let m = CreatePopupMenu();
    if m.is_null() {
        return 0;
    }
    for (id, text) in [
        (11, "Show bottom line on desktop"),
        (12, "Show left line on desktop"),
        (3, "Live window previews"),
        (0, ""),
        (9, "Auto-hide Windows taskbar"),
        (5, "Taskbar settings…"),
        (
            6,
            if restore {
                "Restore previous wallpaper"
            } else {
                "Apply Tide wallpaper…"
            },
        ),
        (0, ""),
        (10, "Measure CPU and memory (10 s)"),
        (7, "About Tide"),
        (8, "Quit Tide"),
    ] {
        let opt = if id == 0 {
            MF_SEPARATOR
        } else if (id == 3 && prefs.previews)
            || (id == 11 && prefs.bottom)
            || (id == 12 && prefs.left)
            || (id == 9 && auto)
        {
            MF_CHECKED
        } else {
            MF_STRING
        };
        AppendMenuW(m, opt, id, wide(text).as_ptr());
    }
    let mut pt = POINT::default();
    GetCursorPos(&mut pt);
    SetForegroundWindow(h);
    let choice = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, h, null());
    DestroyMenu(m);
    choice
}
/// The DWM owns the live image. Tide keeps a handle only until the rail
/// closes, paging changes, or the user turns off previews.
pub struct Thumbnail(isize);
impl Drop for Thumbnail {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Graphics::Dwm::DwmUnregisterThumbnail(self.0);
        }
    }
}
pub unsafe fn thumbnails(host: HWND, switch: &dock::Switcher, scale: f32) -> Vec<Thumbnail> {
    use windows_sys::Win32::Graphics::Dwm::*;
    let mut list = Vec::new();
    let px = |v: i32| (v as f32 * scale).round() as i32;
    for (index, x, y, w, h) in switch.previews() {
        let info = &switch.windows[index];
        let source = info.id as HWND;
        let mut pid = 0;
        GetWindowThreadProcessId(source, &mut pid);
        let mut handle = 0;
        if pid == 0 || pid != info.pid || DwmRegisterThumbnail(host, source, &mut handle) < 0 {
            continue;
        }
        let token = Thumbnail(handle);
        let mut sz = SIZE::default();
        if DwmQueryThumbnailSourceSize(handle, &mut sz) < 0 || sz.cx < 1 || sz.cy < 1 {
            continue;
        }
        let ratio = (px(w) as f32 / sz.cx as f32).min(px(h) as f32 / sz.cy as f32);
        let (width, height) = (
            (ratio * sz.cx as f32).round() as i32,
            (ratio * sz.cy as f32).round() as i32,
        );
        let left = px(x) + (px(w) - width) / 2;
        let top = px(y) + (px(h) - height) / 2;
        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION,
            fVisible: 1,
            rcDestination: RECT {
                left,
                top,
                right: left + width,
                bottom: top + height,
            },
            ..Default::default()
        };
        if DwmUpdateThumbnailProperties(handle, &props) >= 0 {
            list.push(token);
        }
    }
    list
}

/// Two process-counter reads per measurement. No background sampler.
pub unsafe fn counters() -> Option<(u64, usize, usize)> {
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX,
    };
    let process = GetCurrentProcess();
    let mut ticks = [FILETIME::default(); 4];
    let mut m = PROCESS_MEMORY_COUNTERS_EX {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    if GetProcessTimes(
        process,
        &mut ticks[0],
        &mut ticks[1],
        &mut ticks[2],
        &mut ticks[3],
    ) == 0
        || K32GetProcessMemoryInfo(
            process,
            (&mut m as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
            m.cb,
        ) == 0
    {
        return None;
    }
    let total = ticks[2..]
        .iter()
        .map(|t| ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64)
        .sum();
    Some((total, m.WorkingSetSize, m.PrivateUsage))
}

pub unsafe fn auto_hidden(h: HWND) -> bool {
    appbar(h, ABM_GETSTATE) as u32 & ABS_AUTOHIDE != 0
}
pub unsafe fn set_auto(h: HWND, on: bool) -> bool {
    let old = appbar(h, ABM_GETSTATE) as u32;
    let flags = if on {
        old | ABS_AUTOHIDE
    } else {
        old & !ABS_AUTOHIDE
    };
    let mut data = APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: h,
        lParam: flags as isize,
        ..Default::default()
    };
    SHAppBarMessage(ABM_SETSTATE, &mut data) != 0
}

// Out-of-context events execute on the thread that installed the watch.
// Coalesce duplicate notifications into one desktop check after the shell
// settles. No global mouse hook and no periodic window enumeration.
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
thread_local! {static WATCH_TARGET:std::cell::Cell<HWND>=const{std::cell::Cell::new(null_mut())};}
unsafe extern "system" fn changed(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    let target = WATCH_TARGET.get();
    if !target.is_null() {
        SetTimer(target, CHECK_DESKTOP, 100, None);
    }
}
pub struct DesktopWatch(Vec<HWINEVENTHOOK>);
impl DesktopWatch {
    pub unsafe fn new(target: HWND) -> Self {
        WATCH_TARGET.set(target);
        let mut hooks = Vec::new();
        for (from, to) in [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND),
            (EVENT_SYSTEM_SWITCHEND, EVENT_SYSTEM_MINIMIZEEND),
            (EVENT_SYSTEM_DESKTOPSWITCH, EVENT_SYSTEM_DESKTOPSWITCH),
        ] {
            let hook = SetWinEventHook(
                from,
                to,
                null_mut(),
                Some(changed),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            );
            if !hook.is_null() {
                hooks.push(hook);
            }
        }
        Self(hooks)
    }
}
impl Drop for DesktopWatch {
    fn drop(&mut self) {
        WATCH_TARGET.set(null_mut());
        for &hook in &self.0 {
            unsafe {
                UnhookWinEvent(hook);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Exercise real Win32 DIB uploads on a Windows runner without registering
    // appbars, touching device settings or showing anything on its desktop.
    #[test]
    fn layered_windows_upload_resize_and_destroy() {
        unsafe {
            let handles = create().unwrap();
            for h in handles {
                let mut slot = None;
                for scale in [1.0, 1.5, 1.5, 2.] {
                    let mut c = Canvas::new(180, 64, scale, 0, 0, 1440, 900);
                    c.glass(3., 3., 174., 58., 20.);
                    assert!(Surface::present(
                        &mut slot,
                        h,
                        &c,
                        POINT { x: 0, y: 0 },
                        255
                    ));
                    let mut rc = RECT::default();
                    assert_ne!(GetWindowRect(h, &mut rc), 0);
                    assert_eq!(rc.right - rc.left, c.pix.width() as i32);
                }
                assert_ne!(DestroyWindow(h), 0);
            }
        }
    }
}
