//! On-demand, Z-ordered snapshots. No polling, image-file IO or screen capture.
use crate::dock::Window;
use std::{
    collections::HashMap,
    mem::size_of,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use tiny_skia::Pixmap;
use windows_sys::Win32::{
    Foundation::{CloseHandle, HWND, RECT},
    Graphics::{
        Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED},
        Gdi::*,
    },
    System::Threading::*,
    UI::{Input::KeyboardAndMouse::IsWindowEnabled, WindowsAndMessaging::*},
};

unsafe fn pid(hwnd: HWND) -> u32 {
    let mut id = 0;
    GetWindowThreadProcessId(hwnd, &mut id);
    id
}

unsafe fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
    String::from_utf16_lossy(&buf[..n as usize])
}

fn shell(class: &str) -> bool {
    matches!(
        class,
        "#32769"
            | "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Windows.UI.Composition.DesktopWindowContentBridge"
            | "Tide.Glass.Shell.v1"
    )
}

fn eligible(ex: u32, owned: bool) -> bool {
    ex & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) == 0 && (!owned || ex & WS_EX_APPWINDOW != 0)
}

unsafe fn cloaked(hwnd: HWND) -> bool {
    let mut flags = 0u32;
    DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED as u32,
        (&mut flags as *mut u32).cast(),
        size_of::<u32>() as u32,
    ) >= 0
        && flags != 0
}

unsafe fn path(id: u32) -> Option<String> {
    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
    if process.is_null() {
        return None;
    }
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len);
    CloseHandle(process);
    (ok != 0 && len > 0).then(|| String::from_utf16_lossy(&buf[..len as usize]))
}

fn identity(id: u32, image: Option<&str>) -> (String, String) {
    let Some(path) = image else {
        return (format!("pid:{id}"), "App".into());
    };
    let key = path.to_lowercase();
    let fallback = path.rsplit('\\').next().unwrap_or(path);
    let stem = fallback.rsplit_once('.').map_or(fallback, |(s, _)| s);
    let name = match key.rsplit('\\').next().unwrap_or(&key) {
        "explorer.exe" => "Files",
        "msedge.exe" => "Edge",
        "chrome.exe" => "Chrome",
        "firefox.exe" => "Firefox",
        "code.exe" => "VS Code",
        "winword.exe" => "Word",
        "excel.exe" => "Excel",
        "powerpnt.exe" => "PowerPoint",
        "ms-teams.exe" => "Teams",
        "olk.exe" | "outlook.exe" => "Outlook",
        "windowsterminal.exe" => "Terminal",
        "systemsettings.exe" => "Settings",
        "microsoft.photos.exe" => "Photos",
        "microsoft.media.player.exe" | "music.ui.exe" => "Media Player",
        "winstore.app.exe" => "Store",
        "notepad.exe" => "Notepad",
        "applicationframehost.exe" => return (format!("host:{id}"), "App".into()),
        _ => stem,
    };
    (key, name.into())
}

