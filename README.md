# Tide 0.1.0 for Windows 11 on Arm

Tide is a portable Rust desktop companion inspired by the Yadokari clip. It draws a top bar, magnifying dock, Control Center and search box on the primary monitor. Explorer stays running. Tide does not patch other applications, change their title bars, install a service or add a startup entry.

![Tide desktop preview rendered by the Rust UI](docs/desktop.jpg)

[Windows ARM64 builds and test results](https://github.com/N3moStudio/Tide/actions/workflows/arm64.yml) · Choose a successful run and download **Tide-Windows-ARM64** under Artifacts. GitHub requires sign-in for artifact downloads.

## Start

1. Extract the ARM64 zip and open Tide.exe as a regular user. This preview is unsigned. Windows may show a publisher warning. The source is included in the separate source archive for review and rebuilding.
2. Click **Tide** at the upper left. For the closest match, select **Apply Tide wallpaper** and then **Auto-hide Windows taskbar**. Each is optional. Both Windows settings persist when you quit. For a plain desktop you can also hide icons through the Windows desktop View menu.
3. Click the sliders beside the clock for Control Center. Click **Search** or press **Ctrl+Alt+Space** if available. Press Escape to close a panel. Right-click the dock or top bar for the Tide menu.
4. To revert, choose **Restore previous wallpaper**, toggle auto-hide back to your previous preference, and select **Quit Tide**. To uninstall, delete the extracted folder. If the UI stops responding, end Tide in Task Manager. You can change wallpaper and taskbar behavior directly through Windows Personalization.

## How the controls work

- The dock offers ten fixed shortcuts. It can activate recognized running windows, including supported browsers. Indicators are best effort and a running app may open a new window. Mail invokes the default compose action. Trash opens Recycle Bin. **Hide dock** leaves the menu bar available.
- Search indexes local Start Menu shortcuts and built-in system actions on demand. Use the arrow keys and Enter, or click a result. It does not search private file contents or run typed commands.
- Volume, mute, media keys and supported laptop brightness use Windows APIs. Drag a slider and release to apply. Brightness requires a compatible internal display. A disabled brightness control opens Display settings. Track metadata refreshes on open and after playback actions. Other tiles open the relevant Windows setting or tool, including Bluetooth, Wi-Fi, Night Light, advanced display and screen snipping.
- The wallpaper command requires one accessible static local JPG, PNG or BMP across all displays. It skips slideshows, mixed backgrounds and unsupported paths. It saves the prior file path at %LOCALAPPDATA%\Tide\previous-wallpaper.txt. Keep the old image available. If the wallpaper changes outside Tide, use the saved path to restore it manually.

## Appearance and resources

The glass shader math runs in Rust on small cached tiles. It bends and blurs Tide's own procedural wallpaper and leaves a translucent layer for live windows. It does not capture the desktop or refract the contents of other windows. The visual preview uses the same renderer with sample values. Fonts and wallpaper fit can vary on Windows.

The main thread blocks between events. Only the clock timer is scheduled continuously, once a minute. Hover, drag and fade timers run during interaction. Icons are cached, the glass cache has a 6 MiB limit and sensor queries run on demand. No browser runtime is used. Windows composites the layered windows.

For a local reading, select **Measure CPU and memory (10 s)** and leave the pointer off the dock. Compare against a second run while moving across the icons. The result reports CPU time as a fraction of one logical core, working set and private commit. Windows compositor cost is separate. No idle CPU, memory or battery target has been verified on Snapdragon hardware.

## Build and verify

On Windows with Rust and Visual Studio C++ ARM64 build tools, install the Windows SDK and run these commands from a developer terminal.

    rustup target add aarch64-pc-windows-msvc
    cargo test --release --locked --target aarch64-pc-windows-msvc
    cargo build --release --locked --target aarch64-pc-windows-msvc

The Windows tests require a Windows host capable of running ARM64. The Actions workflow uses a Windows Arm runner. The executable is under target/aarch64-pc-windows-msvc/release. With rc.exe absent the MSVC build omits the icon.

The portable cross-build uses Rust 1.91.1 and LLVM-MinGW UCRT 20261215 on Linux. Put LLVM-MinGW's bin directory on PATH and run the following commands.

    rustup target add aarch64-pc-windows-gnullvm
    cargo build --locked --release --target aarch64-pc-windows-gnullvm
    cargo test --locked --release --target aarch64-pc-windows-gnullvm --no-run

On Linux, cargo test --locked --release runs the portable tests. cargo run --release renders Tide-preview.png using DejaVu Sans. Append -- --search for the search preview or -- --wallpaper to generate a separate 2560 by 1600 BMP.

On Windows check panel dismissal, speaker selection, media transport, brightness, taskbar changes, previous wallpaper recovery, a full-screen app, sleep and resume, and 125–200% display scaling. The workflow checks startup and shutdown on a Windows Arm VM. Physical laptop controls still need a hardware test. Third-party notices are in THIRD-PARTY.txt.
