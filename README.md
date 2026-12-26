<p align="center"><img src="docs/images/banner.webp" width="100%" alt="The bar over three wallpapers: its glass takes their colours while the pill shows music, a message and the volume"></p>
<h1 align="center">Smooth — Windows 10 &amp; 11 (Hardened Edition)</h1>
<p align="center">A lightweight native Rust shell replacement for Windows 10 and Windows 11: a floating bar of glass islands and one pill that expands into whatever you need.</p>

![Dark theme: quick settings, home panel and Start above the bar](docs/images/dark.jpg)

This repository is a **Windows 10–compatible, security-hardened** edition of [Smooth](https://github.com/fursonek/smooth) 0.4.1 (GPL-3.0). It replaces the taskbar, Start menu, Alt+Tab switcher, and quick settings with a single native Rust executable rendered directly by the Windows compositor—no browser engine, no background service, no account, and no telemetry.

> **Upstream credit:** Original Smooth architecture, design, artwork (`docs/images/`, `film/`), and core crates are by the upstream Smooth project ([fursonek/smooth](https://github.com/fursonek/smooth)), licensed under GPL-3.0 (with `motion`, `shapes`, and `compose` dual-licensed under MIT / Apache-2.0).

> **Test safely first:** `smooth.exe --try` runs beside the normal Windows taskbar without hiding it or taking over any keys.

## What this edition changes

### Windows 10 compatibility
- **Automatic font fallback (`crates/compose/src/painter.rs`):** falls back cleanly from `Segoe Fluent Icons` to `Segoe MDL2 Assets`, and from `Segoe UI Variable Text/Display` to `Segoe UI`.
- **Missing glyph fallbacks (`crates/compose/src/painter.rs`):** checks glyph availability via `IDWriteFont::HasCharacter`, mapping `MEMORY` (`U+EEA0`) to `U+E964` and drawing `HIDE` (`U+ED1A`) as a crisp Direct2D vector eye-off icon.
- **Backdrop glass fallback (`crates/platform/src/util.rs`, `crates/shell/src/win.rs`, `crates/shell/src/overlay.rs`, `crates/shell/src/app.rs`):** detects OS build via `RtlGetVersion`. On Windows 10 (`build < 22000`), skips `DWMWA_USE_HOSTBACKDROPBRUSH` and falls back from `Glass::Live` to blurred wallpaper (`Glass::Wallpaper`, solid while loading) so panels never render opaque black.
- **Older Windows 10 Direct2D fallback (`crates/compose/src/play.rs`):** falls back gracefully if `CreateRadialGradientBrush` is unavailable.
- **UI & localization (`crates/shell/src/views/settings.rs`, `crates/shell/src/install.rs`, `crates/core/src/i18n.rs`):** explains the backdrop fallback on Windows 10, generalizes shortcut/package descriptions to Windows 10 & 11, and ships 8 complete languages with native names.

### Smooth, calm motion & premium palettes
- **Non-jumpy transitions:** defaults to `MotionStyle::Calm` (zero overshoot), refines `Springy` springs and pop/press scales, and replaces the jarring page zoom inside *Settings* and *Quick settings* with a pure, gentle cross-fade.
- **14 glass palettes & gradients:** `Automatic`, **First Light**, **Ultra Silk**, **Rayot**, **Soft Space**, **North Glow**, **Flashover**, **Pearl**, **Cold Front**, **Hot Oil**, **Underglow**, **Deep Black**, **Black OLED**, and **Custom** (two editable `#rrggbb` hex stops with clickable circular swatches, an interactive 2D HSV colour spectrum picker, rainbow hue slider, preset chips, and live diagonal preview).
- **Optional air-gapped build (`--features offline`):** completely excludes `WINHTTP.dll`, update checks, and all outbound HTTP code at compile time.

### Usability & localization
- **Alt+Tab close button:** restored a large, easy-to-click `×` button (`28×28` rounded glass target) in the top-right header of every window tile so windows can be closed directly while holding `Alt` (keeping the switcher open and removing the tile immediately).
- **Media pill hover mini-player:** hovering the active media pill expands a compact mini-player with a draggable seek timeline, source switcher, and `⏮` / `⏯` / `⏭` controls (automatically switching to `-10s` / `+10s` seek buttons for browser videos such as X or YouTube that lack prev/next tracks).
- **Taskbar hover media controls:** hovering any app with an active media session (e.g. Spotify or a browser video, even when it is a background player) displays a frosted `⏮` / `⏯` / `⏭` bar right underneath its window thumbnails (with `-10s` / `+10s` fallback for seekable videos).
- **Multi-session media switcher:** when multiple apps offer media playback (e.g. Spotify and a browser video), the home panel displays a compact app-name pill opening a dropdown showing every active session with its track title, playing indicator, and active checkmark.
- **Full-row hover alignment fix:** fixed the 16 px inset hover highlight offset on toggle rows in *Settings* and *Welcome* so highlights align flush with each card.
- **8 native languages + dropdown selector:** replaced the segmented language toggle with a clean dropdown listing native names — `Automatic`, `English`, `Français`, `Español`, `Deutsch`, `Português`, `Türkçe`, `Italiano`, and `Polski` — with automatic Windows UI language detection, localized dates/plurals/decimals, and verified translations across every string.

### Security & privacy hardening
- **Hardened GitHub updater (no `gh` CLI):** update checks remain compatible with upstream `fursonek/smooth` releases (toggleable in *Settings → About*, SHA-256 and size verified) over hardened HTTPS only, with the external `gh` CLI subprocess removed. Compiling with `--features offline` disables updates and excludes WinHTTP completely.
- **2FA / OTP codes stay in memory only:** never persisted in `stash.json`, and copied with clipboard monitor/history/cloud-sync exclusion flags.
- **Allowlisted opening & subprocess hardening:** blocks UNC paths (`\\server\...`), `file:`, `ms-msdt:`, `search-ms:`, `javascript:`, and control characters; resolves `explorer.exe`, `taskmgr.exe`, `cmd.exe`, and `powershell.exe` through `%SystemRoot%`; rejects shell metacharacters in `uninstall()`; restricts `git_bash()` to local absolute paths.
- **Data minimization & secret hygiene:** `claude.json` stores only `rate_limits`; Wi-Fi XML escapes `'` and strips control characters; Wi-Fi password buffers are wiped with `zero_string()`; removed calendars prune cached `.ics` files; stash cleanup and image reads reject `..` traversal and UNC paths; failed atomic writes delete `.tmp` files.
- **Hardened HTTPS client (`crates/platform/src/web.rs`):** TLS 1.2/1.3 enforced, cookies and automatic redirects disabled (fail-closed), manual redirect loop (max 5) refusing HTTP downgrade, rejects URL userinfo credentials, blocks SSRF for local/private/link-local/CGNAT (`100.64.0.0/10`) IPv4 & IPv6 targets, strict `WinHttpCrackUrl` bounds validation, neutral `User-Agent`, and size-limit errors.
- **Win32 safety guards:** honors `CanUploadToCloudClipboard == 0`, caps clipboard blobs/bitmaps with checked arithmetic, frees `GlobalAlloc` buffers on error, validates `l.0 != 0` and `cbData <= 65536`, rejects UNC `IconUri`, matches `%SystemRoot%\explorer.exe` strictly, validates GitHub profile links, and restricts `Color::parse` to strict ASCII hex digits.

See [SECURITY.md](SECURITY.md) for full details and reporting instructions.

## Features

**The bar** hosts draggable islands: apps, date and weather, memory, CPU, disks, network, AI plan limits, GitHub activity, screen time, and wallpaper. Windows show live draggable previews, demanding apps turn amber, and the bar works across monitors at the top or bottom edge with smart auto-hide.

**The pill** shows what matters right now: media playback with live waveform, timers, upcoming events, notifications, volume changes, microphone/camera indicators, and ephemeral one-time login codes. Click it to open the home panel (player, stash, to-do list, notifications, calendar).

**Clipboard (`Win+V`)** displays text, links, colours, files, and image thumbnails with search, pinning, and drag-out. Screenshots fly briefly into the pill for immediate dragging or annotation.

![The clipboard list and a screenshot in the pill](docs/images/clipboard.jpg)

**Start and search (`Win`)** covers apps, Steam games, settings, local files, quick calculations, shortcuts (`timer 10`, `yt lo-fi`, `gh rust`), and web search.

**Alt+Tab** displays live window thumbnails with type-to-filter, number jumps, and `Delete` to close.

**Quick settings (`Win+A`)** provide Wi-Fi, Bluetooth, audio outputs, per-app volume, brightness (including DDC/CI external monitors), power modes, colour picker, night light shortcut, and system tray icons (`Win+B`).

![Light theme: weather, home panel and Start](docs/images/light.jpg)

| Shortcut | Action |
| --- | --- |
| `Win` | Start and search |
| `Win+1`…`9` | Launch or switch pinned bar app (`Shift` for a new window) |
| `Win+A` | Quick settings |
| `Win+B` | Focus notification-area icons (`Shift+F10` / Menu key for context menu) |
| `Win+V` | Clipboard history (`Ctrl+Enter` copy only, `Ctrl+P` pin, `Ctrl+Tab` filter) |
| `Alt+Tab` | Live window switcher |
| Middle-click app | New window |
| Drag preview | Move window across positions or monitors (`Esc` cancels) |

## Your taskbar always comes back

- Taskbar state is saved **before** hiding it.
- A tiny watchdog process monitors the main process and restores the taskbar if Smooth exits, crashes, or is force-killed.
- No system files are modified, no code is injected into other processes, and no administrator rights are required.
- Emergency recovery: `smooth.exe --restore`.

## Usage

```powershell
smooth.exe --try        # Run beside the Windows taskbar, no keys taken
smooth.exe              # Full mode
smooth.exe --install    # Install under %LOCALAPPDATA%\Programs\Smooth with shortcut
smooth.exe --quit       # Quit cleanly
smooth.exe --uninstall  # Remove installation, startup entry, and optionally data
smooth.exe --restore    # Force-restore the Windows taskbar
```

Local data and configuration live in `%LOCALAPPDATA%\Smooth\` (`config.toml`).

## Building from source

Requires [Rust](https://rustup.rs) (1.90+) and Visual Studio C++ Build Tools on Windows:

```powershell
cargo fmt --all --check
$env:RUSTFLAGS = "-Dwarnings"
cargo clippy --workspace --all-targets --locked
cargo test --workspace --locked
cargo build --release --locked -p smooth-shell
# Or build 100% air-gapped (excludes WinHTTP completely):
cargo build --release --locked -p smooth-shell --features offline
```

The release executable is written to `target\release\smooth.exe`.

For quick iterative development:

```powershell
cargo build -p smooth-shell --profile fast
target\fast\smooth.exe --try
```

## Privacy

There is no account and no telemetry. By default (matching upstream), Smooth checks GitHub releases over hardened HTTPS a few times a day (toggleable under *Settings → About*). No external `gh` CLI subprocess is ever invoked. All other network connections occur only when you explicitly configure an optional feature, and compiling with `--features offline` removes `WINHTTP.dll` completely:

| Feature | Destination |
| --- | --- |
| New versions | [GitHub Releases](https://github.com/fursonek/smooth/releases) (toggleable under *Settings → About*; disabled in `--features offline`) |
| Weather | [Open-Meteo](https://open-meteo.com) (only after you choose a town) |
| GitHub activity | Public contributions page (only after you enter a username) |
| Calendars | The `.ics` `https://` URLs you add |
| AI plan limits | Local tool files (T3 Code, Codex, Claude Code statusline) or `https://` URLs you add |

## Limits from anywhere

*Settings → AI limits → Something else* accepts a local JSON file path (non-UNC) or an `https://` URL:

```json
{
  "name": "Budget",
  "windows": [{ "label": "Tokens", "used": 40, "of": 200, "resets_at": "2027-02-01", "minutes": 43200 }]
}
```

## Known limits

- Virtual desktops and `Win+Tab` remain with Windows.
- Night light and casting tiles open their Windows Settings pages.
- Elevated (administrator) foreground windows block standard-privilege keyboard hooks.
- On Windows 10, `Glass::Live` automatically uses the blurred wallpaper backdrop (`HostBackdropBrush` is Windows 11–only for Win32).
- Locally compiled binaries are unsigned; release workflows publish `SHA256SUMS.txt`.
- Untested hardware/modes: touch screens, IMEs, exclusive fullscreen games, ARM64.

## Repository layout

| Path | Purpose |
| --- | --- |
| [`crates/motion`](crates/motion) | Interruptible springs (MIT / Apache-2.0) |
| [`crates/shapes`](crates/shapes) | Colours, wallpaper palettes, geometry (MIT / Apache-2.0) |
| [`crates/compose`](crates/compose) | Direct2D/DirectComposition rendering & font fallbacks (MIT / Apache-2.0) |
| [`crates/core`](crates/core) | Platform-independent logic & tests (GPL-3.0) |
| [`crates/platform`](crates/platform) | Win32/WinRT integration & hardened HTTPS/clipboard/process helpers (GPL-3.0) |
| [`crates/shell`](crates/shell) | Application shell & views (GPL-3.0) |
| [`docs/DESIGN.md`](docs/DESIGN.md) | Architecture and design rules |
| [`SECURITY.md`](SECURITY.md) | Security policy & hardening summary |
| [`CONTRIBUTING.md`](CONTRIBUTING.md) | Build, checks, and contribution rules |

## Licence

Licensed under the [GNU GPL v3.0](LICENSE). The `motion`, `shapes`, and `compose` crates are additionally available under MIT or Apache-2.0. Weather data by [Open-Meteo](https://open-meteo.com) (CC BY 4.0).

Smooth is an independent project, not affiliated with or endorsed by Microsoft. Windows is a trademark of Microsoft.
