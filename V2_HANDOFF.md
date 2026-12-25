# Smooth V2 — AI Agent Handoff Document

> **Source baseline:** `https://github.com/fursonek/smooth` at commit `7815378` (`v0.4.1`, December 2026).
> **Purpose:** Self-contained briefing so any AI coding agent can immediately understand Smooth's architecture, known bugs, prioritized V2 roadmap, build/test commands, and invariants without re-reading the entire repository.
> **Verification note:** Rust (`rustc`/`cargo`) was **not** installed in the audit environment, so all findings below are from static/forensic inspection. Always run `cargo fmt`, `cargo clippy`, and `cargo test` in a Windows + Rust 1.90+ environment before shipping changes.

---

## 1. Project Overview & Tech Stack

**Smooth** is a native Windows 11 shell replacement: a floating glass-island taskbar, central dynamic pill (media, timer, notifications, login codes, screenshots, AI agent status), home panel (player, focus timer, clipboard stash, to-do, notifications, calendar), Start/search (`Win`), clipboard history (`Win+V`), window switcher (`Alt+Tab`), and quick settings (`Win+A`, `Win+B`).

* **Language / Toolchain:** Rust (edition `2021`, `rust-version = "1.90"`).
* **OS Target:** Windows 11 x64 (`windows = "=0.62.2"`, **pinned** — `0.100+` reorganises Win32 bindings).
* **Rendering & Motion:** Windows Compositor (`Windows.UI.Composition`), Direct2D on **WARP** (chosen deliberately to keep RAM ~25–37 MB instead of ~110 MB with a hardware D2D driver), DWM live window thumbnails, custom interruptible spring model.
* **Persistence:** Atomic temp-then-rename files under `%LOCALAPPDATA%\Smooth` (overridable via `SMOOTH_HOME`).
* **External Dependencies (intentionally minimal):** `serde`, `serde_json` (`preserve_order`), `toml = "0.9"`, `windows = "=0.62.2"`, `windows-core = "=0.62.2"`, `windows-numerics = "0.3"`, `windows-collections = "0.3"`, `winresource = "0.1"` (build dep). SQLite uses Windows' built-in `winsqlite3.dll` via `raw-dylib`.
* **Licenses:** `motion`, `shapes`, `compose` are `MIT OR Apache-2.0`; `core`, `platform`, `shell` are `GPL-3.0-only`.
* **Codebase Size:** **~25,159 lines** across **90 `.rs` files** in 6 workspace crates.

---

## 2. End-to-End Architecture & Data Flow

```text
Trigger / Ingestion
├── Win32 Window Procedures (`shell/win.rs`) + `GetMessageW` loop (`shell/app.rs`)
├── Low-level keyboard hook thread (`platform/keys.rs` -> `Msg::Key`)
├── Shell_TrayWnd intercept thread (`platform/tray.rs` -> `Msg::Tray`)
├── Clipboard listener (`WM_CLIPBOARDUPDATE` -> `jobs::clips` -> `Msg::Copied`)
├── Background worker threads (`audio`, `media`, `net`, `notify`, `power`, `stats`, `wins`)
└── Scheduled `Tick` timers inside `App` (`shell/app.rs`)
        │
        ▼
Context Boundary
├── Worker threads (MTA COM, WinHTTP, `winsqlite3`, WinRT)
│       └── typed `Msg` over `mpsc::Sender` + `PostMessageW` wakeup (`shell/jobs.rs::Link`)
└── Single-threaded UI / Compositor thread (STA, `DispatcherQueueController`, OLE)
        │
        ▼
Processing / Transformation Engine
├── Pure OS-free logic (`crates/core`: config, stash, usage, agents, release, search, removal, i18n)
├── Interruptible springs (`crates/motion`: angular frequency + damping)
├── Color / palette / geometry (`crates/shapes`)
└── Single mutable `App` + `State` (`shell/app.rs`, `acts.rs`, `clips.rs`, `input.rs`) with dirty topic bits
        │
        ▼
Output / Persistence Sink
├── Compositor tree (`crates/compose`: `Glass`, `Layer`, `Thumbs` -> `DesktopWindowTarget`)
├── Cutout input window + UI Automation tree (`shell/overlay.rs`, `shell/uia.rs`)
├── Taskbar hide/restore + out-of-tree guard process (`platform/taskbar.rs`, `shell/guard.rs`)
└── Atomic files in `%LOCALAPPDATA%\Smooth` (`config.toml`, `todos.json`, `events.json`, `stash.json`, `screen.json`, `update.json`, `taskbar.txt`)
```

