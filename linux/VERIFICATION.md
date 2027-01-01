# Linux verification

## Security & release preparation pass (2026-12-31)

All checks below ran on the security-hardened `linux/gnome50` tree (`rusqlite 0.41.1` / `libsqlite3-sys 0.39.1`, SQLite `3.54.1`) in isolated sessions without modifying the live desktop installation.

| Check | Result |
| --- | --- |
| `cargo fmt --check` | Pass |
| `cargo clippy --bins --lib --locked -- -D warnings` | Pass (0 warnings on production targets; 2 upstream test-only lints remain in generated test code) |
| `make test` | 573 passed, 0 failed (`smoothd` 132, `protocol` 18, `smooth-core` 399, `garbage` 7, `smooth-motion` 9, `smooth-shapes` 8) |
| `CFLAGS="-O2 -Wall -Wextra -Werror" make package` | Pass |
| `node --check --input-type=module` (all `extension/*.js`, `tests/driver.js`) | Pass |
| `python3 -m py_compile` (all 8 Python scripts) | Pass |
| Isolated install / `--autostart on` / `desktop-file-validate` / `--autostart off` / `--uninstall` | Pass |
| `tests/rollback` (isolated Ubuntu-mode GNOME Shell: trial, normal, `SIGKILL`, re-enable, login) | All 5 passed |
| `tests/audio` (isolated PipeWire null sink, 5 frequency bands) | Pass (147 frames, peaks `[1.0, 1.0, 1.0, 1.0, 1.0]`, returned to silence) |
| `tests/headless` 144 Hz (`home-hover`, `settings-input`, `dock`) | Pass (80 frames, 6.944 ms avg reveal interval; 9/9 Settings focus checks; 8/8 outside-click dismissals) |
| `tests/headless` (`delivery`, `quiet`, `jpeg`, `keys`, `snapshot-release`) | Pass (`SmoothXC1` encryption, banner suppression & restoration, 7/7 shortcuts, snapshot lifecycle) |
| `tests/headless` mixed DPI (`1920x1080@1x` + `3840x2160@2x`) | Pass (`bar`, `home`) |
| `tests/idle` (20 s release build, statistics hidden) | `smoothd` 0.000% CPU / 22.7 MiB RSS; `gnome-shell` 0.450% CPU / 395.9 MiB RSS |
| `cargo-audit` (`linux/Cargo.lock`, 75 crates) | 0 vulnerabilities (1 documented unmaintained warning: `RUSTSEC-2026-0192`, `ttf-parser 0.25.1`) |
| `cargo-deny check all` (`linux/deny.toml`) | `advisories ok, bans ok, licenses ok, sources ok` |
| `trivy fs` (`linux/Cargo.lock`) | 0 findings (note: Trivy DB did not yet report `CVE-2026-119375`; caught and patched via `cargo-audit`) |
| `gitleaks` (726 commits + `linux/` tree) | 0 real secrets (7 verified synthetic test/symbol false positives allowlisted in `.gitleaks.toml`) |
| `semgrep` (`p/security-audit`, `--metrics=off --no-git-ignore`, 48 files) | 0 findings (109 rules; JS/Python/C/JSON) |
| `bandit 1.9.4` (8 Python scripts, 662 LOC) | 0 High, 0 Medium (36 Low informational `B101`/`B404`/`B603`/`B606`/`B607`) |
| `shellcheck 0.11.0` (7 shell test scripts) | 0 errors, 0 warnings (5 `SC2016` info on intentional single-quoted `bash -c`) |

## GNOME 50, release 0.7.1

The Linux port builds against tag `v0.7.1` at `0b93af734ee2cc3ff02f89d10e24eb874bd22107`. The earlier results below are historical and do not measure this build.

