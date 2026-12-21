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
        WM_SETTINGCHANGE if w == SPI_SETWORKAREA as usize => RELAYOUT,
        WM_DISPLAYCHANGE | WM_DPICHANGED => RELAYOUT,
        WM_ACTIVATEAPP if w == 0 => DISMISS,
        WM_CAPTURECHANGED => LOST,
        x if x != 0 && x == TASKBAR.load(Ordering::Relaxed) => RESTART,
        _ => return DefWindowProcW(h, msg, w, l),
    };
    PostMessageW(h, event, w, l);
    0
}
pub unsafe fn create() -> Result<[HWND; 4], String> {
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
    let mut handles = [null_mut(); 4];
    for (i, name) in ["Tide", "Tide Dock", "Tide Control Center", "Tide Search"]
        .iter()
        .enumerate()
    {
        handles[i] = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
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
        for (dst, src) in buf.chunks_exact_mut(4).zip(c.pix.data().chunks_exact(4)) {
            dst.copy_from_slice(&[src[2], src[1], src[0], src[3]]);
        }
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
            &s.size,
            s.dc,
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
    let day = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]
        .get(t.wDayOfWeek as usize)
        .unwrap_or(&"");
    let mon = [
        "", "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ]
    .get(t.wMonth as usize)
    .unwrap_or(&"");
    let date = format!(
        "{day} {mon} {}   {}:{:02} {}",
        t.wDay,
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
pub unsafe fn menu(h: HWND, restore: bool, magnify: bool, hide: bool, hotkey: bool) -> i32 {
    let auto = appbar(h, ABM_GETSTATE) as u32 & ABS_AUTOHIDE != 0;
    let m = CreatePopupMenu();
    if m.is_null() {
        return 0;
    }
    for (id, text) in [
        (
            1,
            if hotkey {
                "Search\tCtrl+Alt+Space"
            } else {
                "Search"
            },
        ),
        (2, "Control Center"),
        (0, ""),
        (3, "Dock magnification"),
        (4, "Hide dock"),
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
        } else if (id == 3 && magnify) || (id == 4 && hide) || (id == 9 && auto) {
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
pub type Apps = [HWND; 10];
unsafe extern "system" fn collect(h: HWND, ptr: isize) -> i32 {
    if IsWindowVisible(h) == 0
        || GetWindowTextLengthW(h) == 0
        || GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0
    {
        return 1;
    }
    let mut class = [0u16; 64];
    let n = GetClassNameW(h, class.as_mut_ptr(), 64);
    let name = String::from_utf16_lossy(&class[..n as usize]);
    let slot = if name == "CabinetWClass" {
        0
    } else {
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if p.is_null() {
            return 1;
        }
        let mut path = [0u16; 512];
        let mut n = 512;
        let ok = QueryFullProcessImageNameW(p, 0, path.as_mut_ptr(), &mut n);
        CloseHandle(p);
        if ok == 0 {
            return 1;
        }
        let exe = String::from_utf16_lossy(&path[..n as usize]).to_ascii_lowercase();
        match exe.rsplit('\\').next().unwrap_or("") {
            "chrome.exe" | "msedge.exe" | "firefox.exe" | "brave.exe" | "opera.exe"
            | "vivaldi.exe" | "zen.exe" => 2,
            "olk.exe" | "outlook.exe" | "thunderbird.exe" => 3,
            "photos.exe" | "microsoft.photos.exe" => 4,
            "spotify.exe" | "microsoft.media.player.exe" | "music.ui.exe" => 5,
            "windowsterminal.exe" | "powershell.exe" | "pwsh.exe" => 6,
            "winstore.app.exe" => 7,
            "systemsettings.exe" => 8,
            _ => return 1,
        }
    };
    let a = &mut *(ptr as *mut Apps);
    if a[slot].is_null() {
        a[slot] = h;
    }
    1
}
pub unsafe fn running() -> Apps {
    let mut a = [null_mut(); 10];
    EnumWindows(Some(collect), &mut a as *mut Apps as isize);
    a
}
pub unsafe fn activate(index: usize, apps: &Apps) {
    let h = apps[index];
    if !h.is_null() && IsWindow(h) != 0 {
        if IsIconic(h) != 0 {
            ShowWindowAsync(h, SW_RESTORE);
        }
        if SetForegroundWindow(h) != 0 {
            return;
        }
    }
    let system = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    match index {
        0 => open("shell:MyComputerFolder"),
        2 => {
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            let ok = AssocQueryStringW(
                ASSOCF_IS_PROTOCOL,
                ASSOCSTR_EXECUTABLE,
                wide("https").as_ptr(),
                wide("open").as_ptr(),
                buf.as_mut_ptr(),
                &mut len,
            );
            if ok == 0 && len > 1 && len <= 1024 {
                let path = String::from_utf16_lossy(&buf[..len as usize - 1]);
                if std::path::Path::new(&path).is_absolute() && launch(&path) {
                    return;
                }
            }
            open("ms-settings:defaultapps");
        }
        3 => open("mailto:"),
        4 => open("ms-photos:"),
        5 => {
            if !launch("mswindowsmusic:") {
                open("shell:My Music")
            }
        }
        6 => {
            let wt = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default())
                .join("Microsoft/WindowsApps/wt.exe");
            if !wt.is_absolute() || !wt.exists() || !launch(&wt.to_string_lossy()) {
                open(&format!(
                    r"{system}\System32\WindowsPowerShell\v1.0\powershell.exe"
                ));
            }
        }
        7 => open("ms-windows-store://home"),
        8 => open("ms-settings:"),
        9 => open("shell:RecycleBinFolder"),
        _ => {}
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

/// Two process-counter reads per measurement. No background sampler.
pub unsafe fn counters() -> Option<(u64, usize, usize)> {
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX,
    };
    let process = GetCurrentProcess();
    let mut ticks = [FILETIME::default(); 4];
    let mut m = PROCESS_MEMORY_COUNTERS_EX::default();
    m.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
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