// Draw over black and white to recover premultiplied alpha for both old
// AND-mask icons and modern ARGB icons. The original HICON is borrowed.
const SIDE: i32 = 48;
unsafe fn render_icon(icon: HICON) -> Option<Pixmap> {
    if icon.is_null() {
        return None;
    }
    let mut pix = Pixmap::new(SIDE as u32, SIDE as u32)?;
    let dc = CreateCompatibleDC(null_mut());
    if dc.is_null() {
        return None;
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: SIDE,
            biHeight: -2 * SIDE,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = null_mut();
    let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if bitmap.is_null() {
        DeleteDC(dc);
        return None;
    }
    let old = SelectObject(dc, bitmap);
    let mut ok = !old.is_null() && !bits.is_null();
    if ok {
        let n = pix.data().len();
        let ptr = bits.cast::<u8>();
        ptr.write_bytes(0, n);
        ptr.add(n).write_bytes(255, n);
        for y in [0, SIDE] {
            ok &= DrawIconEx(dc, 0, y, icon, SIDE, SIDE, 0, null_mut(), DI_NORMAL) != 0;
        }
        ok &= GdiFlush() != 0;
        if ok {
            let (black, white) = std::slice::from_raw_parts(ptr, 2 * n).split_at(n);
            for ((out, b), w) in pix
                .data_mut()
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(black.as_chunks::<4>().0)
                .zip(white.as_chunks::<4>().0)
            {
                let alpha = 255 - w[1].saturating_sub(b[1]);
                out.copy_from_slice(&[b[2].min(alpha), b[1].min(alpha), b[0].min(alpha), alpha]);
            }
        }
    }
    if !old.is_null() {
        SelectObject(dc, old);
    }
    DeleteObject(bitmap);
    DeleteDC(dc);
    (ok && pix.data().as_chunks::<4>().0.iter().any(|p| p[3] != 0)).then_some(pix)
}

unsafe fn icon_handle(hwnd: HWND, deadline: Instant) -> usize {
    // A hung app must not hold up the whole switcher. Fall back to its
    // class icon once the snapshot's shared messaging budget runs out.
    let mut icon = 0;
    if Instant::now() < deadline
        && SendMessageTimeoutW(
            hwnd,
            WM_GETICON,
            ICON_BIG as usize,
            0,
            SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT | SMTO_BLOCK,
            4,
            &mut icon,
        ) != 0
        && icon != 0
    {
        return icon;
    }
    let big = GetClassLongPtrW(hwnd, GCLP_HICON);
    if big != 0 {
        big
    } else {
        GetClassLongPtrW(hwnd, GCLP_HICONSM)
    }
}

struct Snapshot {
    windows: Vec<Window>,
    names: HashMap<u32, (String, String)>,
    icons: HashMap<usize, Option<Pixmap>>,
    deadline: Instant,
}

unsafe extern "system" fn visit(hwnd: HWND, data: isize) -> i32 {
    if IsWindowVisible(hwnd) == 0
        || !eligible(
            GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32,
            !GetWindow(hwnd, GW_OWNER).is_null(),
        )
    {
        return 1;
    }
    let owner = pid(hwnd);
    if owner == 0 || owner == GetCurrentProcessId() || hwnd == GetShellWindow() {
        return 1;
    }
    let class = class_name(hwnd);
    if shell(&class) || cloaked(hwnd) {
        return 1;
    }
    let mut buf = [0u16; 512];
    let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
    let title = String::from_utf16_lossy(&buf[..n as usize]);
    if title.trim().is_empty() {
        return 1;
    }
    // Older Store apps have the same frame host executable. Use the
    // embedded app's identity while still activating the frame itself.
    let app = if class == "ApplicationFrameWindow" {
        let child = FindWindowExW(
            hwnd,
            null_mut(),
            windows_sys::w!("Windows.UI.Core.CoreWindow"),
            null(),
        );
        if child.is_null() {
            owner
        } else {
            pid(child)
        }
    } else {
        owner
    };
    let snapshot = &mut *(data as *mut Snapshot);
    let (mut key, name) = snapshot
        .names
        .entry(app)
        .or_insert_with(|| identity(app, path(app).as_deref()))
        .clone();
    if key.starts_with("host:") {
        key = format!("frame:{}", hwnd as usize);
    }
    let handle = icon_handle(hwnd, snapshot.deadline);
    let icon = snapshot
        .icons
        .entry(handle)
        .or_insert_with(|| render_icon(handle as HICON))
        .clone();
    snapshot.windows.push(Window {
        id: hwnd as usize,
        pid: owner,
        key,
        name,
        title,
        icon,
    });
    1
}

pub unsafe fn collect() -> Vec<Window> {
    let mut snapshot = Snapshot {
        windows: Vec::new(),
        names: HashMap::new(),
        icons: HashMap::new(),
        deadline: Instant::now() + Duration::from_millis(12),
    };
    EnumWindows(Some(visit), &mut snapshot as *mut Snapshot as isize);
    snapshot.windows
}

pub unsafe fn activate(window: &Window) -> bool {
    let hwnd = window.id as HWND;
    // Do not activate an unrelated window if Windows recycled the handle.
    if hwnd.is_null()
        || window.pid == 0
        || pid(hwnd) != window.pid
        || IsWindowVisible(hwnd) == 0
        || cloaked(hwnd)
    {
        return false;
    }
    if IsIconic(hwnd) != 0 {
        ShowWindowAsync(hwnd, SW_RESTORE);
    }
    let mut target = hwnd;
    if IsWindowEnabled(hwnd) == 0 {
        let modal = GetLastActivePopup(hwnd);
        if !modal.is_null() && IsWindowVisible(modal) != 0 && pid(modal) == window.pid {
            target = modal;
        }
    }
    SetForegroundWindow(target) != 0
}

// Stop at the first visible app on the primary monitor. A minimized
// app remains in the switcher but cannot cover the wallpaper. Don't ask
// for icons, read titles or open process handles on this fast path.
fn intersects(r: RECT, w: i32, h: i32) -> bool {
    r.right > r.left && r.bottom > r.top && r.left < w && r.top < h && r.right > 0 && r.bottom > 0
}
unsafe fn covers_wallpaper(hwnd: HWND, w: i32, h: i32) -> bool {
    if IsWindowVisible(hwnd) == 0
        || IsIconic(hwnd) != 0
        || pid(hwnd) == GetCurrentProcessId()
        || hwnd == GetShellWindow()
        || !eligible(
            GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32,
            !GetWindow(hwnd, GW_OWNER).is_null(),
        )
    {
        return false;
    }
    let mut bounds = RECT::default();
    GetWindowRect(hwnd, &mut bounds) != 0
        && intersects(bounds, w, h)
        && !shell(&class_name(hwnd))
        && !cloaked(hwnd)
        && (GetWindowTextLengthW(hwnd) > 0 || hwnd == GetForegroundWindow())
}
struct Coverage {
    w: i32,
    h: i32,
    clear: bool,
}
unsafe extern "system" fn check_coverage(hwnd: HWND, data: isize) -> i32 {
    let state = &mut *(data as *mut Coverage);
    if covers_wallpaper(hwnd, state.w, state.h) {
        state.clear = false;
        return 0;
    }
    1
}
pub unsafe fn desktop_clear() -> bool {
    let mut state = Coverage {
        w: GetSystemMetrics(SM_CXSCREEN),
        h: GetSystemMetrics(SM_CYSCREEN),
        clear: true,
    };
    EnumWindows(Some(check_coverage), &mut state as *mut Coverage as isize);
    state.clear
}

fn covers_primary(r: RECT, width: i32, height: i32) -> bool {
    r.left <= 0 && r.top <= 0 && r.right >= width && r.bottom >= height
}

pub unsafe fn fullscreen() -> bool {
    let hwnd = GetForegroundWindow();
    if hwnd.is_null()
        || hwnd == GetDesktopWindow()
        || IsWindowVisible(hwnd) == 0
        || cloaked(hwnd)
        || pid(hwnd) == GetCurrentProcessId()
        || hwnd == GetShellWindow()
        || IsIconic(hwnd) != 0
        || shell(&class_name(hwnd))
    {
        return false;
    }
    // Client bounds in screen coordinates exclude invisible resize borders
    // and title bars of ordinary maximized windows.
    let mut info = WINDOWINFO {
        cbSize: size_of::<WINDOWINFO>() as u32,
        ..Default::default()
    };
    GetWindowInfo(hwnd, &mut info) != 0
        && covers_primary(
            info.rcClient,
            GetSystemMetrics(SM_CXSCREEN),
            GetSystemMetrics(SM_CYSCREEN),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{process::Command, thread::sleep};
    use windows_sys::{w, Win32::System::LibraryLoader::GetModuleHandleW};

    // Run in a second process because Tide deliberately excludes its own
    // windows. Only these synthetic windows are shown, minimized or closed.
    unsafe fn fixture() {
        let class = WNDCLASSW {
            hInstance: GetModuleHandleW(null()),
            lpszClassName: w!("Tide.Test.Apps"),
            lpfnWndProc: Some(DefWindowProcW),
            hIcon: LoadIconW(null_mut(), IDI_APPLICATION),
            ..Default::default()
        };
        assert_ne!(RegisterClassW(&class), 0);
        let create = |name, mode| {
            let hwnd = CreateWindowExW(
                WS_EX_APPWINDOW,
                class.lpszClassName,
                name,
                WS_OVERLAPPEDWINDOW,
                72,
                72,
                320,
                180,
                null_mut(),
                null_mut(),
                class.hInstance,
                null(),
            );
            assert!(!hwnd.is_null());
            ShowWindow(hwnd, mode);
            hwnd
        };
        let visible = create(w!("Visible"), SW_SHOWNOACTIVATE);
        let hidden = create(w!("Hidden"), SW_HIDE);
        let minimized = create(w!("Minimized"), SW_SHOWMINNOACTIVE);
        let deadline = Instant::now() + Duration::from_secs(12);
        let mut msg = MSG::default();
        while Instant::now() < deadline && (IsWindow(visible) != 0 || IsWindow(minimized) != 0) {
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&msg);
            }
            sleep(Duration::from_millis(4));
        }
        DestroyWindow(hidden);
        assert_eq!(IsWindow(visible) | IsWindow(minimized), 0);
    }

    #[test]
    fn snapshot_includes_minimized_windows() {
        const MODE: &str = "TIDE_TEST_WINDOW_FIXTURE";
        if std::env::var_os(MODE).is_some() {
            return unsafe { fixture() };
        }
        let module = module_path!().split_once("::").unwrap().1;
        let mut child = Command::new(std::env::current_exe().unwrap())
            .arg("--exact")
            .arg(format!("{module}::snapshot_includes_minimized_windows"))
            .env(MODE, "1")
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut ready = false;
        while Instant::now() < deadline {
            if let Some(status) = child.try_wait().unwrap() {
                assert!(ready && status.success(), "fixture failed or exited early");
                return;
            }
            sleep(Duration::from_millis(40));
            if ready {
                continue;
            }
            let mut windows = unsafe { collect() };
            windows.retain(|w| w.pid == child.id());
            if windows.len() == 2
                && windows[0].key == windows[1].key
                && windows.iter().any(|w| w.title == "Visible")
                && windows
                    .iter()
                    .any(|w| w.title == "Minimized" && unsafe { IsIconic(w.id as HWND) } != 0)
            {
                for window in &windows {
                    let covered = unsafe { covers_wallpaper(window.id as HWND, 1920, 1080) };
                    assert_eq!(
                        covered,
                        window.title == "Visible",
                        "minimized windows should not hide the lines"
                    );
                }
                ready = true;
                for window in windows {
                    unsafe {
                        let hwnd = window.id as HWND;
                        if pid(hwnd) == child.id() {
                            PostMessageW(hwnd, WM_CLOSE, 0, 0);
                        }
                    }
                }
            }
        }
        let _ = child.kill();
        let _ = child.wait();
        panic!("timed out checking synthetic test windows (ready = {ready})");
    }

    #[test]
    fn identity_preserves_distinct_paths() {
        let edge = identity(1, Some(r"C:\Apps\msedge.exe"));
        assert_eq!(edge.1, "Edge");
        assert_eq!(edge, identity(5, Some(r"c:\apps\MSEDGE.exe")));
        assert_ne!(edge, identity(1, Some(r"C:\Other\msedge.exe")));
        assert_ne!(identity(1, None), identity(2, None));
        assert_eq!(
            identity(3, Some(r"C:\Test\Tide.Sample.exe")).1,
            "Tide.Sample"
        );
    }
    #[test]
    fn skips_hidden_helpers_and_owned_popups() {
        assert!(eligible(0, false));
        assert!(eligible(WS_EX_APPWINDOW, true));
        assert!(!eligible(WS_EX_TOOLWINDOW, false));
        assert!(!eligible(WS_EX_NOACTIVATE, false));
        assert!(!eligible(0, true));
        assert!(shell("WorkerW"));
        assert!(!shell("CabinetWClass"));
        assert!(shell("#32769"));
    }
    #[test]
    fn app_must_intersect_the_primary_display() {
        for (x, y, w, h, want) in [
            (0, 0, 500, 300, true),
            (-499, 10, 500, 300, true),
            (-500, 10, 500, 300, false),
            (1920, 0, 300, 300, false),
            (0, 1080, 800, 300, false),
            (99, 99, 0, 0, false),
            (1919, 1079, 200, 300, true),
        ] {
            assert_eq!(
                intersects(
                    RECT {
                        left: x,
                        top: y,
                        right: x + w,
                        bottom: y + h
                    },
                    1920,
                    1080
                ),
                want
            );
        }
    }
    #[test]
    fn counts_only_primary_coverage() {
        for (left, top, right, bottom, full) in [
            (0, 0, 1920, 1080, true),
            (0, 24, 1920, 1080, false),
            (0, 0, 1920, 1040, false),
            (1920, 0, 3840, 1080, false),
            (-1920, 0, 0, 1080, false),
            (-1, -1, 1921, 1081, true),
        ] {
            assert_eq!(
                covers_primary(
                    RECT {
                        left,
                        top,
                        right,
                        bottom
                    },
                    1920,
                    1080
                ),
                full
            );
        }
    }
    #[test]
    fn stock_icon_has_premultiplied_pixels() {
        unsafe {
            let icon = LoadIconW(null_mut(), IDI_APPLICATION);
            for _ in 0..32 {
                let pix = render_icon(icon).unwrap();
                assert!(pix
                    .data()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|px| px.iter().all(|v| *v <= px[3])));
            }
            assert!(render_icon(null_mut()).is_none());
        }
    }
    #[test]
    fn refused_stale_window() {
        let w = Window {
            id: 0,
            pid: 0,
            key: String::new(),
            name: String::new(),
            title: String::new(),
            icon: None,
        };
        assert!(!unsafe { activate(&w) });
    }
}