- All 572 tests passed with `make test`. The Linux build ran 132 unit tests and 17 protocol tests. The shared crates ran 423 tests. Protocol tests cover the first incoming notification and its exact activation ID, profile import and export, the right edge and placement zones, monitor filtering, pinned folders, the full locale list, RTL settings and 789 clipboard paths across a daemon restart. Migration tests check that the clipboard ciphertext survives an authentication failure.
- The [GNOME release run](artifacts/071pass.log) used Ubuntu 26.04.1 and a software-rendered virtual 1920 × 1080 display at 144 Hz. The first test message appeared within 300 ms and the GNOME notification’s own activation signal fired. The test did not contact Discord. Reveal averaged 6.945 ms across 80 frames. This is a measurement on the virtual display.
- The same run checked Home hover, outside-click dismissal, Settings from three entry points, keyboard shortcuts, JPEG conversion, Quiet mode and native notification history. See the [settings search](artifacts/detail-find-settings.png), [Quick Settings editor](artifacts/detail-settings-quick.png), [calendar](artifacts/detail-calendar.png) and [glass strip](artifacts/band.png).
- Hardware switching, networking changes, power actions and real app-specific message routing were left untouched. GNOME may emit a candidate popup disposal warning during nested compositor shutdown.

The [final release smoke test](artifacts/071final.log) passed. At 125% scale the four Quick Settings icon centers were within 0.25 px of their badge centers on both axes. The [version 11 compatibility run](artifacts/071compat/shell.log) passed Home hover, Settings focus and icon checks with the new daemon. Package files matched the installed extension. GNOME reported the cached version 11 active and Ubuntu Dock inactive after the daemon restart. The installed version 12 loads on the next sign-in.

### Memory and recovery, extension 13

The memory widget reads resident pages from Linux process statistics. This includes shared libraries in each process and the entire compositor for GNOME Shell. PSS divides shared pages among processes.

- The [previous launcher](artifacts/ram-before.txt) used 16.92 MiB PSS for crash recovery. The [native helper](artifacts/ram-settled.txt) uses about 0.11 MiB PSS. The GNOME extension was still version 12 during the live measurements. The daemon had just restarted, so its active caches can grow again.
- [Six isolated sessions](artifacts/memory-071.txt) measured idle GNOME Shell with the version 12 extension enabled or disabled, three sessions each. A fresh software-rendered desktop used a 1920 × 1080 virtual monitor at 144 Hz with the bar hidden. Median Shell RSS went from 383.8 to 408.1 MiB. Median PSS went from 246.4 to 270.6 MiB. The 24.2 MiB PSS difference estimates the extension's contribution on this test desktop. The live hardware compositor can differ. Reproduce with `tests/memory`.
- [Snapshot test](artifacts/ram-snapshot.log) verified that version 13 keeps a preview for a minimized window and drops it on restore. [Recovery tests](artifacts/rollback.log) verified that the native guard was watching the correct pidfd on all five paths, including forced termination of the isolated test daemon.

## Previous release 0.6.0

