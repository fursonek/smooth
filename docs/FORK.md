# Plugin islands for Smooth — fork overview

This repository is a fork of [Smooth](https://github.com/fursonek/smooth) 0.7.1 (`0b93af7`) that lets ordinary programs add **islands of their own** to the bar.

A plugin is a separate process — Python, PowerShell, a compiled `.exe`, anything that can read stdin and write stdout. It sends a small JSON face and Smooth draws it natively: the same glass, bar zones, panels, charts, click handling and settings as the built-in islands. The plugin decides what to show; Smooth never embeds an interpreter and only starts the command named in `plugin.toml`.

The plugin runtime comes from [PR #341 by @Alby7503](https://github.com/fursonek/smooth/pull/341), ported to current `main` (Smooth 0.7.1), with optional additions that can be adopted separately.

## Why

The built-in islands cover the system: clock, weather, meters, media, notifications. Everything else — a weather radar, a list of pull requests waiting for review, a mini PC cooling controller, a habit counter, a status of your own service — had no place on the bar unless somebody changed Smooth's Rust code.

With plugins a program you already trust can put a compact face and a clickable panel on the bar without rebuilding Smooth.

![Five plugin islands on the Smooth bar](images/plugins/bar.png)

*Five islands from one `monitor.py` script: CPU and RAM with rings and history charts, disk, timer and clock.*

| | |
|---|---|
| ![CPU panel with a chart and buttons](images/plugins/panel-cpu.png) | ![Counter panel from the tutorial example](images/plugins/panel-counter.png) |
| A panel opened by clicking an island: a chart, values and buttons. | A minimal panel with clickable rows. |
| ![Plugins section in the settings](images/plugins/settings.png) | |
| Each island gets its own place on the bar under *Settings → Islands → Plugins*. | |

These pictures were rendered by Smooth itself from the example scripts in `python/`; they are not mock-ups.

## What is included

### Port of PR #341 to Smooth 0.7.1

- The original persistent JSON-lines stream stays the default: one JSON object per line on stdout, `{"click": ...}` on stdin, panels with `title`/`sub`/`url`/`id`, charts, clicks on an island without a panel.
- Works with the current bar: all three zones (left, middle, right), upright bars at the left and right edges, per-screen placement, accessibility names and IDs, and the existing interface translations.
- Plugins are off by default. Importing settings from another profile cannot switch on an executable that is not already enabled locally.
- Each plugin lives in its own folder under `%LOCALAPPDATA%\Smooth\plugins` (or `SMOOTH_HOME\plugins`) and has a `plugin.toml`.

### Optional additions

Every addition below is opt-in through `plugin.toml` or the manifest, so a plugin written for PR #341 keeps working unchanged.

1. **One-shot refresh.** Set `refresh_seconds = 300` (30–86400 seconds) and Smooth runs the program on demand: sends `{}` or a click, reads one reply, waits for a clean exit and keeps the result. `refresh_seconds = 0` shows the first reply and runs again only on clicks. Without the field the plugin is a normal persistent stream. Hidden islands defer automatic runs; a second click while the same plugin is running is ignored; a failure or timeout leaves a *Start again* button on the panel.
2. **Visibility notifications.** A stream with `visibility = true` receives `{"visible":true}` or `{"visible":false}` on layout changes and can pause expensive work.
3. **Cheaper rendering options.** `compact` adds a short label for upright bars (up to 8 characters), `ring` draws a native progress ring from 0 to 1. Charts already existed in #341.
4. **Shared group.** One trusted program can declare up to 16 independently placed islands with `[[islands]]` entries (`id`, `name`, `every`). Smooth batches due visible islands as `{"update":["cpu","ram"]}` and sends clicks as `{"island":"cpu","click":"pause"}`. Replies look like `{"seq":1,"updates":{"cpu":{...},"ram":{...}}}`. Smooth accepts only enabled members of the sending group, updates changed faces only and keeps one process per plugin folder; when the last island is switched off, the process ends.

An exception inside one view is caught by the Python helper: the affected island shows the error with a retry button while its neighbours keep working.

### Python is optional

`python/smooth_plugin.py` is a small dependency-free helper around the protocol: `Island`, `Group`, `snapshot`, `serve`. Python 3.11+ is enough, no `pip install` is needed.

- `python/main.py` — a tutorial file with a clock, a counter and a hello island.
- `python/monitor.py` — a five-island example using real Windows counters, history charts, a timer and clicks.
- `python/README.md` — full Russian guide: first island, clicks, modes, error handling, a ready prompt for an AI assistant.
- `python/new_island.py` / `python/new_island.cmd` — installs a script into your Smooth profile and builds `plugin.toml` for you.
- `python/workshop.py`, `python/preview.cmd`, `python/try.cmd` — optional local PNG preview and test helpers for development.

Smooth itself contains no Python: a native `.exe` or a PowerShell script speaks the same protocol and does not need Python at all.

## Build and run

Requirements: Windows 11, [Rust](https://rustup.rs) 1.90 or newer, and the Visual Studio C++ build tools with Windows SDK.

```powershell
cargo build --locked --release --bin smooth
.\target\release\smooth.exe --try
```

`--try` is Smooth's own mode: the bar starts beside the Windows taskbar, hides nothing and takes no keys. For everyday use run `smooth.exe` without `--try`.

To try the fork without touching your installed Smooth and its settings, give it a separate profile:

```powershell
$env:SMOOTH_HOME = "$PWD\test-home"
.\target\release\smooth.exe --try
```

The same build can be made quicker with `cargo build -p smooth-shell --profile fast` and then lives in `target\fast\smooth.exe`. The `python/` helper scripts find `out\`, `target\release\`, `target\fast\` or `target\debug\smooth.exe` automatically.

## Create your first island

1. Install the tutorial plugin into your profile (PowerShell, from the repository root):

   ```powershell
   python -B -S python\new_island.py demo
   ```

   This creates `%LOCALAPPDATA%\Smooth\plugins\demo` with `main.py`, `smooth_plugin.py` and a generated `plugin.toml`. With `SMOOTH_HOME` set, the folder is `%SMOOTH_HOME%\plugins\demo`. To install the five-island example instead: `python -B -S python\new_island.py monitor monitor.py`.

2. Start or restart Smooth. Open **Settings → Islands**, scroll to **Plugins** at the bottom and choose **Left**, **Middle** or **Right** for each island of the plugin (or **Off** to hide it). The island appears on the bar immediately; click it to open its panel.

3. Edit `main.py` right in the plugin folder (the command prints the path). Add your own handler above `app.run()`:

   ```python
   @app.island("Погода", every=300)
   def weather(click):
       item = Island("+21°", icon="☀", compact="+21°")
       item.row("Москва", "Ясно, ветер 2 м/с", id="refresh")
       return item
   ```

   `click is None` means a scheduled refresh or the first show; `click == "refresh"` is a click on that row; `click == ""` is a click on an island without rows.

4. If you added, removed or renamed islands, run `python -B -S python\new_island.py demo` again: it rebuilds `plugin.toml` and keeps your `main.py`. Then restart Smooth. `--force` replaces `main.py` with the template from `python/`.

A plugin without Python is just a `plugin.toml` and a program:

```toml
name = "Downloads"
about = "How many files wait in Downloads"
command = ["powershell", "-NoProfile", "-File", "main.ps1"]
refresh_seconds = 300
```

The program prints one JSON line per run, for example `{"icon":"\ue896","text":"4 files"}`. The full protocol is in the [Plugins section of the README](../README.md#plugins).

## Modes at a glance

| `plugin.toml` | Behaviour |
|---|---|
| no `refresh_seconds` | Persistent JSON-lines stream (PR #341 behaviour). |
| `refresh_seconds = 300` | One-shot run on first show, on clicks and every 300 seconds; allowed range 30–86400. |
| `refresh_seconds = 0` | One-shot run on first show and on clicks only. |
| `visibility = true` | Persistent stream additionally receives visibility changes. |
| `[[islands]]` | 1–16 islands in one shared process; `id`, `name`, `every`. |

## Limits and honest notes

- **Experimental fork, not upstream.** The plugin format is not frozen by Smooth's author; treat the manifest and protocol as a proposal that can still change.
- **Not a sandbox.** A plugin runs with your Windows user rights and can do whatever you can. Enable only code you trust; plugins are off by default.
- **Shared group trade-offs.** Members share one process: a slow callback delays its neighbours, and a crash loses the in-memory state of the whole group. Keep long network calls out of handlers or use short timeouts.
- **No embedded Python.** Python plugins need Python installed; `-B -S` avoids writing `.pyc` and loading `site`. Remove `-S` in `command` if a plugin needs third-party packages from its environment.
- **Measurements cover child processes after startup**, not the complete desktop UI or PNG rendering. See [PLUGIN-COST.md](PLUGIN-COST.md) for the methodology and raw numbers.

## Tests and measurements

- `cargo fmt --all -- --check` and `cargo clippy --workspace --locked --all-targets` pass without warnings.
- `cargo test --workspace --locked`: 797 passed, 10 ignored by default; the ignored Python integration tests (`python_snapshot_round_trip`, `shared_python_round_trip`) pass when run explicitly with `--ignored`.
- `python -B -S python/test_plugin.py`: 7 tests pass.
- Five idle Python 3.13 helpers used 34.63 MiB of private memory in total, against 3.86 MiB for five small Rust helpers. A one-shot Python plugin replied in a median of 93.1 ms over seven runs.
- Five working islands with real Windows counters, charts, a timer and a clock: one Python process averaged 8.33 MiB of private memory over 65 seconds, against 42.06 MiB for five copies of the same script. That is about 80% less memory for that scenario.
- A built `smooth.exe` was started with `--try` in a separate profile with the tutorial plugin enabled: the panel started and launched the Python plugin process.

## Project layout

| Path | What is there |
|---|---|
| `crates/core/src/plugins.rs` | Manifests, faces, shared-group expansion and reply filtering: pure logic with tests. |
| `crates/platform/src/plugins.rs` | Process start, Job Objects, pipes and one-shot snapshots. |
| `crates/shell/src/plugins.rs` | Which plugins run, timers, batching, clicks, visibility and integration tests. |
| `crates/shell/src/views/settings.rs`, `bar.rs`, `widgets.rs`, `uia.rs` | Settings, rendering and accessibility for plugin islands. |
| `python/` | Optional Python helper, examples, installer, preview tool and tests. |
| `docs/DESIGN.md` | Upstream architecture notes plus the Plugins section. |
| `docs/PLUGIN-COST.md` | Measurement scripts and results. |

## Credits and licence

- [Smooth](https://github.com/fursonek/smooth) by fursonek and contributors — GNU GPL v3.0; `motion`, `shapes` and `compose` crates are MIT or Apache-2.0.
- Plugin runtime, original protocol and rendering — [PR #341](https://github.com/fursonek/smooth/pull/341) by [@Alby7503](https://github.com/Alby7503).
- This fork: port to Smooth 0.7.1, optional one-shot/visibility/shared-group additions, Python helper and examples.