---

## 3. Directory & File Map

| Crate / File | Lines | Purpose |
|---|---:|---|
| `Cargo.toml` | 68 | Workspace manifest, pinned `windows = "=0.62.2"`, `release` (`fat` LTO, `opt-level = "s"`, `strip = true`) and `fast` profiles |
| `docs/DESIGN.md` | 281 | Canonical design rules & engineering rationale (read before changing core invariants) |
| `CONTRIBUTING.md` | 50 | Build, lint, test, screenshot rendering, and release checklist |
| **Crate `smooth-motion`** (`crates/motion`, 1 file, 271 lines) | | Zero-dependency interruptible springs and motion tokens (`Animated`, `Spring`, `Motion`, `Style`, `Speed`) |
| **Crate `smooth-shapes`** (`crates/shapes`, 3 files, 304 lines) | | `Color`, wallpaper `Palette` extraction, `Rect` geometry helpers |
| **Crate `smooth-compose`** (`crates/compose`, 8 files, 1,898 lines) | | Compositor primitives (`MIT OR Apache-2.0`) |
| `crates/compose/src/glass.rs` | 461 | `Glass` visual driven by 5 animated properties (`px`, `py`, `w`, `h`, `r`) via compositor expressions; `Live` / `Wallpaper` / `Solid` backdrops + `Glass::over()` frost |
| `crates/compose/src/painter.rs` | 444 | Direct2D surface painting helper |
| `crates/compose/src/gfx.rs` | ~220 | Direct2D WARP device, composition graphics device, surface loss/rebuild |
| `crates/compose/src/parts.rs` | ~300 | Reusable visual parts (`Frame`, `Lens`, rings, carets) |
| `crates/compose/src/play.rs` | ~260 | `Carrier` / `Away` / `Touch` animations for islands emerging from screen edges |
| `crates/compose/src/thumbs.rs` | ~180 | Live DWM window thumbnails |
| **Crate `smooth-core`** (`crates/core`, 21 files, 3,867 lines) | | Pure logic, zero Win32/OS imports, unit-tested |
| `crates/core/src/config.rs` | 429 | TOML schema (`Config`, `General`, `Look`, `Bar`, `Home`, `WeatherCfg`, `SearchCfg`, `Alerts`, `Games`, `Feeds`, `Ai`) |
| `crates/core/src/stash.rs` | 368 | Clipboard history (`Stash`, `StashItem`, `StashKind`, `ShotOffers`, `is_shot`, size caps) |
| `crates/core/src/usage.rs` | ~327 | AI plan limit parsers (`claude`, `codex`, `t3`, generic JSON), `seats()`, `merge()`, `turn()` |
| `crates/core/src/agents.rs` | ~180 | T3 Code agent state reduction (`Agent`, `Phase`, `Row`) |
| `crates/core/src/release.rs` | 217 | GitHub release JSON parser, `Version`, `Memory`, SHA-256 & origin URL validation |
| `crates/core/src/search.rs` | 146 | Accent-blind fuzzy scorer, `yt`/`gh`/`wiki`/`maps`/`so`/`crates` shortcuts, `as_url()` |
| `crates/core/src/i18n.rs` + `pl.txt` | 106 | `tr()`, `plural()`, Polish/English dates (`pl.txt` is `en = pl` line pairs) |
| `crates/core/src/removal.rs` | ~250 | Matching Start apps to Uninstall registry entries |
| `crates/core/src/store.rs` | ~150 | Atomic file writes (`write_atomic`), JSON load/save |
| **Crate `smooth-platform`** (`crates/platform`, 22 files, 4,914 lines) | | All Win32 / WinRT / COM / FFI integrations |
| `crates/platform/src/apps.rs` | 540 | App discovery, shortcut writing, `Taskband\Favorites` taskbar pin parser |
| `crates/platform/src/wins.rs` | 534 | Window listing, activation, `landing`/`move_to`, elevation & shell checks |
| `crates/platform/src/keys.rs` | 401 | Dedicated-thread `WH_KEYBOARD_LL` hook + pure testable `Machine` state machine |
| `crates/platform/src/audio.rs` | 378 | Output devices, per-app volumes, live FFT/band levels for sound wave |
| `crates/platform/src/tray.rs` | ~381 | Fake `Shell_TrayWnd` intercepting `WM_COPYDATA` notification-area icons & forwarding to Explorer |
| `crates/platform/src/taskbar.rs` | 262 | Explorer taskbar hide/restore (`taskbar.txt`), async worker thread, `--strip` appbar reservation |
| `crates/platform/src/clipboard.rs` | 246 | Clipboard read/write, password-manager exclusion flags, PNG/DIB/HDROP handling |
| `crates/platform/src/power.rs` | 193 | Battery, power modes (`powrprof.dll`), plans, `\\.\LCD` + DDC/CI brightness |
| `crates/platform/src/notify.rs` | 146 | `UserNotificationListener` + read-only `wpndatabase.db` SQLite payload/face lookup |
| `crates/platform/src/sqlite.rs` | 79 | Minimal `winsqlite3` `raw-dylib` read-only wrapper |
| `crates/platform/src/web.rs` | 76 | HTTPS-only `WinHttp` GET client with byte limit & progress callback |
| `crates/platform/src/agents.rs` | 61 | Read-only T3 Code `userdata\statev2.sqlite` query + `t3code://` deep link |
| `crates/platform/src/util.rs` | 361 | Monitors, cursor, `ShellExecuteW`, registry helpers, thread launcher, `sha256` |
| **Crate `smooth-shell`** (`crates/shell`, 35 files, 13,905 lines) | | Main app, views, input, updater, installer |
| `crates/shell/src/main.rs` | 125 | CLI flags (`--try`, `--quit`, `--restore`, `--install`, `--uninstall`, `--render`, `--guard`, `--watch`, `--strip`, `--handover`, `--claude-statusline`) |
| `crates/shell/src/app.rs` | 1,902 | **God-file:** `App` struct, `Tick` scheduler, message loop, event dispatch, `save()`, `leave()` |
| `crates/shell/src/input.rs` | 1,149 | Mouse/keyboard/wheel/drag hit-testing and grab state machine |
| `crates/shell/src/overlay.rs` | 834 | Per-monitor showing + cutout input windows, `Side` visibility logic, `Cargo` window drag |
| `crates/shell/src/surface.rs` | 842 | Painted surfaces, hover/focus rings, caret, animations |
| `crates/shell/src/state.rs` | 603 | `What`, `Menu`, `Page`, `Tab`, `Field`, `Slide`, `Act`, `State` |
| `crates/shell/src/acts.rs` | 592 | Action handler (`App::act`) |
| `crates/shell/src/clips.rs` | 482 | Clipboard stash controller, screenshot flight, paste-after-keys-up, drag-out |
| `crates/shell/src/jobs.rs` | 459 | `Msg`, `Link`, icon `Loader` (4 threads), background fetchers (`fetched` cache) |
| `crates/shell/src/uia.rs` | 462 | UI Automation accessibility provider |
| `crates/shell/src/install.rs` | 278 | Install/uninstall, autostart registry, Claude Code statusline hook |
| `crates/shell/src/update.rs` | 206 | GitHub release self-updater + `gh` fallback + `smooth.old.exe --handover` rollback |
| `crates/shell/src/guard.rs` | 102 | Detached double-spawned watchdog that restores taskbar & restarts after crashes |
| `crates/shell/src/render.rs` | 606 | Headless `--render` PNG & layer exporter for testing/screenshots |
| `crates/shell/src/views/*.rs` | ~2,700 | Immediate-mode views (`bar.rs`, `widgets.rs`, `settings.rs`, `quick.rs`, `home.rs`, `clips.rs`, `mod.rs`, `start.rs`, `menu.rs`, `update.rs`, `welcome.rs`, `switcher.rs`) |

