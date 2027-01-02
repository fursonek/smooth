<p align="center"><img src="docs/images/banner.webp" width="100%" alt="The bar over three wallpapers: its glass takes their colours while the pill shows music, a message and the volume"></p>
<h1 align="center">The Uni Launcher taskbar</h1>
<p align="center">A shell for Windows 11: a floating bar of glass islands, and one pill that grows into whatever you need.</p>
<p align="center"><a href="https://github.com/Corelocked/smooth/releases/latest">Download</a> · <a href="https://github.com/fursonek/smooth">The original Smooth</a> · <a href="CHANGELOG.md">What is new</a></p>

> **This is an unofficial version of [Smooth](https://github.com/fursonek/smooth)**, with the additions below. It is not made or supported by the
> authors of Smooth, BatteryHub or WinRust, so please report problems [here](https://github.com/Corelocked/smooth) and not to them.

It is the taskbar of [Uni Launcher](https://github.com/Corelocked/UNI-LAUNCHER), whose setup file brings it along, so on your screen it has that name and
logo. It also works without the launcher. This page calls it Smooth, like its files and folders.

## What this version adds

- **Batteries of wireless devices.** The drivers of [BatteryHub](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor) are built in, so mice, keyboards,
  headsets and controllers with a 2.4 GHz receiver show their charge, not only Bluetooth devices. BatteryHub itself is not needed. Which devices work
  depends on [its drivers](crates/drivers). Devices they do not know are asked with the drivers of [Battery Hub](crates/drivers-more), another program.
- **A pill for the batteries.** Up to six devices, each with a ring and its percentage. A green ring with a bolt is charging, for devices that
  report it. Switch it on under *Settings → Islands → On the bar → Batteries of devices*.
- **Windows in the settings.** The settings open with pages about Windows itself: display, sound, network, Bluetooth, power, storage, installed
  apps, wallpaper and games. A new resolution goes back by itself after 15 seconds unless you keep it. What the pages cannot change yet opens in the
  settings of WinRust or Windows with a click. The pages about Smooth are below them.
- **Wallpaper Engine.** If you have it from Steam, *Settings → Wallpaper* shows your wallpapers and switches, pauses and mutes them.
- **Borderless windows.** *Settings → Games* takes the frame off the window of a game and lets it fill the screen, once or each time it starts. It lists the
  games that are open; one it does not know can be added there.
- **Small windows on the whole screen.** Win+Shift+Z shows the window in front as large as the screen, with an edge-following filter or with square
  pixels for old games. The mouse goes on working. It is the scaling part of programs such as Lossless Scaling, without made-up frames.
- **Small videos.** A video in a browser window behind others plays on in a small view with Smooth's look, at the bottom left of the screen. Click it
  to go there, drag it, or scroll to resize it. Protected videos stay black. *Settings → Islands* switches it off and has its place and size.
  It snaps into the nearest corner when you let go.
- **Downloads.** Files come through Smooth instead of the browser, in several parts at once. You can close the browser, and after a restart they go on
  where they were. They show in the pill and in Start. [How to connect your browser](#downloads).
- **Torrents.** `.torrent` files and magnet links, with the same list and the same pill. [What is done to keep that safe](#torrents).
- **Your Discord call.** The bar shows who is in the call with you, who talks, and who is muted or deafened, without opening Discord.
  [How to connect it](#discord).
- **Spotify without its app.** Your playlists, liked songs, albums and the search are in the pill, and play there. You need Spotify Premium.
  [How to connect it](#spotify).
- **Updates.** One list of what is new for Windows and, as far as `winget` knows them, for your apps. You choose what is installed.
- **Security.** Shows whether the virus scanner, the firewall and the rest are on, looks for viruses, and switches the firewall on if it is off. It
  switches no protection off.
- **Addresses.** *Settings → Network* has the IP address, the DNS servers and the proxy.
- **Memory and programs of Windows.** *Settings → Power and speed* clears the file cache when memory runs short, and keeps the Start menu, search,
  widgets and "Resume" of Windows from starting. All of it is off until you switch it on, and can be undone there.
- **Quiet background programs.** *Settings → Power and speed* gives programs with all windows minimised Windows' efficiency mode.
- **Smaller folders.** *Settings → Storage* has Windows compress the files of a game or another folder, and undoes it. Games read them as before.
- **WinRust.** If you have [WinRust](https://github.com/HuhDept/WinRust) installed, Smooth searches files with it and opens its Settings for the pages
  it has. If it is missing, the setup file asks whether to fetch it from its own page. It installs its file search, Task Manager,
  Settings, Shortcuts, disk analysis, photo viewer and file manager, but not its taskbar. WinRust keeps itself up to date.
  *Settings → WinRust* has the switch, and the settings of WinRust that can be changed from here: how it looks, the folders its search
  leaves out and its Task Manager. *Look like Smooth* gives its programs Smooth's colours, font and corners, and puts their own back when switched off. The others open in its own Settings with a click.
- **Antigravity's limits.** Next to those of Claude and Codex, once you switch on *Settings → AI limits → Ask Antigravity for its limits*. It needs Google's
  `agy`, installed and signed in. [More about it](#limits-from-anywhere).

Everything else is Smooth 0.7.2, and the rest of this page is about both.

![Dark theme: quick settings, home panel and Start above the bar](docs/images/dark.jpg)

Smooth takes the place of the taskbar, the Start menu, Alt+Tab and the quick settings. It is one native program
written in Rust, drawn by the compositor that Windows itself uses. No browser engine, except for the one of Windows while
Spotify plays, no background service, no account.

> **State: 0.7, early.** It runs, and it is careful with your taskbar, but it is young, so expect
> rough edges. `smooth --try` starts it next to the normal taskbar and changes nothing.

## What it does

**The bar** has one island per thing: apps, date and weather, memory, processor, graphics card, disks, network, AI plan
limits, GitHub activity, screen time, wallpaper. Drag islands and apps to reorder them, within the middle of the bar or to one of its
ends, or put them all on one strip of glass from side to side. Icons grow under the pointer, windows show live previews
that can be dragged to where the window should go, a program that wants you turns amber. It appears on every screen, at
the bottom, at the top or upright at one of the sides. It can hide by itself, always or only while a window reaches it:
touch the edge of the screen and it comes out from under the pointer, spreading to both sides. If you like, it also comes out
when a program wants you.

Hover over a player on the bar to play, pause or skip tracks from its window preview. Smooth shows the controls the
player offers to Windows when it can match the app to a single media session. Turn off *Settings → Home panel → Music*
to hide these controls.

**It answers to the touch.** Icons give way when pressed and hop when they open something, until its window is there. Buttons
light up from the point of the click, islands rise to meet the pointer. There is a calm style without the bounces, and
three speeds.

**The pill** in the middle shows what matters now: the music with a live sound wave, a running timer, the next event, a
notification, a volume change, a microphone or camera in use, a login code to copy. Click it and it becomes the home panel:

- player with seeking, a volume of its own and, if you switch them on, the words of the song; timer, stopwatch and focus mode;
- stash: the last things you copied, and files you dropped on the pill, ready to be dragged out again into any program;
- to-do list, notifications, calendar. “Dentist at 3 pm tomorrow” is enough to add an event. The pill can remind you a few
  minutes before one, and when it is a video call, a click joins it. The days of a second calendar can stand below those of the
  month: the Persian, Islamic or Hebrew one, or the lunar one of China, Vietnam or Korea. The first three can also count the months.

**What you copied** opens with <kbd>Win</kbd>+<kbd>V</kbd>: texts, links, colours, files, and pictures you can actually see.
Type to search, arrows to choose, and <kbd>Enter</kbd> puts it right where you were typing. What you use often can be kept for good.
The text in a picture can be copied, and a link becomes a QR code for your phone. How many things stay, and for how long, is up to you.

**A screenshot** flies into the pill and waits there for a few seconds. Drag it straight into a chat or a folder, or point at it for a
closer look and draw on it. If you do nothing, it goes away by itself, and is in the list if you need it later.
A finished download can wait there in the same way, if you switch that on under *Settings → Notifications*.

![The clipboard list and a screenshot in the pill](docs/images/clipboard.jpg)

**Start and search** open with the Windows key: apps, Steam games, programs on your desktop, settings, the tools of Windows such as
the Device Manager, files, sums (`today + 90` too), a few words with a meaning of their own (`timer 10`, `yt lo-fi`, `gh rust`), and the web. A right click on an app pins it, runs it as administrator, shows where
its file is, or uninstalls it. One slip of the fingers does no harm, nor does Russian typed on the English layout or the other way round.
What you chose for the same letters before comes first. Pinned apps can be dragged into order, and onto one another to make a folder.
Below them are all apps, as tiles or as a list with letters. Start opens out of the pill, at its button or in the middle of the screen, and the web is
searched with the engine you like, or with an address of your own.
Files come from the index of Windows, or from that of [Everything](https://www.voidtools.com) or [WinRust](https://github.com/HuhDept/WinRust). Where the settings of
WinRust are installed, they open for the pages they have. *Settings → WinRust* has a switch for it.

**Alt+Tab** shows live windows. Type to filter, press a number to jump, Delete or Ctrl+W to close.

**On a touch screen** a tap is a click, a finger that rests opens the menu, and lists scroll with it and go on when they are pushed.
Tapping a text field calls the keyboard of Windows, and the bar and its panels move above it.

**AI plan limits** of all your accounts are one small mark on the bar, a ring for each that empties as the plan is used,
quiet until little is left. A click shows how much of every limit is left, when it starts over, and whether it will last at
this pace. Those who want more on the bar can have a ring with the symbol of the service for each account, numbers, names, and the session together
with the week. With many accounts the panel can put those of one service together. The numbers come from what other programs keep on your computer: [T3 Code](https://github.com/pingdotgg/t3code)
(every account you use in it, also when it works in WSL), the Claude app, Claude Code, Codex, Antigravity, Orca, or [any file or address of your own](#limits-from-anywhere).

**Agents.** If you let several of them work in T3 Code, the pill can tell you when one is done, has a question or needs your
permission, and a click opens that thread. Sessions of GitHub Copilot, in its app or in a terminal, and those of OpenCode or OpenChamber can do the same. Off until you switch it on
under *Notifications*.

**Quick settings** hold Wi-Fi, Bluetooth with the batteries of your devices, sound output, a volume for every app, brightness
(external monitors too), power mode, colour picker, night light, and the icons other programs keep in the notification area.
The tiles can be chosen and put in order under *Settings → Quick settings*, where more of them wait: dark mode, airplane mode,
hotspot, VPN, battery saver, muting the microphones, and what a second screen shows, as with <kbd>Win</kbd>+<kbd>P</kbd>.
While a USB stick, a card or an external disk is plugged in, it has a line there to open or eject it.

**The language of the keyboard** stands next to them as soon as you have more than one: a click opens the list, the wheel
goes to the next. The clock can have seconds and other dates, the batteries of your Bluetooth devices can be small rings or larger ones on an island of their own, and with
the drivers of [BatteryHub](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor) also those of mice, keyboards, headsets and controllers with a receiver of their own, and what
you do not need can be hidden, all under *Settings → Islands*.

![Light theme: weather, home panel and Start](docs/images/light.jpg)

Colours follow the wallpaper. There is a dark and a light theme, keyboard control everywhere, names and values for screen readers,
and no movement when Windows is told to show no animations, or when you switch them off in Smooth alone.
While Windows saves energy, Smooth does too: calmer, with glass made from the wallpaper and nothing that keeps moving.
If you use a contrast theme in Windows, Smooth takes on its colours, with plain backgrounds instead of glass and outlines around cards,
buttons and fields.

**Languages:** English, Bahasa Indonesia, Català, Čeština, Dansk, Deutsch, Eesti, Español, Français, Hrvatski, Italiano, Latviešu, Lietuvių,
Magyar, Nederlands, Norsk bokmål, Polski, Português, Română, Slovenčina, Slovenščina, Srpski, Suomi, Svenska, Tiếng Việt, Türkçe, Ελληνικά,
Български, Қазақша, Русский, Українська, العربية, فارسی, हिन्दी, বাংলা, ไทย, 日本語, 简体中文, 繁體中文 and 한국어. Arabic and Persian turn the layout around,
from right to left. Smooth follows the display language of Windows, or the one you choose under *Settings → General*. A better word or another
language is [a small change](CONTRIBUTING.md#languages).

| Keys | |
|---|---|
| <kbd>Win</kbd> or <kbd>Ctrl</kbd>+<kbd>Esc</kbd> | Start and search; <kbd>→</kbd> at the end of what you typed reaches the buttons of the chosen result |
| <kbd>Win</kbd>+<kbd>1</kbd>…<kbd>9</kbd> | that app on the bar; with <kbd>Shift</kbd> a new window |
| <kbd>Win</kbd>+<kbd>A</kbd> | quick settings |
| <kbd>Win</kbd>+<kbd>X</kbd>, or a right click on Start | the tools of Windows, a terminal, and shutting down |
| <kbd>Win</kbd>+<kbd>N</kbd> | notifications in the home panel |
| <kbd>Win</kbd>+<kbd>Ctrl</kbd>+<kbd>V</kbd> | volume of each app, and where the sound goes |
| <kbd>Win</kbd>+<kbd>B</kbd> | focus the first notification-area icon in quick settings, or behind the arrow of the tray icons. Use the arrows to choose one and <kbd>Shift</kbd>+<kbd>F10</kbd> or the Menu key to open its menu |
| <kbd>Win</kbd>+<kbd>V</kbd> | what you copied; <kbd>Ctrl</kbd>+<kbd>Enter</kbd> copies it without pasting, <kbd>Ctrl</kbd>+<kbd>P</kbd> keeps it, <kbd>Ctrl</kbd>+<kbd>Tab</kbd> shows only pictures, texts or files |
| <kbd>Alt</kbd>+<kbd>Tab</kbd> | windows |
| wheel over the pill or the status | volume. *Settings → Bar → Mouse wheel over the bar* makes it switch virtual desktops instead, over every island |
| middle click on an app | new window by default. Turn on *Settings → Apps and windows → Middle-click to close an app* to close all its windows instead |
| drag a pinned app in Start | put it where you like; dropped on another app it makes a folder. <kbd>Ctrl</kbd> with an arrow does the same without a mouse |
| <kbd>Shift</kbd>+click on an app | new window |
| wheel over an app | goes through its windows or changes its volume, once *Settings → Apps and windows → Scrolling over an app* says so |
| click on an app with several windows | the next one. *Settings → Apps and windows → Several windows of an app* can show all of them instead, or give each an icon |
| drag a window's preview | move the window there, also to another screen; <kbd>Esc</kbd> puts it back |
| drop a file on an app | the app opens it. Wait instead, and its window comes forward, or its windows to choose from; over *Show desktop* the desktop does |
| drop a program or a shortcut between the apps | it is pinned there |
| right click | menu; <kbd>Shift</kbd>+right click on a notification-area icon to pin it, unpin it or end its program |
| <kbd>Shift</kbd>+*Restart* | restart into the recovery options of Windows |

Each of these can be handed back to Windows in the settings.

Turn on *Settings → Bar → Floating panels* to open Start, search, quick settings and other panels above the bar without moving its icons.
If the bar is at the top, panels open below it. Turn the switch off to let the islands expand again.

To show the bar on the main monitor alone, turn off *Settings → Bar → On every screen*. With a bar on every screen, *Open apps* below it chooses
whether each shows all open apps or only those with a window on that screen. With several monitors, *Settings for* at the top of the pages *Bar*
and *Islands* chooses one of them: whether it has a bar, when that hides, and which islands are left out there.

Turn on *Settings → Islands → Show desktop* for a button in the corner that works like <kbd>Win</kbd>+<kbd>D</kbd>.
Click it to show the desktop and click again to bring your windows back. Drag it along the bar to move it.

*Settings → Islands → Virtual desktops* shows them as dots or numbers. Click one to go there, or the one you are on for Task View. The wheel
goes to the next, and a right click opens a menu to add or close one.

If an open window is missing from the bar and Alt+Tab, look under *Settings → Apps and windows → Always show*. Apps that ask to be left out are listed
there, and so are overlays that let clicks through. Switch one on to see its windows.

To keep a notification-area icon on the bar, open quick settings and drag it there, or choose *Pin icons* beside *In the background*.
You can also use *Settings → Islands → Tray icons*, where icons you never need can be hidden. Pinned icons appear together while their
apps are running. Drag them to change their order or to take one off the bar, and the rim of the group to move it. When space runs out,
select the count to see the rest in quick settings. If a click on an app that only runs in the notification area starts a second one, choose
*Open by its tray icon* in its menu on the bar. Switch on *An arrow for the other tray icons* there to open all that are not pinned
in a small panel at the bar instead.

If a message shows twice, as a banner of Windows and in the pill, choose one of them under *Settings → Notifications*. To keep the pill,
switch on *Hide the banners of Windows*. To keep the banners, set *Show new ones* to *Off*. If you turn off the banners of an app in Windows itself,
leave its notifications in the notification center on: Smooth reads them there.

A right click on a message, in the pill or in the home panel, keeps its app quiet from then on. If it only said that a window or an icon flashes, that
alone can be ignored. *Settings → Notifications* lists both.

## Your taskbar always comes back

Replacing a part of the system is only acceptable if it can never leave you without one.

- What the taskbar was like is written down **before** it is hidden.
- A second, tiny process waits for the first. When Smooth quits, crashes or is killed, even together with its process tree, that one
  puts the taskbar back. After a crash it also starts Smooth again, unless it had been running for less than a minute.
- No system file is touched, nothing is injected into other programs, no administrator rights are needed for the bar.
- A few things in the settings do need them: updates, a fixed address or DNS, the firewall, the memory and blocking. Windows asks each time, and
  a second copy of Smooth does [that one thing](crates/platform/src/admin.rs) and ends. Only clearing the memory leaves something behind: a copy of Smooth in
  `Program Files\Smooth` and a task of Windows that starts it. Switching it off, or removing Smooth, takes both away, and ends the blocking too.
- If all else fails: `smooth --restore`.

## Getting it

Download the file that ends in `-setup.exe` from the [latest release](https://github.com/Corelocked/smooth/releases/latest) and double-click it. It installs Smooth for your
Windows account and starts it. If you already have Smooth, this one takes its place and keeps your settings.

To try it first, take the zip instead. The program in it is one file:

```
smooth.exe --try        beside the Windows taskbar, no keys taken
smooth.exe              the real thing
smooth.exe --install    copies it to your programs, with a shortcut
```

The last one is also a button under *Settings → General* while Smooth is not installed.

The file is not signed, so Windows may warn about it the first time. To build it yourself, get [Rust](https://rustup.rs) and the
Visual Studio C++ build tools, and run `cargo build --release` on the branch [`feature/winrust`](https://github.com/Corelocked/smooth/tree/feature/winrust); the program is then in `target\release`.

**If Microsoft Defender calls it a trojan**, first check that your file is the published one. In PowerShell, in the folder
with the download, this should print the sum that the [release page](https://github.com/Corelocked/smooth/releases) shows next to the file:

```
(Get-FileHash .\smooth-*-setup.exe -Algorithm SHA256).Hash
```

If it differs, do not run the file. If it is the same, you have the published file, and Microsoft can look at it again: send it as
a [suspected false alarm](https://www.microsoft.com/wdsi/filesubmission), with the name Defender gave. Names that end in `!ml` come from
machine learning and not from a known virus, but only Microsoft can take the detection back. Please leave Defender switched on.

`--quit` ends it, and `--uninstall` (or *Installed apps* in Windows) removes it, with everything it added elsewhere. Settings, to-dos and the rest live in
`%LOCALAPPDATA%\Smooth`; `config.toml` can be edited by hand, and a change counts as soon as the file is saved. They are only deleted if you say so.
*Settings → Privacy* writes the settings into a file for another PC, and reads them from one.

Needs Windows 11 on a 64-bit Intel or AMD processor. There is no build for ARM.

**Updates** come from inside, from the [releases of this version](https://github.com/Corelocked/smooth/releases) and not from those of the
original Smooth, which would remove what was added. When there is a new one, the pill says so; a click shows what is new, and *Update now*
brings it. If the new version does not start, the old one takes its place again. Nothing is installed without that click, and
*Settings → About* has a switch to stop looking. Versions up to `winrust-0.7.2` do not look yet, so install a newer one over them once.

## Downloads

*Settings → Downloads* has everything about them: the folder, how many at once, and the connection to the browser. Brave, Chrome, Edge and other browsers made from
Chromium need a small extension for it. It is in Smooth, not in a store, so you add it by hand once:

1. *Settings → Downloads → Add Smooth to your browser* opens the page of your browser for extensions. *Copy* below it copies the folder it asks for.
2. Switch on *Developer mode* on that page, choose *Load unpacked*, paste the folder there and confirm.

The browser will say that the extension can read all websites. It needs the sign-in of the site a download comes from, or files behind one could not be
fetched, and hands over only that, only for the file, and only to Smooth on the same computer. What needs the browser itself stays there: files a page
makes by itself, those sent by a form, and anything in a private window. If Smooth is not running, the browser downloads as before.

Without the extension, copy an address and type it in Start: one of the results downloads it.

If the server allows it, a download that was broken off goes on where it was, also after the computer was off. If not, or if the file has changed meanwhile, it starts anew.

### Torrents

Choose Smooth for `.torrent` files and magnet links under *Settings → Downloads → Open torrents and magnet links here*.

- The part that talks to strangers is a process of its own, which cannot start other programs.
- Every piece is checked against the torrent. Names that lead out of the folder, or that Windows would take for something else, are changed.
- Nothing is opened by itself, and all files are marked as coming from the internet, so Windows checks programs before they start.
- Nothing is uploaded unless you switch that on, and no port is opened for others.

None of this makes a file harmless that was made to do harm, and the others who share a torrent see your internet address, as with every program for
torrents. Only a VPN hides it.

## Discord

Smooth asks the Discord app on your computer who is in the call. It does not work with Discord in a browser. Discord lets a program do that only for the people
who own it, so you make an application of your own there, once and for free: *Settings → Discord* has the steps. You end up with its *Client ID*, which goes
into Smooth, and Discord then asks you whether Smooth may see your calls and change your own voice settings. It cannot mute others or read messages. The client
secret is never needed.

The panel of the call and the small picture have buttons to mute and deafen yourself, to leave the call, and to share your screen. Discord takes a mute back when
the program that has set it ends, so if you quit Smooth, look at your microphone. Sharing is something Discord does not document for other programs; if it does not
allow that, the button is not there.

While Discord is behind other windows or minimised, a stream or the cameras of your call are shown in the same small view as videos. Smooth recognises them by
what moves, and shows a stream first, otherwise whoever talks. Your own stream is left out. If a video plays behind other windows too, one more button switches between the two. People who watch your stream do not see the small picture, unless you allow it under *Settings → Discord*. With the arrows you choose yourself, and the round arrow lets Smooth choose again. If it finds nothing, the button *Show the picture* on the panel of the call shows all of Discord. A minimised window is not painted, so Smooth keeps
Discord just outside of the screen for that time and puts it back where it was. Closed to the tray, Discord has no picture.

## Spotify

Smooth shows your playlists and plays them with the player Spotify makes for web pages, so the Spotify app is not needed. Spotify Premium is. As with Discord you
make an application of your own at Spotify, once and for free: *Settings → Spotify* has the steps. Its *Client ID* goes into Smooth, and your browser then opens
a page on which you allow it. The client secret is never needed. About every half year Spotify wants you to sign in again.

Open it with its icon on the bar, which *Settings → Islands* can move or take away, from the home panel, from the music card while it plays, or by typing *Spotify* into the search. Spotify tells such applications only what is in your own
playlists; those of others can be played, but their songs are not listed. Songs cannot be saved as files: Spotify protects them, and Smooth leaves that as it is.

The player runs in WebView2, the browser that is part of Windows, in a process of its own. It takes a few hundred MB while it is there, starts with the first
song and ends ten minutes after the last one. Smooth is not made or approved by Spotify.

## What it costs

Measured by the author of Smooth with the original, which has fewer parts. The file of this version is about 10 MB.

Release build, Ryzen 7 9800X3D, Radeon RX 7900 XTX, Windows 11 build 26300, December 2026:

| | |
|---|---|
| Program file | 4 MB, nothing beside it |
| From starting it to seeing the bar | 120–150 ms |
| Private memory, one 1080p screen | 20 MB; 44 MB after Start has shown its apps |
| Private memory, three screens | 26 MB |
| Processor while nothing is touched | 0.2–0.4 % of one core (of sixteen), with the memory, processor and disk islands on |
| The guard process | under 1 MB |

The interface sleeps between events, and the compositor moves things at the refresh rate of each screen without it. Processor
time at rest comes from reading the load for the islands every two seconds, and from the sound wave while music plays.

## Privacy

There is no telemetry and no account. One thing is on from the start, and can be switched off under *Settings → About*: a few times a
day Smooth asks GitHub whether there is a new version. GitHub sees what it sees of every visitor, an address and the name of the program. Everything
else talks to the network only once you switch it on:

| | |
|---|---|
| New versions | nothing about you or your computer, to [GitHub](https://github.com/Corelocked/smooth/releases) |
| Updates of Windows and apps | only when you open *Settings → Updates* or look again there: Windows asks Microsoft, and `winget` its own lists, as they do without Smooth |
| Weather, and the air if you ask for it | what you type to find your town, then its coordinates (or those of where you are, to about a kilometre, if you choose that), to [Open-Meteo](https://open-meteo.com) |
| GitHub activity | your public contributions page, once you enter a user name |
| Calendars | the `.ics` addresses you add |
| Lyrics | title and artist of each song you play, once, to [LRCLIB](https://lrclib.net) |
| Downloads | the site a file comes from, with the sign-in your browser has for it, as the browser would do |
| Torrents | the trackers in the torrent, the public list of those who share it, and these people: they see your internet address and what you fetch |
| Discord | once you connect it: Discord's own permission for your application, renewed about once a week, and the pictures of the people in your call. Who is in it comes from the app on your computer, and is not kept |
| Spotify | once you connect it: what you look at, search and play, to Spotify, and the covers from there. Its permission is kept encrypted for your Windows account, and its player keeps its own files next to it until you disconnect |
| AI plan limits | the `https://` addresses you add, if any; Claude Code, Codex and Antigravity ask their own makers when you let Smooth start them |

Login codes are found by looking at notifications on your computer, stay there, and are never written to the disk unless you
pin one. The clipboard list, pictures included, is a folder on your computer and nothing else, encrypted for your Windows account; a picture
you drag out or open is an ordinary file from then on. The list can be switched off, and
leaves out what password managers mark as private, and text that looks like an access key. AI plan limits come from files T3 Code, the Claude app, Codex and, if you
switch it on, Orca keep on your computer and from the status line of Claude Code, which you can connect and disconnect in the settings. If you allow it there, Smooth
also starts Claude Code, Codex and the `agy` of Antigravity now and then, hidden, to ask them how much is left: Claude Code
every minute while you have the limits open and every five while they are on the bar, the others every ten and thirty. If you have set `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC`, Claude Code
leaves the limits out, so Smooth lifts that for its own question only, during which Claude Code may send its maker usage or error data too. Your settings stay as they are. They all use their own sign-in; Smooth never signs in anywhere,
and never reads the keys of another program. The pictures of people in notifications come from the list of notifications Windows keeps, which
is only read while the home panel, the pill or login codes need it.

A program in the place of the taskbar sees more than most. None of this leaves your computer:

- **Keys.** To answer <kbd>Win</kbd>, <kbd>Alt</kbd>+<kbd>Tab</kbd>, <kbd>Win</kbd>+<kbd>V</kbd> and the volume keys before Windows does, every key passes through
  [a hook](crates/platform/src/keys.rs), which some virus scanners warn about. It knows which keys are down, picks out its shortcuts and lets the rest through;
  only while the window switcher is open it takes what you type there. It is gone once the Windows key, Alt+Tab, the volume keys, Win+V and *Small changes*
  are switched off. The colour picker has one of its own while you choose.
- **Sound.** While the wave of the music is on the screen, Smooth measures what the speakers play. Nothing is kept but the height of five bars. It never
  records a microphone or a camera, and only asks Windows which programs do.
- **Screen.** Windows draws the previews of windows itself, without giving Smooth the pictures. Only the colour picker looks at the screen, at the one point
  under the pointer.
- **Files of others.** The list of notifications of Windows, the recent files, the names of new downloads if you want to be told, the lists of games of Steam, and
  what T3 Code, the Claude app, Codex, Copilot, OpenCode and Orca keep about limits and sessions. Changed are only the status line of Claude Code when you connect it, with a copy of the old
  file beside it, the shortcut to a recent file that you take off the list, and the settings of WinRust you change under *Settings → WinRust*. What
  a newer WinRust writes in another way is left alone.

## Several accounts of Claude Code

If you keep them apart with `CLAUDE_CONFIG_DIR`, each account shows up on its own, named after its folder: `.claude-work` is *Claude work*.
Smooth connects one folder by itself. For the others, copy the `statusLine` part of that `settings.json` into theirs. Claude Code inside
WSL can use the same command, with the path of Linux and `WSLENV=CLAUDE_CONFIG_DIR` in front of it.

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
may be left out. For several accounts, give a list of these, or `{"accounts": [...]}`. The file is read again as soon as it changes, an address every five minutes.

Where you pay by use there is no share, only what is left. Give that instead, or next to the windows:

```json
[
  { "name": "API", "balance": 12.40, "currency": "USD" },
  { "name": "Work", "maker": "Claude", "windows": [{ "label": "Spending", "used": 250, "of": 1000, "currency": "USD" }] }
]
```

`currency` is a code of three letters, or a word such as `credits`. `maker` names the service an account belongs to, so that accounts of one
service stand together. What [DeepSeek](https://api-docs.deepseek.com/api/get-user-balance/) and
[OpenRouter](https://openrouter.ai/docs/api/api-reference/credits/get-remaining-credits) answer to a question for the balance is understood as
it is: a script that asks them every now and then and saves the answer is enough. The key stays with that script; Smooth has no place for one,
and it does not belong into an address either. What `agy usage --json` of Antigravity prints is understood in the same way. Smooth can
also run that by itself: switch on *Ask Antigravity for its limits*. It needs `agy`, the program of Antigravity for the terminal, signed in. Smooth
runs that one command of it, at most every ten minutes and only while the limits can be seen, and never touches its sign-in.

## Known limits

- Virtual desktops and Win+Tab stay with Windows. The island for them presses its shortcuts, which does nothing while a program that runs as
  administrator is in front.
- Night light has no public interface. Its tile switches it as long as Windows writes it down the way it does today, and
  otherwise opens the page Windows has for it. Casting has none either, so that tile always opens the page.
- While a program that runs as administrator is in front, Windows keeps its keys from normal programs, and some games do the same. The Start
  menu of Windows may be seen there for a moment before the one of Smooth takes its place, and Alt+Tab is the one of Windows.
- Some parts have only been tested with made-up data, because the computer they were written on does not have the hardware:
  battery, laptop brightness, joining a Wi-Fi network.
- Touch screens have been tried on one computer only. Not tried at all: input method editors, games in exclusive full screen.

## The code

| | |
|---|---|
| [`crates/motion`](crates/motion) | springs that can be interrupted at any moment |
| [`crates/shapes`](crates/shapes) | colours, palettes from a wallpaper, rectangles |
| [`crates/compose`](crates/compose) | glass, shadows, text and springs on the Windows compositor |
| [`crates/core`](crates/core) | everything decided without asking Windows; fully unit-tested |
| [`crates/platform`](crates/platform) | windows, sound, media, notifications, network, taskbar |
| [`crates/drivers-more`](crates/drivers-more) | the drivers of Battery Hub, for devices the others do not know |
| [`crates/torrent`](crates/torrent) | torrents, in a process of their own |
| [`crates/shell`](crates/shell) | the program |

[docs/DESIGN.md](docs/DESIGN.md) explains how it works and why. [CONTRIBUTING.md](CONTRIBUTING.md) says how to change it.
The film and the banner above are code too: see [`film`](film).

## Licence

Smooth is by [fursonek](https://github.com/fursonek/smooth) and contributors, the drivers for batteries by
[krisgfx9](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor) and contributors, more of them by the
[Battery Hub contributors](https://github.com/battery-hub/battery-hub) under MIT, WinRust by [HuhDept](https://github.com/HuhDept/WinRust) and contributors.
The player for Spotify is shown with [webview2-com](https://github.com/wravery/webview2-rs) by Bill Avery, under MIT.
Torrents are fetched with [librqbit](https://github.com/ikatson/rqbit) by Igor Katson and contributors, under Apache 2.0.

The program is free software under the [GNU GPL, version 3](LICENSE). `motion`, `shapes` and `compose` can be used in anything, under
MIT or Apache 2.0. Weather data by [Open-Meteo](https://open-meteo.com), CC BY 4.0.

Smooth is an independent project, not affiliated with or endorsed by Microsoft. Windows is a trademark of Microsoft.
