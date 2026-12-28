## Smooth 简体中文定制版

[下载最新中文版 Smooth-ZH.exe](https://github.com/sev7eny/smooth/releases/latest/download/Smooth-ZH.exe) · [版本说明](https://github.com/sev7eny/smooth/releases/latest) · Windows 11 x64

本版合并了 [fursonek/smooth v0.6.0](https://github.com/fursonek/smooth/releases/tag/v0.6.0)，支持简体中文、繁体中文等 16 种语言，改进了中文输入、剪贴板、显示桌面和托盘菜单。原有输入法切换、分屏组合预览、消息提醒、AI 多账号额度、订阅日历、服务图标、柔和阴影和私有配置同步都保留。

升级时先退出旧版，再用新版 `Smooth-ZH.exe` 替换原文件。程序会识别旧版的简体中文设置、订阅日期和悬浮栏布局。需要显示桌面按钮时，在 **设置 → 悬浮栏** 中开启。切换输入法仍使用快捷设置面板底部的键盘按钮。

### 配置管理与跨电脑同步

打开 **设置 → 配置管理**。首次使用 GitHub 同步时，在两台电脑上安装带 [Git Credential Manager](https://github.com/git-ecosystem/git-credential-manager) 的 [Git for Windows](https://gitforwindows.org/)，并登录同一个 GitHub 账号。如果还没有登录，可以在终端中运行 `git credential-manager github login`。离线导入和导出无需安装 Git。

1. 在原电脑点击 **连接 GitHub**，核对显示的账号和仓库，再点 **上传 → 确认上传**。首次上传会创建本人账号下的私有仓库 `smooth-config`，配置文件名为 `config.toml`。
2. 在另一台电脑启动同版 Smooth，打开 **配置管理 → 连接 GitHub → 下载 → 应用配置**。已有配置会自动备份。需要撤销时选择 **上一份配置 → 恢复**。
3. 同步由手动操作触发。下次在另一台电脑更改设置前先下载，改完再上传。如果云端版本在上次同步后改变，请先下载核对。两边都改过时先导出本机副本，避免丢失修改。同步按整份配置替换。

离线迁移时点击 **导出** 保存 TOML 文件，再在另一台电脑点击 **导入**。也可选择旧版自动生成的完整 `config.toml`。请只导入可信来源的文件。

配置包含界面、应用固定顺序、快捷键、天气位置、账号显示偏好与订阅日期，可能包含应用路径等个人信息。请保持仓库私有。同步使用 GitHub 的 [Contents API](https://docs.github.com/en/rest/repos/contents) 并保留 Git 版本历史。登录凭据、剪贴板、私人日历地址、自定义额度来源及对应账号配置、自选图标文件和开机启动状态不会迁移。Tripo、Antigravity 与 Magpie 仍需在各台电脑分别登录或配置。

### 在 Windows 11 x64 上构建

安装 Rust 和 Visual Studio C++ 构建工具。在仓库根目录用 PowerShell 运行以下命令。

```powershell
.\build-zh.ps1
.\target\release\smooth.exe --try
```

本机使用 Rust GNU 工具链时，GNU `dlltool` 和 `ld` 无法读取含中文的目标文件路径。源码、测试和程序仍使用中文项目目录。构建时把 `CARGO_TARGET_DIR` 指向临时工作区的纯 ASCII 路径，让 `windres` 在该目录读取 `crates/shell/res` 中的图标和清单。仅映射目录名无效，链接器会还原实际路径。

开发时可在源码目录用 `node --test crates/shell/src/tripo.test.mjs` 离线检查积分读取逻辑。

试用模式保留系统任务栏。退出后直接运行 `smooth.exe` 可使用完整模式，`smooth.exe --quit` 可退出。设置中选择 **常规 → 语言 → 简体中文**。本地设置和剪贴板历史位于 `%LOCALAPPDATA%\Smooth`。安装上游官方更新会替换定制程序。

### AI 额度

在 **设置 → AI 额度** 启用数据源，选择在悬浮栏、详情面板显示或隐藏。点击组件查看积分、分项额度和本地重置时间。

- **Claude** 在 **设置 → AI 额度 → 数据来源** 选 **应用**，即可读取本机 Claude 桌面应用保存的额度记录。首次使用时先登录桌面应用并等待记录生成。Smooth 无需登录 Claude 或填写 API Key。选择 **Claude Code** 才会配置状态栏。旧版没有该选项时，升级后默认关闭。
- **Tripo Studio 国内站** 在 Windows 上使用已登录 [国内站](https://studio.tripo3d.com/) 的 Ego 浏览器。启用后，点刷新图标读取积分，也可以打开每小时自动刷新。程序核对网页顶部与「我的积分」里的余额，单独显示积分数。刷新失败会标记上次读数。`%LOCALAPPDATA%\Smooth` 下的 `tripo-cn.json` 缓存余额和更新时间，`tripo-expiry.json` 记录下一批到期的积分数量、到期时间和已提醒的期限。开启额度提醒后，进入到期前 72 小时会提醒一次。仅使用「我的积分」中明确标注的日期。网页登录失效时需在 Ego 中重新登录。
- **订阅到期时间** 可选「月订阅」或「年订阅」并填写开始日期。按一个自然月或年计算，不推定续费。目标月没有同一天时取最后一天。选择「到期日」可直接指定，保留之前填过的到期日。支持 `YYYY-MM-DD` 和 `YYYY-MM-DD HH:MM`，使用本地时间，只填日期时当天有效。回车保存，Esc 撤销，清空后回车移除。各 Codex 账号独立填写，Antigravity 的两个模型组共用一个日期。Tripo 只跟随 Ego 当前登录的一个国内站账号，换号后请刷新积分并更新日期。
- **Antigravity** 使用已登录的 `agy.exe usage --json` 查询当前账号，按 Gemini 和 Claude/GPT 分组。两个模型组都设为在悬浮栏显示时，共用一个图标，外环和左侧百分比对应 Gemini，内环和右侧百分比对应 Claude/GPT。悬停查看名称，点开查看分项和重置时间。正常约每五分钟查询一次，失败会自动重试。启用后，程序在运行时按 Windows `PATH` 顺序查找本地绝对目录中的 `agy.exe`。请先用 `Get-Command agy.exe` 确认程序来源。也可将环境变量 `SMOOTH_AGY_EXE` 设为可信 `agy.exe` 的绝对路径，重启 Smooth 后生效。指定的路径无效时不会改用其他程序。
- **Magpie** 读取本机 `~/.config/magpie/quotas.json` 中的 Codex 订阅快照，按账号分开显示。没有可用快照时，可启用 Codex 自带的本机会话读取功能。
- Tripo 使用[国内站图标](https://studio.tripo3d.com/logo-48x48.png)，悬浮栏及详情共用同一份静态资源。Skydive 使用本机安装包内的独立图标。
- 运行时从本机安装的 Codex 和 Antigravity 读取图标。找不到时显示首字母。构建不需要安装这两个应用，生成的 EXE 不嵌入它们的图标或 CLI 路径。
- 测试命令为 `cargo test --workspace --locked --profile fast`。

### 上游项目说明

<p align="center"><img src="docs/images/banner.webp" width="100%" alt="The bar over three wallpapers: its glass takes their colours while the pill shows music, a message and the volume"></p>
<h1 align="center">Smooth</h1>
<p align="center">A shell for Windows 11: a floating bar of glass islands, and one pill that grows into whatever you need.</p>
<p align="center"><a href="https://github.com/fursonek/smooth/releases/latest">Download</a> · <a href="https://discord.gg/ypYdthMUR6">Discord</a> · <a href="CHANGELOG.md">What is new</a></p>

![Dark theme: quick settings, home panel and Start above the bar](docs/images/dark.jpg)

Smooth takes the place of the taskbar, the Start menu, Alt+Tab and the quick settings. It is one native program
written in Rust, drawn by the compositor that Windows itself uses. No browser engine, no background service, no account.

> **State: 0.6, early.** It runs, and it is careful with your taskbar, but it is young, so expect
> rough edges. `smooth --try` starts it next to the normal taskbar and changes nothing.

<p align="center"><a href="https://discord.gg/ypYdthMUR6"><img src="docs/images/discord.webp" width="100%" alt="Join us on Discord: get help, show your desktop, talk to the people who build it"></a></p>

## What it does

**The bar** has one island per thing: apps, date and weather, memory, processor, disks, network, AI plan limits, GitHub
activity, screen time, wallpaper. Drag islands and apps to reorder them. Icons grow under the pointer, windows show live
previews that can be dragged to where the window should go, a program that wants you turns amber. It appears on every
screen, at the bottom or at the top, and always in the middle, whatever is on it. It can hide by itself, always or only
while a window reaches it: touch the edge of the screen and it comes out from under the pointer, spreading to both
sides.

Hover over a player on the bar to play, pause or skip tracks from its window preview. Smooth shows the controls the
player offers to Windows when it can match the app to a single media session. Turn off *Settings → Home panel → Music*
to hide these controls.

**It answers to the touch.** Icons give way when pressed and hop when they open something, until its window is there. Buttons
light up from the point of the click, islands rise to meet the pointer. There is a calm style without the bounces, and
three speeds.

**The pill** in the middle shows what matters now: the music with a live sound wave, a running timer, the next event, a
notification, a volume change, a microphone or camera in use, a login code to copy. Click it and it becomes the home panel:

- player with seeking, timer and focus mode;
- stash: the last things you copied, and files you dropped on the pill, ready to be dragged out again into any program;
- to-do list, notifications, calendar. “Dentist at 3 pm tomorrow” is enough to add an event.

**What you copied** opens with <kbd>Win</kbd>+<kbd>V</kbd>: texts, links, colours, files, and pictures you can actually see.
Type to search, arrows to choose, and <kbd>Enter</kbd> puts it right where you were typing. What you use often can be kept for good.

**A screenshot** flies into the pill and waits there for a few seconds. Drag it straight into a chat or a folder, or point at it for a
closer look and draw on it. If you do nothing, it goes away by itself, and is in the list if you need it later.

![The clipboard list and a screenshot in the pill](docs/images/clipboard.jpg)

**Start and search** open with the Windows key: apps, Steam games, settings, files, sums, a few words with a meaning
of their own (`timer 10`, `yt lo-fi`, `gh rust`), and the web. A right click on an app pins it, runs it as administrator, shows where
its file is, or uninstalls it.

**Alt+Tab** shows live windows. Type to filter, press a number to jump, Delete to close.

**AI plan limits** of all your accounts are one small mark on the bar, a ring for each that empties as the plan is used,
quiet until little is left. A click shows how much of every limit is left, when it starts over, and whether it will last at
this pace. The numbers come from what other programs keep on your computer: [T3 Code](https://github.com/pingdotgg/t3code)
(every account you use in it), the Claude app, Claude Code, Codex, or [any file or address of your own](#limits-from-anywhere).

**Agents.** If you let several of them work in T3 Code, the pill can tell you when one is done, has a question or needs your
permission, and a click opens that thread. Off until you switch it on under *Notifications*.

**Quick settings** hold Wi-Fi, Bluetooth, sound output, a volume for every app, brightness (external monitors too), power
mode, colour picker, night light, and the icons other programs keep in the notification area.

![Light theme: weather, home panel and Start](docs/images/light.jpg)

Colours follow the wallpaper. There is a dark and a light theme, keyboard control everywhere, names and values for screen readers,
and no movement when Windows is told to show no animations.

**Languages:** English, Čeština, Deutsch, Español, Français, Italiano, Magyar, Polski, Português, Tiếng Việt, Türkçe, Русский, 日本語,
简体中文, 繁體中文 and 한국어. Smooth follows the display language of Windows, or the one you choose under *Settings → General*. A better word
or another language is [a small change](CONTRIBUTING.md#languages).

| Keys | |
|---|---|
| <kbd>Win</kbd> or <kbd>Ctrl</kbd>+<kbd>Esc</kbd> | Start and search |
| <kbd>Win</kbd>+<kbd>1</kbd>…<kbd>9</kbd> | that app on the bar; with <kbd>Shift</kbd> a new window |
| <kbd>Win</kbd>+<kbd>A</kbd> | quick settings |
| <kbd>Win</kbd>+<kbd>N</kbd> | notifications in the home panel |
| <kbd>Win</kbd>+<kbd>Ctrl</kbd>+<kbd>V</kbd> | volume of each app, and where the sound goes |
| <kbd>Win</kbd>+<kbd>B</kbd> | focus the first notification-area icon in quick settings. Use the arrows to choose one and <kbd>Shift</kbd>+<kbd>F10</kbd> or the Menu key to open its menu |
| <kbd>Win</kbd>+<kbd>V</kbd> | what you copied; <kbd>Ctrl</kbd>+<kbd>Enter</kbd> copies it without pasting, <kbd>Ctrl</kbd>+<kbd>P</kbd> keeps it, <kbd>Ctrl</kbd>+<kbd>Tab</kbd> shows only pictures, texts or files |
| <kbd>Alt</kbd>+<kbd>Tab</kbd> | windows |
| middle click on an app | new window by default. Turn on *Settings → Bar → Apps → Middle-click to close an app* to close all its windows instead |
| drag a window's preview | move the window there, also to another screen; <kbd>Esc</kbd> puts it back |
| right click | menu; <kbd>Shift</kbd>+right click on a notification-area icon to pin it, unpin it or end its program |

Each of these can be handed back to Windows in the settings.

Turn on *Settings → Bar → Floating panels* to open Start, search, quick settings and other panels above the bar without moving its icons.
If the bar is at the top, panels open below it. Turn the switch off to let the islands expand again.

To show the bar on the main monitor alone, turn off *Settings → Bar → On every screen*. With a bar on every screen, *Open apps* below it chooses
whether each shows all open apps or only those with a window on that screen.

Turn on *Settings → Bar → Islands → Show desktop* for a button in the corner that works like <kbd>Win</kbd>+<kbd>D</kbd>.
Click it to show the desktop and click again to bring your windows back. Drag it along the bar to move it.

To keep a notification-area icon on the bar, open quick settings and choose *Pin icons* beside *In the background*.
You can also use *Settings → Bar → Tray icons*. Pinned icons appear together while their apps are running.
Drag the group to move it. When space runs out, select the count to see the rest in quick settings.

## Your taskbar always comes back

Replacing a part of the system is only acceptable if it can never leave you without one.

- What the taskbar was like is written down **before** it is hidden.
- A second, tiny process waits for the first. When Smooth quits, crashes or is killed, even together with its process tree, that one
  puts the taskbar back. After a crash it also starts Smooth again, unless it had been running for less than a minute.
- No system file is touched, nothing is injected into other programs, no administrator rights are needed.
- If all else fails: `smooth --restore`.

## Getting it

Download `smooth.exe` from the [latest release](https://github.com/fursonek/smooth/releases/latest). It is one file:

```
smooth.exe --try        beside the Windows taskbar, no keys taken
smooth.exe              the real thing
smooth.exe --install    copies it to your programs, with a shortcut
```

The file is not signed, so Windows may warn about it the first time. To build it yourself, get [Rust](https://rustup.rs) and the
Visual Studio C++ build tools, and run `cargo build --release`; the program is then in `target\release`.

`--quit` ends it, and `--uninstall` (or *Installed apps* in Windows) removes it, with everything it added elsewhere. Settings, to-dos and the rest live in
`%LOCALAPPDATA%\Smooth`; `config.toml` can be edited by hand. They are only deleted if you say so.

Needs Windows 11 on x64. So far it has run on one build of Windows, 26300.

**Updates** come from inside. When there is a new version, the pill says so; a click shows what is new, and *Update now* brings
it. Smooth is back within a second or two, with the timer still running. If the new version does not start, the old one takes its place
again. Nothing is installed without that click, and *Settings → About* has a switch to stop looking.

## What it costs

Release build, Ryzen 7 9800X3D, Radeon RX 7900 XTX, Windows 11 build 26300, December 2026:

| | |
|---|---|
| Program file | 4.2 MB, nothing beside it |
| From starting it to seeing the bar | 120–150 ms |
| Private memory, one 1080p screen | 25 MB; 36 MB after Start has shown its apps |
| Private memory, three screens | 37 MB |
| Processor while nothing is touched | 0.4–0.9 % of one core (of sixteen), with the memory, processor and disk islands on |
| The guard process | under 1 MB |

The interface sleeps between events, and the compositor moves things at the refresh rate of each screen without it. Processor
time at rest comes from reading the load for the islands every two seconds, and from the sound wave while music plays.

## Privacy

There is no telemetry and no account. One thing is on from the start, and can be switched off under *Settings → About*: a few times a
day Smooth asks GitHub whether there is a new version. GitHub sees what it sees of every visitor, an address and the name of the program. Everything
else talks to the network only once you switch it on:

| | |
|---|---|
| New versions | nothing about you or your computer, to [GitHub](https://github.com/fursonek/smooth/releases) |
| Weather | what you type to find your town, then its coordinates, to [Open-Meteo](https://open-meteo.com) |
| GitHub activity | your public contributions page, once you enter a user name |
| Calendars | the `.ics` addresses you add |
| AI plan limits | the `https://` addresses you add, if any |

Login codes are found by looking at notifications on your computer, stay there, and are never written to the disk unless you
pin one. The clipboard list, pictures included, is a folder on your computer and nothing else. It can be switched off, and
leaves out what password managers mark as private. AI plan limits come from files T3 Code, the Claude app and Codex keep on
your computer and from the status line of Claude Code, which you can connect and disconnect in the settings; Smooth never
signs in anywhere for them. The pictures of people in notifications come from the list of notifications Windows keeps, which
is only read while the home panel, the pill or login codes need it.

## Limits from anywhere

*Settings → AI limits → Something else* takes the path of a JSON file or an `https://` address. Whatever can write this
can put a limit on the bar:

```json
{
  "name": "Budget",
  "windows": [{ "label": "Tokens", "used": 40, "of": 200, "resets_at": "2027-02-01", "minutes": 43200 }]
}
```

`used` is a percentage unless there is an `of`. `resets_at` is a date or Unix seconds, `minutes` is how long the limit runs; both
may be left out. For several accounts, give a list of these, or `{"accounts": [...]}`. The file is read again every few minutes.

## Known limits

- Virtual desktops and Win+Tab stay with Windows.
- Night light and casting have no public interface, so those tiles open the page Windows has for them.
- While a program that runs as administrator is in front, Windows keeps its keys from normal programs, so the Windows key and
  Alt+Tab behave as usual there.
- Some parts have only been tested with made-up data, because the computer they were written on does not have the hardware:
  battery, laptop brightness, joining a Wi-Fi network.
- Not tried at all: touch screens, input method editors, games in exclusive full screen, ARM64.

## The code

| | |
|---|---|
| [`crates/motion`](crates/motion) | springs that can be interrupted at any moment |
| [`crates/shapes`](crates/shapes) | colours, palettes from a wallpaper, rectangles |
| [`crates/compose`](crates/compose) | glass, shadows, text and springs on the Windows compositor |
| [`crates/core`](crates/core) | everything decided without asking Windows; fully unit-tested |
| [`crates/platform`](crates/platform) | windows, sound, media, notifications, network, taskbar |
| [`crates/shell`](crates/shell) | the program |

[docs/DESIGN.md](docs/DESIGN.md) explains how it works and why. [CONTRIBUTING.md](CONTRIBUTING.md) says how to change it.
The film and the banner above are code too: see [`film`](film).

## Licence

The program is free software under the [GNU GPL, version 3](LICENSE). `motion`, `shapes` and `compose` can be used in anything, under
MIT or Apache 2.0. Weather data by [Open-Meteo](https://open-meteo.com), CC BY 4.0.

Smooth is an independent project, not affiliated with or endorsed by Microsoft. Windows is a trademark of Microsoft.
