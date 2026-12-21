# Tide 0.2.0 · Windows 11 ARM64

Tide is a portable desktop companion written in Rust. Two glass corners and two short white lines sit on the primary display. The bottom line opens running apps. The left line opens individual windows. Tide leaves Explorer, Start, Alt+Tab and other apps' title bars in place.

![Rust preview of the sunset desktop and app bar with sample windows](docs/desktop.jpg)

## Try it

1. Quit an older Tide if it's running. Extract the entire ZIP and open **Tide.exe** as a regular user. This preview is unsigned. Windows may show a publisher warning.
2. For the sunset, choose **Tide → Apply Tide wallpaper** and confirm. If you already applied the old blue wallpaper, choose **Restore previous wallpaper** first. Wallpaper changes are optional and persist after exit.
3. For a cleaner desktop, choose **Tide → Auto-hide Windows taskbar** if it isn't already checked. Hover near the center of the white line above the very bottom of the screen. Moving all the way to the Windows edge can still reveal the Microsoft taskbar.
4. Choose **Tide → Quit Tide** to exit. Tide releases the top work area and attempts to restore the previous taskbar auto-hide choice. No startup entry, service or administrator access is required. To remove Tide, restore your wallpaper while the app is running, quit and delete the extracted folder.

If a forced exit leaves the taskbar hidden, use **Windows Settings → Personalization → Taskbar → Taskbar behaviors**. The optional wallpaper feature requires a single accessible local JPG, PNG or BMP for all displays. It saves its original path in `%LOCALAPPDATA%\Tide\previous-wallpaper.txt`. Keep the original image in place. If another app changes the wallpaper in the meantime, use that path to restore it manually.

## When the white lines appear

Both lines appear on an unobstructed desktop by default. Minimized windows, background processes and apps entirely on another monitor do not hide them. With a regular app visible on the primary display, both lines disappear and the small hover areas still work. In fullscreen the areas and both corners hide too.

In the upper-left **Tide** menu, uncheck **Show left line on desktop** or **Show bottom line on desktop** independently to hide either hint even on the wallpaper. These choices and **Live window previews** are saved in `%LOCALAPPDATA%\Tide\appearance.v1`. Quitting Tide closes the companion only. It leaves other apps running.

## Controls

- **Bottom line** — hover for 80 ms or click. Click a single-window app to focus or restore it. An app with a count shows its windows in the same bar. Pick a title or use the back arrow to return to apps. Use the arrows on long lists.
- **Left line** — choose a window directly from the list. It uses Windows Desktop Window Manager thumbnails when available. An icon or initials are the fallback. Disable **Live window previews** in the Tide menu if desired. Window titles come from Windows, including minimized windows. Hidden system windows, other virtual desktops marked as cloaked and most helper windows are filtered out. Browser tabs stay inside the browser.
- **Tide** — desktop line visibility, wallpaper, taskbar, live previews, CPU and memory measurement, about and quit. Right-clicking a Tide surface also opens this menu.
- **Magnifying glass** or **Ctrl+Alt+Space** when available — find Start menu shortcuts and built-in actions. Type, use the arrow keys and press Enter. Tide doesn't execute typed commands or index private documents.
- **Clock** — volume, mute, brightness on compatible internal screens, audio output, media transport and settings shortcuts. Release sliders to apply changes. Device and media state refresh on open. Connectivity, Focus, Night light and audio output open Windows settings. Unsupported brightness opens Display settings.
- **Dismiss** — move off the app or window panel for about a third of a second. Press Escape in focused search or controls, click outside, or click their button again. Fullscreen notifications hide the corners and edges. Windows handles other apps' restore and activation animations.

## Resource use

The main thread sleeps in the Windows message loop between events. The clock wakes once a minute. No continuous mouse polling, browser engine or desktop recording. Window enumeration runs on reveal. Switcher icons and thumbnail registrations are released on dismissal. The glass effect uses small cached samples of Tide's sunset, with a 6 MiB tile budget. It is translucent over other content. Windows composites the surfaces. Motion uses cached bitmaps and stops at rest. Reduced motion and battery saver skip the transitions.

Use **Tide → Measure CPU and memory (10 s)** to check performance on your machine. Leave the mouse off the handles during the sample. CPU is expressed as a fraction of one logical core. Working set and private commit are distinct Windows counters. Compositor and other process costs are separate.

## Build and verify

See [Windows ARM64 builds and test results](https://github.com/N3moStudio/Tide/actions/workflows/arm64.yml). Download **Tide-Windows-ARM64** from a successful run when signed in. Verify the executable in the extracted folder with `Get-FileHash .\Tide.exe` against the included SHA256SUMS.txt.

On Windows with the Windows SDK, Rust and Visual Studio C++ ARM64 build tools, use a developer terminal.

    rustup target add aarch64-pc-windows-msvc
    cargo fmt --check
    cargo clippy --all-targets --locked --release --target aarch64-pc-windows-msvc
    cargo test --locked --release --target aarch64-pc-windows-msvc
    cargo build --locked --release --target aarch64-pc-windows-msvc

Use a Windows Arm host to run the Windows tests. The executable is under target/aarch64-pc-windows-msvc/release. With rc.exe absent, the MSVC build omits the icon. Actions checks packaging, startup, idle process counters, repeated opening and closing, and shutdown on a Windows Arm VM. Physical display controls, media devices, exclusive fullscreen games, sleep and multi-monitor configurations still need laptop testing.

On Linux, `cargo test --locked --release` runs the portable tests. `cargo run --release` renders Tide-preview.png using the Rust drawing code and sample data. Append `-- --clean`, `-- --windows`, `-- --group`, `-- --controls` or `-- --search` for other views. The sample icons, windows, fonts and battery values are illustrative. Third-party notices are in THIRD-PARTY.txt.