Tested December 28–29, 2026 on Ubuntu 26.04.1, GNOME Shell 50.1, Mutter 50.1 and Wayland. The primary display is 1920 × 1080 at 144 Hz. The nested sessions used software rendering at 60 Hz by default and 144 Hz for the dock tests. Upstream is tag `v0.6.0`, commit `f8599a83c7216d11eca02cb884f4af203839281f`. The Linux workspace builds separately. See the [install and recovery commands](README.md#install-activate-recover).

## Installation status

The user extension and launcher are installed, and the XDG login entry is enabled. The release directory matched the installed files byte for byte. The desktop entry passed `desktop-file-validate`. Ubuntu's autostart generator produced a service running `~/.local/bin/smooth --login`. A separate transient user service successfully launched and exited the installed guard with a stale token.

The physical desktop reported Smooth active and Ubuntu Dock inactive, with one managed daemon and guard. The active profile has apps to the left of the pill, status to the right and bottom-edge auto-hide enabled. The installed files matched extension version 11 and the updated daemon started. GNOME still had version 10 loaded. Until the next sign-in, the daemon keeps click-to-copy available on the Home panel and omits its drag handles to prevent hover dismissal.

## Results

| Check | Observed result | Local evidence |
| --- | --- | --- |
| Rust | 198 passed across the port and shared code. Includes 34 view and unit tests, 10 protocol tests, 137 core unit tests, 6 additional core tests, 7 motion tests and 4 shape tests. | [Cargo log](artifacts/center-cargo.log) |
| Quick Settings alignment | Measured the visible icon bounds against the four circles in Shell screenshots. Each axis was within 0.25 px at Larger and within 0.65 px across all sizes. | [Before](artifacts/center-before.png), [after](artifacts/center-larger.png), [small](artifacts/center-small.log), [normal](artifacts/center-normal.log), [large](artifacts/center-large.log), [larger](artifacts/center-larger.log) |
| Home hover | Reproduced focus loss on a Stash row with version 10. In version 11, opened Home with a click, crossed the Stash row, paused over it, moved past the header to the screen edge and clicked outside. Three passes kept keyboard focus until the outside click. Also checked the updated daemon with the cached version 10 extension. | [Before](artifacts/hover-before.log), [version 11](artifacts/hover-final.log), [version 10 with updated daemon](artifacts/hover-compat/shell.log) |
| Native drag | At 125% size and 144 Hz, a separate GTK client received a local file from Home and text from clipboard history. | [File](artifacts/hover-home-drag.log), [text](artifacts/hover-drag.log) |
| Version 10 rendering | Captured 22 views and repeated five views with 1× and 2× virtual monitors connected. | [Gallery](artifacts/finish-gallery.json), [mixed scales](artifacts/finish-mixed.log), [dock](artifacts/showcase/bar-strip.png), [Home](artifacts/showcase/detail-todo.png), [Start](artifacts/showcase/detail-start.png), [Settings](artifacts/showcase/detail-settings-look.png) |
| Version 10 interaction | Checked Settings navigation and dismissal, dock reveal, keyboard focus and recovery. Also tested Settings with the new daemon and version 9 of the extension. | [144 Hz session](artifacts/finish-interactions.log), [version 9 session](artifacts/finish-compat/shell.log), [recovery](artifacts/finish-guard.log) |
| Auto-hide and panel dismissal | GNOME on a 144 Hz virtual display. Checked the order of the controls, pointer reveal, hiding over an application, clicks inside Home, outside clicks on the desktop and in Wayland clients, and volume changes while hidden. The reveal averaged about 7 ms between animation callbacks. Physical display presentation timing after the update remains unverified. | [Test log](artifacts/dock-144.log), [revealed dock](artifacts/dock-revealed.png) |
| Settings navigation | Opened Settings through the dock menu, Home, and Quick Settings. Checked keyboard focus after switching to Bar and Appearance. Closed via the close button, wallpaper and a Wayland client. Repeated with the previous Shell extension and updated daemon. | [Reproduction](artifacts/settings-before.log), [v8 compatibility](artifacts/settings-old.log), [v9](artifacts/settings-new.log) |
| Protocol | All 16 languages could draw the panel matrix. A list of 789 files round-tripped in order. The tests cover OTP and secret selection exclusion, timer and event files, minimized window IDs, reduced motion, solid mode and unchanged-frame deltas. | [Test code](tests/protocol.rs) |
| GNOME rendering | 57 view cases, 17 window and input cases, a separate GTK drop and two mixed-scale cases. The window and display subsets were also rerun after the final adjustments. | [Views](artifacts/views.json), [windows](artifacts/windows.json), [drag](artifacts/drag.log), [latest smaller run](artifacts/final-windows.log) |
| Window and key input | Real Calculator and Clocks clients, move and cancel, fullscreen step-aside, Super tap, Super+A/V/N/B, Ctrl+Esc and Alt+Tab release. Real PNG and JPEG clipboard selections and copy-only text transfer to a GTK4 receiver. | [Input log](artifacts/windows.log), [drop frame](artifacts/moving.png) |
| Notifications | With a real GNOME test source, Quiet suppressed the banner, kept the notification in history and restored the previous policy when disabled. | [History](artifacts/quiet-history.png) |
| Virtual monitors | 1920 × 1080 at 1× plus 3840 × 2160 at 2×. Both reported 1920 × 1080 logical pixels. | [Screenshot](artifacts/multi.png), [log](artifacts/final-mixed.log) |
| Audio | The release meter followed five test frequencies on a private PipeWire null sink. All five bands peaked and returned to silence. Hardware devices were excluded. | [Meter results](artifacts/audio-results.txt), [test](tests/audio) |
| Recovery | Separate Ubuntu-mode session with Ubuntu Dock and AppIndicators. Trial, normal activation, SIGKILL of the isolated daemon, re-enable and login preflight all passed. Each case verified the dock was active again and both settings lists matched the saved values. | [Rollback log](artifacts/rollback.log), [assertions](tests/guard_check.py) |

### Idle measurements

Each measurement samples process CPU time over 20 seconds and resident memory at the end. The GNOME figure includes the entire nested software-rendered desktop. Neither case had pending Smooth frame-clock jobs at the start of sampling.

| Visible islands | smoothd CPU | smoothd RSS | GNOME Shell CPU | GNOME Shell RSS |
| --- | ---: | ---: | ---: | ---: |
| [Status, pill and apps](artifacts/idle-results.txt) | 0.000% | 21.3 MiB | 0.850% | 408.9 MiB |
| [Default, including counters](artifacts/idle-default-results.txt) | 0.150% | 21.1 MiB | 1.250% | 410.6 MiB |

The daemon was below 1% in both runs. The whole nested compositor exceeded 1% with statistics visible. An earlier [default run](artifacts/idle-first-default.txt) measured 1.350% for GNOME Shell.

### Screenshots inspected

These are actual Shell captures. Some cases use controlled data such as a test media title, simulated calendar content or sample clipboard records. The images and logs are generated under the ignored local `artifacts/` directory.

- [Dark](artifacts/detail-dark.png), [light](artifacts/detail-light.png), [German](artifacts/detail-de.png), [Russian](artifacts/detail-ru.png) and [appearance settings](artifacts/detail-settings-look.png)
- [Floating](artifacts/floating.png), [expanding](artifacts/expanding.png), [mid-morph](artifacts/detail-morph.png) and [secondary menu](artifacts/detail-menu.png)
- [Bar above applications](artifacts/with-windows.png), [preview](artifacts/detail-preview.png), [minimized snapshot](artifacts/detail-minimized.png), [window drag and outline](artifacts/window-card.png) and [switcher](artifacts/detail-switcher.png)
- [Clipboard pictures](artifacts/detail-clips-pictures.png), [search](artifacts/detail-search.png), [Quick Settings](artifacts/detail-quick.png) and [player](artifacts/detail-player.png)

Rounded clipping, text contrast and the live background were visible in the samples. Some long descriptions use ellipses, including the German auto-hide explanation. The growing Home panel clips its content to the animated boundary. These observations do not establish pixel-by-pixel or frame-by-frame equivalence with Windows.

### Open checks

- The zero-warning criterion remains open. A [baseline with no Smooth extension](artifacts/baseline.log) also emits a NetworkManager GI property warning. [Changing virtual display scale](artifacts/final-mixed.log) still emits Clutter allocation warnings. [Ubuntu Dock](artifacts/rollback-shell.log) logged off-stage theme access in the isolated session. Some test shutdowns reported IBus candidate popup disposal errors. The latest window test had no Smooth JavaScript errors.
- Physical frame timing with extension version 11, assistive technology with a screen reader, IME composition across languages, real external monitor DDC, live Wi-Fi association and Bluetooth operations, camera use, privilege prompts, uninstall actions, and live third-party accounts or feeds have not all been exercised. The headless tests avoid changing the host's hardware, accounts, and active applications.
- Album artwork currently supports local MPRIS file URLs. Tray support uses the installed AppIndicators host. Minimized previews, reserved shortcuts, HDR controls and drag initiation are subject to the [session limits](README.md#session-limits).