---

## 4. Known Bugs, Security Issues & Exact Locations

| Severity | Location | Issue | Fix Direction |
|---|---|---|---|
| **High (Crash / Safety)** | `crates/platform/src/tray.rs:163` | `let c = &*(l.0 as *const COPYDATASTRUCT);` has no null check on `l.0`. A malformed `WM_COPYDATA` crashes the tray thread. | Guard `if l.0 == 0 { return LRESULT(0); }` before dereferencing. |
| **High (Security)** | `crates/shell/src/install.rs:143-144` | `Command::new("cmd.exe").raw_arg(line)` interpolates `to.display()` and `home().display()` directly into `cmd /C ... & del ... & rmdir ...`. Shell metacharacters in `%LOCALAPPDATA%` inject commands. | Pass paths via environment variables or use PowerShell/escaped helper without `raw_arg` string concatenation. |
| **High (Safety / UB)** | `crates/platform/src/web.rs:47-48` | `u.lpszHostName.0` and `u.lpszUrlPath.0` are passed to `slice::from_raw_parts` without null checks; `path` uses `wide.as_ptr_range().end.offset_from(u.lpszUrlPath.0)` which includes `#fragment`. | Check pointer non-null and bounds; compute path length from `u.dwUrlPathLength + u.dwExtraInfoLength` (excluding `#fragment`). |
| **Medium (Correctness)** | `crates/platform/src/web.rs:64-68` | When `out.len() > limit`, `fetch()` silently `break`s and returns `Ok(out)` truncated instead of `Err`. Also creates a fresh `WinHttpOpen` session per request and lacks explicit redirect downgrade check. | Return an explicit size-limit error; check `Content-Length`; cache/reuse `WinHttpOpen` session; set `WINHTTP_OPTION_REDIRECT_POLICY` / verify HTTPS on redirects. |
| **Medium (Perf / Reliability)** | `crates/shell/src/jobs.rs:412-420` | `fetched()` holds global `static KEPT: Mutex<...>` across blocking `os::web::get(url)`, caches empty string `""` on error for 290 s, and never evicts old entries. | Move HTTP call outside the mutex; track per-URL state / TTL with max entries; don't poison cache with `""` on transient failure. |
| **Medium (Reliability)** | `crates/shell/src/jobs.rs:99, 112, 413` | `Mutex::lock().unwrap()` can cascade poison panics across threads if a worker ever panics. | Use `.unwrap_or_else(|e| e.into_inner())` or handle poison cleanly. |
| **Medium (Reliability)** | `crates/shell/src/install.rs:124` | `uninstall()` sleeps a hardcoded `1500 ms` after `call(Call::Quit)` before restoring taskbar and removing files. | Wait on PID with `guard::ended(pid, Duration::from_secs(10))` (same pattern as `main.rs`). |
| **Medium (Safety / Perf)** | `crates/platform/src/clipboard.rs:78-80` | `copy(g)` calls `GlobalSize(g)` and copies the entire buffer with no size cap for `PNG`/`CF_DIB`/metadata formats. | Add an explicit byte cap (e.g. 64 MB) before calling `.to_vec()`. |
| **Medium (Correctness / ABI)** | `crates/platform/src/power.rs:45-47, 60-63, 124` | `powrprof()` calls `LoadLibraryExW` on every call without caching/freeing; `PowerSetActiveOverlayScheme` is transmuted as `fn(GUID)` (relies on x64 by-value-as-pointer quirk, wrong on ARM64); `panel()` doesn't clamp `v` to `0.0..=1.0`. | Cache proc addresses via `OnceLock`; declare `fn(*const GUID) -> u32`; clamp `v.clamp(0.0, 1.0)`. |
| **Low (Correctness)** | `crates/platform/src/keys.rs:265` | `SetWindowsHookExW` failure is silently ignored; `shell` never learns the keyboard hook failed to install. | Report hook installation status back to `shell` and surface a warning in Settings. |
| **Low (Correctness)** | `crates/core/src/usage.rs:144` | `num()` accepts `"NaN"` / `"inf"` via `as_str()?.parse::<f64>()`, which can propagate `NaN` into `Window::used` and UI percentages. | Filter `.filter(|x| x.is_finite())` inside `num()`. |
| **Low (Correctness)** | `crates/compose/src/glass.rs:141` | Rim `CornerRadius` expression `Min(g.r, g.h / 2) - 0.5` can go negative when `g.h < 1.0`. | Wrap in `Max(Min(g.r, g.h / 2) - 0.5, 0)`. |
| **Low (Correctness)** | `crates/core/src/search.rs:116` | `as_url()` TLD check is case-sensitive, hardcoded to 19 TLDs, and rejects ports (`example.com:8080`). | Lowercase host, split off optional `:port`, and broaden/validate TLD syntax. |
| **Low (Correctness)** | `crates/shell/src/app.rs:1886-1906` | `save()` resets all `self.unsaved` flags to `u` if any single file fails to write, causing unnecessary rewrites of succeeded files every 30 s. | Track failed flags individually (`retry.config = true`, etc.). |
| **Low (Correctness)** | `crates/platform/src/notify.rs:42-55` | One vanishing notification ID inside `read()` aborts the entire batch via `?` and triggers up to 5 retries (7.5 s lag) before falling back to `ask()`. | Use `continue` for missing individual rows instead of `?`. |
| **Low (Reliability)** | `crates/platform/src/taskbar.rs:221-228` | `send_out()` kills a timed-out `--strip` child without calling `child.wait()`. | Call `let _ = child.wait();` after `child.kill()`. |
| **Low (Security / Hardening)** | `crates/shell/src/update.rs:113` | Self-updater verifies GitHub's SHA-256 digest, which guards against corruption but not a compromised release pipeline. | Add Ed25519 / minisign signature verification (with embedded public key) in V2. |

