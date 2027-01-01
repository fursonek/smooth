# Smooth 0.7.1 for GNOME Shell 50 (Unofficial Community Linux Port)

> **Unofficial port notice:** This directory contains an independent, unofficial community Linux port of [Smooth](https://github.com/fursonek/smooth) (originally created for Windows 11 by **fursonek**). It is not affiliated with, endorsed by, or maintained by the upstream author. All upstream crates and Windows workflows remain unchanged.

This port targets **Ubuntu 26.04**, **GNOME Shell 50**, and **Mutter on Wayland**, based on upstream tag `v0.7.1` (`0b93af734ee2cc3ff02f89d10e24eb874bd22107`). The Linux workspace is self-contained under `linux/`.

See also: [SECURITY.md](SECURITY.md) · [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) · [CHANGELOG.md](CHANGELOG.md) · [CONTRIBUTING.md](CONTRIBUTING.md) · [VERIFICATION.md](VERIFICATION.md)

## Windows vs. Linux Feature Comparison

| Feature | Windows 11 (Upstream) | Linux / GNOME 50 (This Port) |
| --- | --- | --- |
| Floating bar, glass islands, 4 edges, 3 placement zones, single glass strip | Yes | Yes |
| Start menu (3 sizes/positions, pinned folders, alphabetical list, search) | Yes | Yes |
| Alt+Tab window switcher (`Ctrl+W` / `Delete` to close, type to filter) | Yes | Yes |
| Home panel (media controls, timer, stopwatch, focus breaks, to-do, calendar) | Yes | Yes |
| Secondary calendars (ICU: Persian, Islamic, Hebrew, Lunar, etc.) | Yes | Yes |
| Clipboard history with images, QR codes, secret detection & retention | Yes | Yes (encrypted at rest with XChaCha20-Poly1305) |
| Screenshot annotation & OCR | Yes (Windows OCR) | Yes (GTK4 editor + local Tesseract OCR) |
| Weather & air quality (Open-Meteo), GitHub contributions | Yes | Yes |
| AI plan limits (T3 Code, Claude, Codex, custom JSON) | Yes | Yes (T3, Claude, Codex, custom JSON) |
| Agent notifications (T3 Code) | Yes | Yes (read-only SQLite) |
| System monitors (CPU, Memory, Disk, Network, GPU) | Yes | Yes (GPU uses `nvidia-smi` only while visible) |
| Wi-Fi, Bluetooth, audio mixer, MPRIS, brightness | Yes | Yes (NM, BlueZ, Gvc/PipeWire, Mutter/DDC) |
| System tray (StatusNotifierItem) | Yes | Yes (via Ubuntu AppIndicators host) |
| Multi-monitor & mixed DPI scaling | Yes | Yes |
| 40 languages + RTL layout | Yes | Yes (shared `smooth-core` translations) |
| Auto-hide (always / covered) & 144 Hz frame-clock animations | Yes | Yes (edge-only reveal in Always mode) |
| Local profile import/export | Yes | Yes (preserves local tool paths, creates backup) |
| Crash recovery / dock restoration | Yes (Windows taskbar) | Yes (`smooth-guard` kernel `pidfd` watchdog) |
| External song lyrics | Yes | Not available |
| Everything file search | Yes | Replaced with `localsearch` |
| Windows recovery / `Shift+Restart` | Yes | Not available |
| Browser profile separation | Yes | Not available |
| Full external file drops / removable drive ejection | Yes | Copy-only drag source; no eject |
| Mobile hotspot setup | Direct toggle | Opens GNOME Wi-Fi settings |
| Full touchscreen gesture set | Yes | Partial |
| Independent HDR luminance control | Yes | Not exposed by Mutter DisplayConfig |
| Non-GNOME compositors (KDE, Sway, Hyprland, X11) | N/A | Not supported |

Some upstream settings controls can still be visible where GNOME lacks a matching system service.

## Version 0.7.1 Highlights

The Linux build shares the [0.7.1 release](https://github.com/fursonek/smooth/releases/tag/v0.7.1) views, translations, layout, date, and search logic:

- **Notifications:** Handles a source's first notification immediately and sends clicks to the original GNOME notification action (opening the conversation when the app provides one, or its window otherwise).
- **Settings & profiles:** Searchable settings, custom Quick Settings tiles, and `.toml` profile import/export under Privacy. Import backs up the current file and keeps locally chosen tool paths. Review exported profiles before sharing (they can contain personal names, calendar URLs, or other preferences).
- **Bar, Start & Home:** Four edges, three placement zones, drag-to-reorder (respects locked layout), GPU island, clock seconds, battery rings, pinned Start folders, `Super+X` tools, stopwatches, focus breaks, calendar reminders, secondary calendars, hourly weather, QR codes, and secret detection.
- **Security hardening (2026-12-31):** Upgraded `rusqlite` to `0.41.1` (`libsqlite3-sys` `0.39.1`, SQLite `3.54.1`) to patch `RUSTSEC-2026-0459` (`CVE-2026-119375`), added mutual `SO_PEERCRED` verification, bounded IPC reads, explicit `0700` dirs, `O_NONBLOCK` file reads, strict hex session-token checks, and input validation across helper scripts.

## Session Limits

- GNOME 50 discovers new local extensions at sign-in. Installing while signed in can require one normal sign-out and sign-in; the launcher never restarts the compositor or signs you out.
- Mutter can stop delivering a minimized window's buffers. Smooth caches the last visible snapshot at minimize time. Already-minimized windows show only their app icon until mapped again.
- Keyboard grabs are subject to Mutter's lock screen, shortcut inhibition, reserved combinations, and competing extensions. Trial mode never grabs keys.
- External display brightness requires a backlight exposed by Mutter or an accessible DDC/CI bus supporting VCP `0x10`. The launcher never modifies device permissions.
- Wayland requires a real pointer press on the drag source surface. A small transparent GTK4 surface is prepared under a hovered stash item; begin dragging after it maps. Drops offer copy only.
- Ubuntu AppIndicators supplies the StatusNotifier host. This port requires GNOME Shell 50 APIs; there is no wlroots, KDE, or X11 backend.

## Prerequisites

- **Build dependencies:** Rust 1.90+ (`rustup` / `cargo`), a C compiler (`gcc`/`build-essential`), `make`, `gobject-introspection` (`gi-compile-repository`), `libgirepository-2.0-dev`, `libpango1.0-dev` (Pango 1.56+), `libcairo2-dev`, `libpulse-dev`, `desktop-file-utils`.
- **Runtime dependencies (Ubuntu 26.04 / GNOME 50):** Python 3 with PyGObject (`python3-gi`), GTK4, Pycairo, NetworkManager, Gvc, UPower, `power-profiles-daemon`, Bluetooth, AppIndicators.
- **Optional tools:** `tesseract-ocr` + `tesseract-ocr-eng` (OCR), `curl` (HTTPS feeds/weather/updates), `nmcli` (Wi-Fi/VPN), `ddcutil` (external brightness), `localsearch` (file search), `zenity` (file pickers/prompts), `pkexec` (explicit admin actions), `nvidia-smi` (GPU island).

## Install via `.deb` Package (Recommended for End Users)

On **Ubuntu 26.04 (GNOME Shell 50, Wayland)**, install the `.deb` package with `apt` so runtime dependencies are pulled automatically — no Rust toolchain or build headers required:

```bash
sudo apt install ./smooth-linux_0.7.1-1_amd64.deb
```

If you previously installed from a source checkout, run `~/.local/bin/smooth --uninstall` first so the user extension does not shadow `/usr/share/gnome-shell/extensions/smooth@fursonek.linux`.

Then sign out and back in once so GNOME Shell 50 discovers the extension, and run:

```bash
smooth --autostart on    # Optional: start automatically at login
smooth --try             # Test alongside Ubuntu Dock (no key grabs)
smooth --quit            # Stop and restore Ubuntu Dock
smooth --restore         # Emergency dock restore + cancel autostart
```

To remove a `.deb` installation cleanly:

```bash
smooth --quit            # If currently running
smooth --uninstall       # Removes autostart / Claude status-line entry (keeps user data)
sudo apt remove smooth-linux
```

Build the `.deb` yourself from a fresh clone with:

```bash
cd linux
make deb                 # Outputs target/deb/smooth-linux_<version>-1_<arch>.deb and .sha256
```

## Build from a Fresh Clone (Reproducible Build)

All Rust dependencies are locked via `linux/Cargo.lock` and verified from `crates.io`. Clone the repository and build with `--locked`:

```bash
git clone https://github.com/<your-fork>/smooth.git
cd smooth
git checkout linux/gnome50
cd linux
make test
make package
```

By default `Makefile` uses system `cargo`, `rustc`, and `gi-compile-repository` on `PATH` (if a local toolchain exists under `.dev/`, it uses that automatically). The release bundle is created in `linux/target/package/`.

## Install, Activate, Recover, Uninstall

Run from a terminal in your graphical session **without `sudo`**:

```bash
cd linux
./smooth --install
~/.local/bin/smooth --autostart on
```

At your next sign-in, the launcher runs a trial session alongside Ubuntu Dock and switches to managed replacement once painting succeeds. GNOME's top panel stays in place. Check live status with:

```bash
gnome-extensions info smooth@fursonek.linux
```

Manual session commands once GNOME has discovered the extension:

```bash
~/.local/bin/smooth --try      # Test alongside Ubuntu Dock (no key grabs)
~/.local/bin/smooth --quit     # End current session and restore Ubuntu Dock
~/.local/bin/smooth            # Start managed replacement
```

**Emergency recovery** (restores Ubuntu Dock and cancels autostart even if the symlink or extension files were removed):

```bash
./smooth --restore
```

`~/.local/bin/smooth --restore` does the same while installed. `--quit` restores the current session while keeping the autostart preference; `--autostart off` cancels future automatic starts only.

**Uninstall** (restores Ubuntu Dock, removes autostart, disables the Claude status line if enabled, removes `~/.local/bin/smooth` and the extension directory, and preserves your data under `~/.config/smooth` and `~/.local/share/smooth`):

```bash
~/.local/bin/smooth --uninstall
```

### How Crash Recovery Works

Before modifying GNOME's extension lists, `smooth` saves both `enabled-extensions` and `disabled-extensions` to `$XDG_DATA_HOME/smooth/dock.json` and writes a session token to `$XDG_RUNTIME_DIR/smooth-session.json`. A separate native watchdog (`smooth-guard`) holds the daemon's kernel `pidfd` and restores only the Smooth and Ubuntu Dock entries on startup failure, socket loss, normal exit, or `SIGKILL`. Tokens prevent a stale guard from undoing a newer session.

## Keybindings & Configuration

- `Super` or `Ctrl+Esc` — Start & search
- `Super+X` — System tools
- `Super+A` — Quick Settings · `Super+N` — Notifications · `Super+B` — Tray
- `Super+V` — Clipboard history · `Super+Ctrl+V` — Sound mixer
- `Super+1`…`9` — Activate apps (add `Shift` for new window)
- `Alt+Tab` — Window switcher (type to filter, digit to select, `Delete` or `Ctrl+W` to close)
- `Ctrl+Alt+Tab` — Focus Smooth bar in managed mode

Right-click the pill for Settings. Example `[bar]` layout in `~/.config/smooth/config.toml` (auto-reloaded):

```toml
[bar]
order = ["disk", "memory", "cpu", "apps", "pill", "status", "ai"]
edge = "bottom"
hide = "always"
```

## Data & Privacy

Default paths honor XDG overrides: `~/.config/smooth/config.toml`, `~/.config/smooth/clipboard.key` (`0600`), and `~/.local/share/smooth/`. Set `SMOOTH_HOME` to an **absolute** directory to keep config and data together.

- Clipboard history (`stash.json`) is encrypted with **XChaCha20-Poly1305** using `clipboard.key` (`0600`, excluded from profile exports). Keep both files together when migrating. Legacy plaintext histories are migrated atomically on first load; unreadable files are preserved as `stash-unreadable-*`.
- Screenshot PNGs under `~/.local/share/smooth/stash/` remain unencrypted (mode `0600` inside a `0700` directory).
- Secret MIME hints are skipped before reading clipboard contents. Recognized one-time codes remain in memory until pinned.
- No telemetry, no analytics, and no Smooth account. See [SECURITY.md](SECURITY.md) for the full list of network destinations and permissions.

## Verification & Headless Tests

The isolated test harness runs inside a private `dbus-run-session` and nested headless GNOME Shell — it never touches your live desktop, dock settings, or personal files:

```bash
cd linux
make test
make package
./smooth --render bar home light de floating expanding morph quick settings-look
SMOOTH_SHOWCASE=1 SMOOTH_SIZE=larger SMOOTH_HZ=144 ./smooth --render bar todo start quick settings-bar
SMOOTH_WINDOWS=1 ./smooth --render bar preview minimized switcher keys
./smooth --render home-drag
./smooth --render drag
SMOOTH_HZ=144 SMOOTH_WINDOWS=1 SMOOTH_SIZE=larger ./smooth --render home-hover settings-input dock
SMOOTH_EXTRA_MONITOR='--virtual-monitor 3840x2160@60' ./smooth --render bar home
tests/idle
tests/idle idle-default
tests/memory
tests/rollback
tests/audio
tests/baseline
tests/views
```

See [VERIFICATION.md](VERIFICATION.md) for observed test measurements and open checks.

## Architecture

`smoothd` compiles the shared upstream `smooth-core`, `smooth-motion`, `smooth-shapes`, and view modules against Linux platform records and emits changed draw lists and hit targets over a private Unix socket. The GNOME Shell 50 extension verifies peer credentials, owns compositor actors, and handles input; a small GIR library (`Smooth-1.0` / `libsmooth_motion_gi.so`) calls `smooth-motion` directly from the frame clock. `smoothd --stdio` exposes the same newline-delimited JSON protocol for testing.

## Fonts & Third-Party Licenses

See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) for full licensing and SHA-256 hashes of Selawik 1.01 (SIL OFL 1.1), `SmoothSymbols.ttf` (MIT, derived from Microsoft Fluent UI System Icons), optional Tesseract OCR packages (Apache-2.0), and Rust crates.
