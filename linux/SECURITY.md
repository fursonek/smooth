# Security Policy & Architecture (Linux Port)

This document summarizes the security design, data flows, required permissions, and known residual risks of the **unofficial community Linux port** under `linux/`.

> A detailed local security audit report is maintained offline outside this repository. This public document is intentionally sanitized and contains no machine-specific paths, user data, or credentials.

## Reporting a Vulnerability

If you discover a security issue in the **Linux-specific code (`linux/`)**, please report it privately through this fork's GitHub Security Advisories tab (or open a minimal non-sensitive issue asking for a private contact channel if advisories are not enabled).

If the issue affects upstream shared code (`crates/`), please report it responsibly to the upstream repository ([`fursonek/smooth`](https://github.com/fursonek/smooth)).

## Security Architecture

- **No root required:** Installation, runtime, and recovery run strictly as the unprivileged desktop user under XDG directories (`~/.config/smooth`, `~/.local/share/smooth`, `~/.local/share/gnome-shell/extensions/smooth@fursonek.linux`, `$XDG_RUNTIME_DIR`). No SUID/SGID binaries, systemd system units, or kernel modules are installed.
- **Process isolation & IPC:** The GNOME Shell 50 extension spawns `smoothd` over a private Unix domain socket in `$XDG_RUNTIME_DIR` (`0700`). Both endpoints verify peer credentials (`SO_PEERCRED`: exact child PID + same UID on the Shell side, same UID on the daemon side). The socket file is unlinked immediately after accept. Incoming IPC frames are capped at 128 MiB.
- **Private file permissions:** `smoothd` and the launcher enforce `umask 0077` and explicitly create config/data directories with mode `0700`. Atomic writes use sibling temporary files (`0600`), `fsync`, rename, and directory `fsync`.
- **Clipboard encryption & privacy:**
  - `stash.json` is encrypted at rest with **XChaCha20-Poly1305** using a random 24-byte nonce (`OsRng`) and a separate `0600` key file (`~/.config/smooth/clipboard.key`).
  - Offers advertising secret/password-manager MIME hints (`passwordmanagerhint`, `secret`, `x-kde-password`, `x-keepass`, `sensitive`, `excludeclipboardcontentfrommonitorprocessing`, `concealed`) are skipped before reading clipboard contents.
  - Known secret patterns are skipped when secret detection is enabled; recognized one-time codes remain in memory unless pinned.
  - Clipboard reads are paused while the screen is locked.
- **Race-free crash recovery & termination:**
  - Before modifying GNOME extension lists, `smooth` saves only `enabled-extensions` and `disabled-extensions` plus a random 32-hex-character session token.
  - `smooth-guard` (minimal C helper) watches the daemon via a kernel `pidfd` and restores Ubuntu Dock on exit, socket loss, or `SIGKILL`. Tokens are strictly validated as 32 lowercase hex characters.
  - Process termination in `metrics.rs` opens a `pidfd` and verifies `/proc/<pid>/stat` start time and same UID before sending `SIGTERM`.
- **Safe subprocess execution:** Commands are invoked as argument arrays (no shell interpolation). Wi-Fi passphrases are passed to `nmcli` over stdin, never `argv`. HTTPS requests use `curl -q --proto =https --proto-redir =https --config -` (no `.curlrc`, no URLs on `argv`, max 4 redirects, 5s connect / 18s total timeout, 16 MiB cap).
- **Audio & input boundaries:** The spectrum monitor (`smoothd --wave`) only accepts `*.monitor` playback sinks and never opens microphones. Keyboard event observation tracks only `Caps Lock`, `Num Lock`, and `Return` state for UI indicators and paste safety; no keylogging occurs.
- **Read-only SQLite:** T3 agent state is opened with `SQLITE_OPEN_READ_ONLY`, `PRAGMA query_only=ON`, `PRAGMA trusted_schema=OFF`, and parameterized queries.

## Network Destinations

Smooth contains **no telemetry**, **no analytics**, and **no user account**. Network requests occur only for enabled features or explicit user actions:

| Destination | Trigger | Purpose |
| --- | --- | --- |
| `https://api.github.com/repos/fursonek/smooth/releases/latest` | Updates enabled (non-trial) or manual check | Check upstream version number (never auto-downloads or executes binaries) |
| `https://api.open-meteo.com/v1/forecast` | Weather city configured | Weather forecast (CC BY 4.0) |
| `https://air-quality-api.open-meteo.com/v1/air-quality` | Weather city + air quality enabled | Air quality index |
| `https://geocoding-api.open-meteo.com/v1/search` | User searches a city | City geocoding |
| `https://github.com/users/<user>/contributions` | GitHub username configured | Contribution graph (`[A-Za-z0-9-]` validated) |
| User-configured `https://` URLs | Added in Settings (Calendars / AI limits) | Fetch `.ics` calendars or custom JSON limit files |
| Default browser / handler | Explicit user click on web search, link, or meeting | Hand off URI via `Gio.AppInfo.launch_default_for_uri_async` |

## Required Permissions & Integrations

- **No elevated privileges** for install, run, or uninstall.
- **Explicit user-triggered privilege prompts (via `pkexec` / `sudo`):**
  - *Run as administrator* (`Ctrl+Enter` on a Start app) invokes `pkexec` with the app's `.desktop` command line.
  - *Terminal (Admin)* (`Super+X`) opens the terminal running `sudo -i`.
  - *Uninstall* of a system `.deb` package resolves ownership via `dpkg-query` and opens a visible terminal running `pkexec /usr/bin/apt-get -o APT::Get::Assume-Yes=false remove -- <pkg>`.
- **Session D-Bus & system interfaces:** GNOME Shell Extensions D-Bus, Mutter DisplayConfig, Notifications / MessageTray, MPRIS media players, `org.freedesktop.FileManager1`, `com.canonical.Unity.LauncherEntry`, NetworkManager, UPower, PowerProfiles, Bluetooth, Gvc/PipeWire, and optional `ddcutil`, `nvidia-smi`, `tesseract`, `localsearch`, `zenity`.

## Known Risks & Limitations

- **`ttf-parser 0.25.1` (`RUSTSEC-2026-0192`, unmaintained, no patched release):** Used solely in `src/painter.rs::symbol_offset()` to parse the trusted, compile-time embedded `extension/SmoothSymbols.ttf`. No untrusted font input is passed to it. Migration to `skrifa` is tracked as future work.
- **Screenshots on disk:** Captured PNG screenshots in `~/.local/share/smooth/stash/` are stored unencrypted (mode `0600` in a `0700` directory) so external drag-and-drop and preview tools can read them.
- **Claude Code status-line chaining:** Only when explicitly enabled in Settings, `smoothd --claude-line` chains any pre-existing user `statusLine.command` stored in `~/.local/share/smooth/previous-statusline.json` via `/bin/sh -c` to preserve existing Claude Code behavior.
- **Imported settings profiles:** Importing a `.toml` profile preserves local `tools` executable paths, but imported profiles can still contain `https://` URLs or local file paths for `feeds.calendars` and `ai.sources`. Only import profiles from sources you trust.
- **Test driver (`driver.js`):** `extension/extension.js` checks `SMOOTH_RENDER` and only dynamically imports `./driver.js` if that file is present in the extension directory; `driver.js` is never included in packaged builds.
- **No warranty of complete security:** No automated scan or audit can guarantee software is completely free of vulnerabilities. Keep dependencies updated and review upstream changes before merging.