---

## 5. Agreed V2 Architecture & Prioritized Task Checklist

### Must-Fix (P0 — bugs, safety & structural debt)
- [x] **Fix crash/UB/security bugs** in Section 4:
  - [x] `tray.rs:163` null check on `WM_COPYDATA` `lParam`
  - [x] `install.rs:143-144` eliminate raw `cmd.exe /C` path interpolation (paths passed via env vars)
  - [x] `install.rs:124` replace 1.5 s sleep with `guard::ended(pid, ...)`
  - [x] `web.rs:47-68` pointer/fragment safety + error on truncation instead of silent `Ok(out)` + `Content-Length` pre-check + unit test
  - [x] `clipboard.rs:78-80` 64 MB size cap in `copy()`
  - [x] `jobs.rs:412-420` release mutex before HTTP fetch, evict entries (`MAX_CACHE=32`), don't cache `""` on error
  - [x] `jobs.rs:99, 112, 413` handle mutex poison gracefully (`unwrap_or_else(|e| e.into_inner())`)
  - [x] `power.rs` cache `powrprof.dll` procs via `OnceLock`, use `*const GUID`, clamp brightness `v.clamp(0.0, 1.0)`
  - [x] `usage.rs:144` filter non-finite floats in `num()` + unit test
  - [x] `glass.rs:141` clamp rim corner radius `>= 0`
  - [x] `app.rs:1886-1906` per-file dirty tracking on save failure
  - [x] `notify.rs:42-55` skip vanished notification IDs instead of aborting batch
  - [x] `keys.rs:265` track `hook_ok()` and log `SetWindowsHookExW` failure
  - [x] `search.rs:116` case-insensitive + port-aware + `localhost` `as_url()` + unit tests
  - [x] `taskbar.rs:226` `wait()` + `break` after `kill()` in `send_out()`
