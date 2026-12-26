# Changes

What is under a version here becomes the text of its GitHub release.

## 0.4.1

### Windows 10 compatibility

- Added automatic icon and text font fallback (`Segoe Fluent Icons` → `Segoe MDL2 Assets`, `Segoe UI Variable Text/Display` → `Segoe UI`).
- Added glyph checks via `IDWriteFont::HasCharacter` with fallbacks for `MEMORY` (`U+EEA0` → `U+E964`) and a Direct2D vector eye-off icon for `HIDE` (`U+ED1A`).
- Detected OS build with `RtlGetVersion` to skip `DWMWA_USE_HOSTBACKDROPBRUSH` on Windows 10 (`build < 22000`) and automatically fall back from `Glass::Live` to blurred wallpaper (`Glass::Wallpaper`).
- Added a safe tint fallback if `CreateRadialGradientBrush` is unavailable on older Windows 10 builds.
- Generalized package and shortcut descriptions to Windows 10 & 11 and added Polish translations for all new UI strings.

### Motion & custom palettes

- Defaulted motion style to `Calm` (zero overshoot), softened `Springy` springs and press/pop scales, and replaced *Settings* / *Quick settings* tab zoom jumps with a pure cross-fade.
- Added 14 diagonal gradient glass palettes: `Automatic`, **First Light**, **Ultra Silk**, **Rayot**, **Soft Space**, **North Glow**, **Flashover**, **Pearl**, **Cold Front**, **Hot Oil**, **Underglow**, **Deep Black**, **Black OLED**, and **Custom** (with clickable colour swatches and an interactive 2D HSV spectrum popover, rainbow hue slider, and quick preset chips).

### Usability, switcher & localization

- Restored a large `28×28` `×` close button on every `Alt+Tab` window tile so windows can be closed directly while holding `Alt` without dismissing the switcher.
- Added a compact hover mini-player (`What::Media`) when hovering the media pill with a draggable seek bar, source switcher, and `⏮` / `⏯` / `⏭` controls (automatically showing `-10s` / `+10s` seek buttons for videos without prev/next tracks).
- Added inline `⏮` / `⏯` / `⏭` media controls underneath taskbar hover previews for any app with an active or background media session (Spotify, browsers, players, with `-10s` / `+10s` fallback for seekable videos).
- Added a multi-session media switcher pill and dropdown menu in the home panel to switch directly between active players (e.g. Spotify and browser video).
- Fixed the 16 px inset hover highlight offset on toggle rows in *Settings* and *Welcome*.
- Replaced the language segmented control with a dropdown menu using native names and added full translations, date formatting, decimal rules, and pluralization for `English`, `Français`, `Español`, `Deutsch`, `Português`, `Türkçe`, `Italiano`, and `Polski` with Windows UI language auto-detection.

### Security & privacy hardening

- Added optional compile-time `--features offline` mode that excludes WinHTTP entirely and disables all network feeds.
- Kept upstream GitHub update checks compatible (toggleable in *Settings → About*, size and SHA-256 verified over hardened HTTPS) while removing the external `gh` CLI subprocess call.
- Stopped persisting 2FA / OTP codes in `stash.json` and applied clipboard history/cloud/monitor exclusion flags when copying codes.
- Hardened `util::open()`, `util::reveal()`, `install::uninstall()`, `git_bash()`, and `claude_line()` with allowlists, `%SystemRoot%` resolution, and metacharacter checks.
- Minimized `claude.json` to store only `rate_limits`, pruned orphaned `.ics` cache files, zeroed Wi-Fi password buffers, cleaned up failed `.tmp` writes, and blocked `..` / UNC paths.
- Hardened HTTPS fetching (`web.rs`) with TLS 1.2/1.3, disabled cookies and automatic redirects (fail-closed), URL credential rejection, manual HTTPS-only redirect validation, SSRF filtering (including CGNAT `100.64.0.0/10`), strict URL pointer bounds checks, neutral `User-Agent`, and size-limit enforcement.
- Hardened clipboard, parsing, and Win32 message checks (`CanUploadToCloudClipboard == 0`, size/pixel caps, checked arithmetic, `GlobalFree` on error, `l.0 != 0` / `cbData <= 65536`, strict `explorer.exe`, `IconUri`, GitHub profile URL, and ASCII hex validation).

### Upstream 0.4.1 fixes (from [fursonek/smooth](https://github.com/fursonek/smooth))

- Maximized windows end where the bar begins instead of being covered by its edge.
- Pinned programs such as Steam and Proton VPN keep their icons and launch properly.
- Background tray icons stay visible instead of disappearing after a moment.
- Windows of elevated programs restore when clicked on the bar.
- Pins keep their Windows taskbar order even when already open.
- Avoided startup crashes on certain Windows builds with existing notifications.
- Prevented hangs waiting on an unresponsive Windows taskbar.
- Fixed monthly recurring calendar events (`second Tuesday`, `last working day`, etc.).
- Added `Win+B` keyboard navigation for notification-area icons.

## 0.4.0

### New

- `Win+V` opens clipboard history with search, pinning, and image previews.
- Screenshots fly into the pill for quick dragging or annotation.
- Everything in the stash can be dragged into other programs.

### Better

- The bar stays hidden over fullscreen games or videos.

## 0.3.1

### Better

- Newly launched apps receive keyboard focus immediately.

## 0.3.0

### New

- App context menus in Start/search open file locations and offer uninstall confirmation.
- App context menus on the bar open file locations.

### Better

- Frosted menus over panels improve readability.

## 0.2.0

- First downloadable release with window preview dragging, T3 Code agent alerts, and compact AI limit rings.
