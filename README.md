# qDock

qDock replaces the Windows 11 taskbar with a glass dock and a top bar. The dock shows pinned and running apps. It slides out of the way when a window overlaps it and reappears when you move the pointer to the bottom edge of the screen.

The top bar holds the clock, system tray, and Control Center. It stays flush with the top edge of the primary screen and is always 28 logical pixels high (28 physical pixels at 100% scaling). The glass stays clear until a visible application window touches the lower edge of the bar. It then darkens slightly and softens the background. Full-screen apps still hide the bar.

**0.1.0-alpha** · Windows 11 x64 · Russian UI

## Build and run

Install stable Rust for Windows x64. For the MSVC toolchain, install Visual Studio Build Tools with **Desktop development with C++** and the Windows SDK for the linker and system libraries.

Run these commands in PowerShell from the project root.

```powershell
cargo test --locked
cargo build --release --locked
.\target\release\qDock.exe
```

Keep `qDock.exe` and `qDockGuard.exe` in the same folder. Build both before running qDock.

- `qDock.exe --test` initializes graphics and renders one hidden frame without starting the guard.
- `qDock.exe --preview` displays the UI without taking over the taskbar or reserving screen space. The controls still act on Windows and save settings.

Existing dock and tray pins are read from `%LOCALAPPDATA%\qDock-pins.txt` and `%LOCALAPPDATA%\qDock-tray.txt`.

If a local profile or pin list is invalid, qDock moves the original to a numbered backup such as `qDock-settings.txt.0.bak`, shows its location and uses defaults for that file. A read or backup failure stops startup to protect the original. The hidden `--test` run does not move files. Critical errors and recovery notices are logged locally in `%LOCALAPPDATA%\qDock.log` with a Unix timestamp and process ID.

## App launcher

Tap **Win** or click the four-square button on the dock. The glass menu opens from the button and centers above the dock. The first regular launch copies your dock pins into a separate list in `%LOCALAPPDATA%\qDock-launcher.txt`. Only pinned apps appear initially.

- Type to search Windows AppsFolder, including Store applications. Search accepts initials and tries the other English or Russian keyboard layout. Backspace clears one character.
- Press **Tab** to switch between pins and all apps. Right-clicking the dock's launcher button opens all apps directly. Each alphabetical group starts on a new row. Names beginning with numbers or symbols appear under **#**.
- Scroll continuously through up to six visible rows of six apps. A wheel notch moves one row, and smaller touchpad movements can stop between rows. Page Up and Page Down move by one viewport. Use the arrow keys and **Enter**, or click an app. Press **Esc**, tap **Win** again or click outside to close.
- Right-click an app to pin or unpin it in the menu or pin it to the dock.
- Under **Настройки qDock → Приложения**, choose the glass material, menu scale, initial list, search field visibility, Win shortcut and dock button. Preview mode leaves Win with Windows.

## Verification

Windows CI checks formatting, Clippy, tests and both release binaries on pushes and pull requests. The separate `resize_stress` test uses Direct3D WARP and process-wide counters, so run it alone.

```powershell
cargo test --locked --bin qDock resize_stress -- --ignored --nocapture
```

Run the following checks separately on an interactive Windows desktop after building both release binaries and closing qDock.

- `.\tests\measure.ps1 -Seconds 120` runs preview mode, samples CPU time, memory, handles, GDI and USER objects and reports GPU counters when available. Leave the pointer still for an idle comparison. CPU usage is relative to one core. GPU time is summed across engines.
- `.\tests\recovery.ps1` temporarily hides the Windows taskbar and changes the primary work area. Windows may move. It tests normal shutdown, forced termination of each test process and recovery of three corrupt files in a temporary profile. It leaves the test logs and backups in `%TEMP%\qdock-recovery-*`.

Before a prerelease, also check Explorer restart, sleep and resume, switching the primary monitor, disconnecting a display and changing scale from 100% to 200% on real hardware. Verify that tray buttons work, the bar stays on the primary display and exiting restores the taskbar and work area.

## Appearance

Right-click the dock and select **Настройки qDock…**. Open the calendar, tray or Control Center and leave it open while adjusting the sliders. Changes appear immediately.

- Choose **Clear** or **Regular** separately for the dock, top bar, tray, Control Center and calendar. Editing a material affects every surface using it. Each material has its own blur, refraction, edge thickness, highlights, saturation, shadow and tint.
- Adjust sizes, colors and behavior on each element's page. The dock and popups scale from 85% to 125%, subject to screen space. The top bar stays 28 logical pixels high. Its clock and icon sizes can change independently.
- **Линза** adjusts the hover lens shared by the calendar and tray. Each can turn it off independently. **Общие** controls animation speed, panel opening and highlights.
- Use Page Up and Page Down to switch pages. Tab moves between controls. Left and Right change values. Hold Shift for single steps.

**Экспорт…** writes the current preview to a portable `.qdock` file. **Импорт…** previews a validated profile or an earlier qDock settings text file. Neither includes pinned apps or tray pins.

**Сбросить раздел** restores the current page. **Сбросить всё** restores all defaults. **Сохранить** saves the preview to `%LOCALAPPDATA%\qDock-settings.txt`. **Отмена**, Esc or closing the window discards the preview.

## Controls

| Action | How to do it |
| --- | --- |
| Add an app | Drag a shortcut onto the dock or right-click the dock and select **Добавить приложение…** (Add app) |
| Launch or switch to an app | Click its dock icon |
| Reveal the dock | Move the pointer to the bottom edge of the screen |
| Browse the calendar | Click the clock. Use the arrows or scroll to change months, click a date to select it, or click **Сегодня** (Today) to return to today. |
| Adjust volume, brightness or microphone | Open Control Center on the right. Click or drag a slider, or click or drag the microphone switch. |
| Pin or unpin a tray icon | Hold Shift and click the icon |
| Refresh tray icons | Right-click the tray arrow and select **Обновить значки** (Refresh icons) |
| Restore the Windows taskbar | Right-click the dock and select **Выйти из qDock** (Quit qDock) |

## How to exit safely

qDock temporarily hides the Windows taskbar and adjusts the work area on the primary monitor. A separate process, `qDockGuard.exe`, restores both when qDock exits. If the guard stops unexpectedly, qDock attempts recovery and exits.

If qDock stops responding, end `qDock.exe` in Task Manager. **Leave `qDockGuard.exe` running** so it can restore the desktop and exit on its own.

## Alpha limitations

- Launcher discovery depends on the applications exposed by Windows AppsFolder. A newly installed app may require reopening the menu after 30 seconds.
- Tray icon availability depends on the version of Windows Explorer and the images in the Windows icon cache.

## Source layout

qDock uses Rust, Win32, Direct3D 11, Direct2D, and DirectWrite through the `windows` crate.

| Files | Contents |
| --- | --- |
| `src/main.rs`, `src/lib.rs` | Window events, animation, settings and shared desktop state |
| `src/guard.rs` | Taskbar visibility, work area and recovery |
| `src/settings.rs`, `src/settings/schema.rs` | Appearance editor, live preview, setting bounds and portable profiles |
| `src/dock.rs` | Dock layout, app shortcuts and window switching |
| `src/bar.rs`, `src/tray.rs` | Top bar, system tray and Control Center |
| `src/calendar.rs` | Calendar layout, date selection and month navigation |
| `src/hardware.rs` | Audio, display brightness, network and radio controls |
| `src/graphics.rs`, `shaders/material.hlsl` | Rendering and glass effects |

## License

qDock is licensed under the [GNU General Public License, version 3.0 only](LICENSE) (`GPL-3.0-only`).