- [x] **Add unit tests for each testable fix** in `smooth-core` / `smooth-platform` (`web::tests::url_parts_rejects_http_and_strips_fragment`, `usage::tests::ignores_non_finite_numbers`, extended `search::tests::urls_and_shortcuts`).
- [ ] **Decompose god-files** in `crates/shell/src/` *(deferred until Rust toolchain is available to verify module visibility/borrows via `cargo check`)*:
  - [ ] Split `app.rs` (1,902 lines) into focused submodules (e.g., `app/mod.rs`, `app/loop.rs`, `app/ticks.rs`, `app/messages.rs`, `app/display.rs`, `app/persistence.rs`).
  - [ ] Split `input.rs` (1,149 lines) by interaction mode (pointer/hover, drag/reorder, keyboard nav, wheel/sliders).

### Clean-Room macOS-Style UI Overhaul (WacOS Licensing Compliance)
> **License note:** `https://github.com/renzyxreal/WacOS` uses a restrictive **Source-Available License** (`build-17+`) that explicitly forbids copying, reusing, or adapting any source code, algorithms, shaders, or assets into another project. Zero WacOS code/assets were copied; all changes below are **100% original clean-room implementations** inside Smooth's own crates (`MIT OR Apache-2.0` for `shapes`/`motion`/`compose`, `GPL-3.0-only` for `shell`).
- [x] `crates/shapes/src/color.rs`: refined macOS-inspired dark obsidian / frosted pearl palettes, semantic colors, and new `rim_bottom`, `rim_edge`, and `highlight` glass tokens.
- [x] `crates/compose/src/glass.rs`: dual-layer glass rim (outer crisp `rim_edge` hairline + inner diagonal top-left specular bevel catchlight), boosted live backdrop vibrancy (`1.75` dark / `1.45` light), and refined multi-falloff ambient + contact shadow.
- [x] `crates/motion/src/lib.rs`: tuned `panel`, `retreat`, and `follow` springs for crisper macOS-style responsiveness.
- [x] `crates/shell/src/views/mod.rs`: concentric macOS corner radius hierarchy (`Menu: 14`, `Carried: 12`, `Tip: 8`, `Widget: 22`, `Panels: 24`).
- [x] `crates/shell/src/views/settings.rs`: macOS System Settings sidebar tint, traffic-light close dot, and colored rounded-square semantic icon badges; removed duplicate right-side close button.
- [x] `crates/shell/src/views/quick.rs`: tighter Control Center geometry (`PAD = 14`, `W = 380`, `14.0` concentric module radius).
- [x] `crates/shell/src/views/bar.rs`, `home.rs`, `start.rs`: refined Dock/pill/Spotlight/Home proportions (`H = 42`, `PILL_H = 44`, `SLOT = 44`, `ICON = 28`, `PAD = 16`).
- [x] `crates/shell/src/views/bar.rs` (macOS Dock & Quiet Metrics pass):
  - [x] Replaced flat `16px` pink active underline bar with centered macOS Dock dots (`4.0px` bright neutral dot for active, `3.0px` faint dot for running, `4.2px` amber dot for alert).
  - [x] Added thin vertical `1px` Dock divider between Start/launcher icon and app icons.
  - [x] Made Disk/RAM/CPU/Network/AI gauges & sparklines monochrome frosted ink (`c.text.alpha(0.76)`) under normal load (`<= 80%`), lighting up amber/red only under elevated load.
  - [x] Redesigned `Pill::Media` into a compact Control Center-style tile (`30×30` squircle artwork with `7.5px` radius + subtle `c.line` border, `12.5/11.0` stacked typography, hairline divider before a calmer neutral sound wave).
  - [x] Quiet monochrome `Pill::Idle` indicator dot (`c.text.alpha(0.55)`).
