# Bar controls and app priorities

## A quieter bar

The greeting and the clock both open Smooth’s Home panel. For people used to clicking the time to see the calendar in Windows, an always-visible greeting can be distracting. **Settings → Bar → Clock and status → Show greeting** hides just the idle greeting. It stays on by default.

![The clock and the greeting are separate ways to open Home](images/bar-before-en.png)

**Clipboard** adds an independent, movable button. It opens the existing searchable clipboard history. The icon shows no copied text, image, code or count. The button is off by default. Enabling it leaves history collection and the Win + V preference unchanged. The four squares next to the apps still open Start.

![The clipboard button now sits between the clock and Start at the same bar width](images/bar-after-en.png)

| Bar settings | Clipboard with sample entries |
| --- | --- |
| ![Text layout, greeting off and Clipboard on](images/bar-settings-en.png) | ![The existing clipboard history with a search field and pinned items](images/bar-clips-en.png) |

Hiding the greeting releases its space, including the gap. A volume change, timer, media session, notification, screenshot or login code can still use the pill. The heading inside Home is unchanged.

![The volume indicator appears while the greeting is hidden](images/bar-volume-en.png)

## Keyboard layout

| Flag | Text | Hide |
| --- | --- | --- |
| ![US flag](images/bar-flag-en.png) | ![English language code](images/bar-text-en.png) | ![The date follows the battery with no empty slot](images/bar-hidden-en.png) |

The flag view draws RU, US and UK flags locally and uses ISO codes for other languages. Text mode always uses the language code. The tooltip and accessible label include the Windows language name. Language and focus events trigger an immediate check. Windows can switch languages inside the same window without notifying Smooth. While the indicator is visible, the existing scheduler also checks the input thread’s language ID every 30 ms. Only a different, nonzero ID updates the label, flag and open tooltip. No new hooks or dependencies are required. Two input methods for the same language can share the same label.

![Light bar with the English language code](images/creative-relab-en-light.png)
![Dark bar with the Russian language flag](images/creative-relab-ru.png)

## Getting an app out of overflow

Right-click an app and choose **Show first on the bar**. This pins the chosen app and moves it to the front, keeping previous pins in their relative order. In the example, Terminal takes the first slot and Explorer moves one place to the right. Paint remains available in overflow.

| Before | After |
| --- | --- |
| ![Terminal is in overflow](images/bar-apps-before-en.png) | ![Terminal is first after Start, ahead of Explorer](images/bar-apps-after-en.png) |

You can also drag from overflow onto the bar. Releasing inside overflow before reaching the bar leaves the order alone. Dragging an unpinned app onto the bar pins only that app. Start menu pinning is unchanged.

<details>
<summary>App context menu</summary>

<img src="images/bar-priority-en.png" width="270" alt="Show first on the bar in the app context menu">

</details>

## Preferences

| Setting | Default and saved behavior |
| --- | --- |
| `bar.show_greeting` | Defaults to `true`. Only the idle bar greeting is affected. |
| `bar.order` | The optional `"clipboard"` entry starts after `"pill"` when enabled. It can be moved. |
| `bar.keyboard_indicator` | `flag` by default, with `text` and `hidden` available. |
| `bar.pins` | Keeps the selected apps in order across restarts. |

Older profiles load with defaults for the new settings. Back up the profile before downgrading to a build that does not recognize `"clipboard"` in the island list.

## Verification

Windows x64, Rust 1.95.0 GNU. Formatting and compilation passed. The workspace suite passed 289 tests with 3 ignored. Clippy completed with the two existing event-handler warnings (`nonminimal_bool` and `collapsible_match`). The layout fix preserved the installed profile byte for byte. Tests exercise actual rendered controls, saved settings, narrow screens, top and bottom bars, and app priority.

```text
cargo fmt --all -- --check
cargo test --workspace --locked --profile fast
cargo build -p smooth-shell --locked --profile fast
cargo clippy --workspace --all-targets --locked --profile fast
```

All screenshots use Smooth’s offscreen renderer and demo data. To reproduce them from a build directory, run the following commands.

```text
smooth --render bar-idle before.png en layout=en scale=2
smooth --render bar-idle after.png en layout=en no-greeting clipboard scale=2
smooth --render settings-bar settings.png light en layout=en indicator=text no-greeting clipboard scale=1.5
smooth --render clips-demo clipboard.png en scale=1.5
smooth --render bar-volume volume.png en layout=en no-greeting clipboard scale=2
smooth --render status text.png en layout=en indicator=text scale=2
smooth --render apps-before overflow.png en scale=2
smooth --render apps-after promoted.png en scale=2
smooth --render apps-menu menu.png en scale=2
```

A separate Windows test switched RU and EN 96 times on a single hidden window with the same input thread. The test routed the lookup to that window and checked the status surface, tooltip and rendered pixels in flag and text modes. All 48 changes with simulated notifications and all 48 without notifications were reflected. These results cover the test window, not physical key-to-screen latency.

To check manually, keep a text editor focused, switch RU → EN → RU without changing windows and compare both the indicator and tooltip with Windows. Repeat in text mode. Hide the indicator, change languages, then show it again. It should immediately match the active layout.

Hands-on checks remain for live pointer drags, foreground layout changes across apps, mixed-DPI displays, elevated windows, old consoles and TSF/IME profiles. Escape cancellation after dragging onto the bar is a follow-up.
