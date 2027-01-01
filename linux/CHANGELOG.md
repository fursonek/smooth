# Changelog (Linux / GNOME Shell 50 Port)

This changelog covers the unofficial community Linux port under `linux/`. For upstream Windows release notes, see [`../CHANGELOG.md`](../CHANGELOG.md).

## 0.7.1 — Debian `.deb` Packaging (2026-12-31)

- Added `linux/scripts/build-deb.sh` and `make deb` target to produce an FHS-compliant `smooth-linux_<version>-1_<arch>.deb` installer with SHA-256 checksum, automatic `dpkg-shlibdeps` runtime dependencies, desktop entry, copyright notices, and minimal root-safe `postinst`/`prerm` scripts (never bundles `.dev/` OCR binaries; recommends Ubuntu's `tesseract-ocr` packages instead).
- Added system-wide package detection (`SYSTEM_INSTALL`) to `linux/smooth` so `/usr/bin/smooth` uses `/usr/share/gnome-shell/extensions/smooth@fursonek.linux` without writing into `/usr/share` or creating duplicate user desktop entries.
- Added least-privilege, SHA-pinned `.github/workflows/linux-deb.yml` workflow targeting a digest-pinned `ubuntu:26.04` container.

## 0.7.1 — Security & Release Preparation (2026-12-31)

### Security
- Upgraded `rusqlite` from `0.37` to `0.41.1` (`libsqlite3-sys` `0.39.1`, bundled SQLite `3.54.1`) to resolve `RUSTSEC-2026-0459` (`CVE-2026-119375`, local uninitialized page-cache read on mismatched DB/WAL page sizes).
- Added mutual Unix socket peer verification (`SO_PEERCRED` same-UID check) in `smoothd --connect`.
- Bounded IPC line reads in `smoothd` to 128 MiB to prevent unbounded memory growth.
- Opened configured local feed/calendar files with `O_NONBLOCK` before verifying `is_file()` so FIFO paths cannot stall background workers.
- Enforced `is_absolute()` on `SMOOTH_HOME` to match XDG handling and documented behavior.
- Created configuration and data directories explicitly with mode `0700`.
- Validated 32-character lowercase hex session tokens across `smooth`, `src/guard.c`, and `extension/extension.js`.
- Guarded `extension/extension.js` so `driver.js` is dynamically imported only when present on disk (it is never packaged).
- Hardened `extension/actions.js` (`ocr` path validation; null/parse guards for `pkexec` desktop-file execution), `extension/annotate`, `extension/ddc`, `extension/drag-source` (argument validation, `with` context manager, bounded surface dimensions), `extension/media.js` (stream close in `finally`), and `extension/system.js` (`JSON.parse` error guard).
- Made `smooth --uninstall` resilient to a non-zero exit from `smoothd --claude off` and verified `ROOT` is not a symlink before recursive removal.
- Removed hardcoded personal filesystem paths from documentation and expanded `linux/.gitignore`.
- Added `linux/deny.toml`, `.gitleaks.toml`, and least-privilege, SHA-pinned GitHub Actions workflows for Linux CI and security scanning.
- Cleared the `clippy::nonminimal_bool` lint in `src/scene.rs` and the `SC2034` ShellCheck warning in `tests/idle`.

## 0.7.1 (2026-12-29)

- Rebased Linux workspace onto upstream tag `v0.7.1` (`0b93af734ee2cc3ff02f89d10e24eb874bd22107`).
- Immediate handling and exact GNOME notification activation for a source's first notification.
- Added XChaCha20-Poly1305 authenticated encryption for clipboard history (`stash.json`) with a separate `0600` key file (`clipboard.key`) and transparent upgrade from legacy plaintext history.
- Added profile import/export with local tool path preservation and backup before import.
- Added native `smooth-guard` C `pidfd` watchdog helper (~0.11 MiB PSS vs ~16.92 MiB Python watchdog).
- Retained minimized window snapshots while minimized and released them on restore.
- Added right-edge/placement zones, pinned folders, custom Quick Settings tiles, settings search, GPU island (`nvidia-smi` only while visible), secondary ICU calendars, and local Tesseract OCR support.

## 0.6.0 (2026-12-28)

- Initial self-contained Linux port under `linux/` based on upstream tag `v0.6.0` (`f8599a83c7216d11eca02cb884f4af2af20389281f`).
- Rust daemon (`smoothd`), GNOME Shell 50 Wayland extension (`smooth@fursonek.linux`), `Smooth-1.0` GIR bridge to `smooth-motion`, Selawik 1.01 and Fluent-derived `SmoothSymbols.ttf` fonts, PipeWire playback spectrum monitor, XDG autostart/trial launcher, and isolated headless test harness.