- [x] `crates/core/src/config.rs`: lowered default frosted glass tint (`DEFAULT_TINT = 0.46`, down from `0.62`), defaulted `Look::accent` to Apple System Blue `"#0a84ff"` (wallpaper-auto remains selectable), and defaulted `Look::album_colour` to `false`.
- [x] `crates/compose/src/painter.rs`: added clean SF Pro -> Inter -> Segoe UI Variable default font fallback chain (preserving the existing `DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES` tabular numerals).

### High-Value V2 Upgrades (P1 — major improvements worth building now)
- [ ] **Cryptographic release verification** (`release.rs`, `update.rs`, `release.yml`): sign `smooth.exe` with an Ed25519 key (e.g. `minisign`) in CI and verify before executing `--version` or swapping.
- [x] **HTTP client pooling** (`platform/src/web.rs`): shared `OnceLock` `WinHttpOpen` session across concurrent requests + HTTPS-only check + `Content-Length` pre-check. *(Remaining: explicit redirect-downgrade policy constant check under Windows SDK.)*
- [x] **Structured, extensible i18n** (`core/src/i18n.rs`): replaced `AtomicBool` Polish toggle with `LangId` enum/table while keeping `set_polish`/`polish`/`tr` backwards-compatible.
- [x] **Diagnostics & crash-reporting UX** (`platform/src/util.rs::log`): rotated local diagnostic log (`smooth.log`, 256 KB max -> `smooth.log.1`), wired into `keys.rs` hook failure reporting.
- [x] **SQLite WAL reliability** (`platform/src/sqlite.rs`): added `sqlite3_busy_timeout(db.0, 50)` for read-only WAL access.
- [ ] **Automated visual regression harness** using existing `smooth --render` command in CI (dark, light, `pl`, `scale=1.5`) so UI regressions are caught on PRs.
- [x] **Keep `windows` crate pinned until dedicated migration PR** (`=0.62.2` preserved untouched).

### Optional / Stretch Ideas (P2 — later)
- [ ] **ARM64 Windows 11 support** (depends on `power.rs` `*const GUID` fix + CI cross-build + updater asset naming).
- [ ] **Plugin / custom island SDK** (JSON/pipe protocol for user-defined bar islands, generalizing the existing "Limits from anywhere" JSON format).
- [ ] **Clipboard history encryption-at-rest option** for sensitive local environments (Windows DPAPI).
- [ ] **Dedicated `smooth --doctor` command** checking hook status, Explorer taskbar state, DB readability, DDC/CI monitors, and `config.toml` validity.
- [ ] **Touch & IME hardening** (explicitly noted as untested in `README.md`).

---

## 6. Setup, Run, Build & Test Commands

Requires **Windows 11 x64**, **Rust 1.90+** (`rustup.rs`), and **Visual Studio C++ Build Tools**.

```powershell
# Fast day-to-day build (no LTO, incremental, near-release speed)
cargo build -p smooth-shell --profile fast

# Run safely alongside the normal Windows taskbar (no keys taken, nothing hidden)
target\fast\smooth.exe --try

# Render a view headlessly for visual inspection (dark, light, Polish, HiDPI)
target\fast\smooth.exe --render home out.png
target\fast\smooth.exe --render home out-light.png light
target\fast\smooth.exe --render home out-pl.png pl
target\fast\smooth.exe --render home out-hi.png scale=1.5

# Pre-commit checks (matches .github/workflows/ci.yml with RUSTFLAGS=-Dwarnings)
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked --keep-going
cargo test --workspace --locked

# Full release build (~3.1 MB single binary)
cargo build --release --locked -p smooth-shell

# Platform probe example
cargo run -p smooth-platform --example probe -- <part>

# Emergency taskbar restore
target\fast\smooth.exe --restore
```

**Environment flags for testing:**
* `SMOOTH_HOME=<dir>` — isolated data folder (lets two instances run side by side).
* `SMOOTH_SCREEN=0,1` — restrict to specific monitor indices.
* `SMOOTH_TEST=1` — hands-off mode (never steals focus or clipboard).

---

## 7. Coding Conventions & Hard Constraints to Preserve

1. **Taskbar recoverability above all else:** write `taskbar.txt` *before* hiding; keep the detached `--guard`/`--watch` watchdog working against `taskkill /F`; never block the UI thread on Explorer.
2. **Zero idle CPU:** sleep in `GetMessageW`; never add polling frames when nothing changes; poll metrics (CPU/memory/network) only when their island is on screen.
3. **Compositor-driven motion:** animate via `Windows.UI.Composition` springs (`Glass` 5-property expression graph); never run manual per-frame animation loops on the UI thread; honor Windows reduced-motion setting.
4. **Pure `core` crate:** anything decidable without Win32 belongs in `crates/core` with unit tests.
5. **No code injection:** never inject DLLs or hooks inside other processes; never modify system files.
6. **Keep `unsafe` contained:** keep `unsafe` inside `platform`, `compose`, and the minimal windowing files of `shell`.
7. **Minimal dependencies:** justify every new crate; keep the single-file binary small (~3 MB) and WARP D2D memory footprint low (~25–37 MB).
8. **Updater compatibility:** preserve the release asset filename (`smooth.exe`) and `--version` output format (`Smooth x.y.z`) so older versions can still self-update to V2.
9. **Formatting:** `rustfmt.toml` sets `max_width = 200` and `use_small_heuristics = "Max"`; CI enforces `RUSTFLAGS="-Dwarnings"`.
10. **Translations:** wrap all UI text in `tr("...")`; English is the key, Polish lives in `crates/core/src/pl.txt`.
11. **Dual-licensing boundary:** keep `motion`, `shapes`, and `compose` free of GPL code (`MIT OR Apache-2.0`).
