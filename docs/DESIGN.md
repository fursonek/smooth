# How Smooth works

This is the map: what the parts are, which rules hold them together, and the reasons that cannot be read from the code.

## Rules

1. **The taskbar can always be brought back.** Everything that touches it is written so that the program may die on the next line.
2. **Nothing runs when nothing happens.** The program sleeps in `GetMessageW`. There are no frames, no polling for things that can
   announce themselves, and what must be polled (processor load, for example) is polled only while it is on screen.
3. **What moves is moved by the compositor.** The program says where things should end up; Windows' own compositor gets them
   there, on its own thread and at the refresh rate of each screen. A busy program does not make a movement stutter.
4. **What can be decided without Windows is decided in `core`** and has tests.
5. **No guest code in other programs.** No injection, no hooks inside other processes, no changed system files.

## Crates

```
motion   springs; no dependencies            ┐
shapes   colours, palettes, rectangles       ├ MIT or Apache-2.0, usable on their own
compose  glass, text, small moving parts     ┘
core     settings, dates, search, parsers, which button belongs to which window
platform windows, keys, sound, media, network, notifications, taskbar, tray
shell    state, views, input, and the loop that ties them together
```

`compose` knows nothing about the shell, `platform` draws nothing, and `core` has no Windows in it.

## One screen

Each monitor has a pair of windows covering all of it:

- the **showing** window has no redirection bitmap, holds the tree of visuals and lets every click through;
- the **input** window is invisible and has a region cut to the islands and panels, so clicks elsewhere reach whatever is below.

One pair per screen, however many islands there are, is what makes a pill able to grow into a panel without any window being
resized. With *Floating panels* enabled, the same pair draws the panel separately and leaves the islands in place.
Neither window ever takes part in Alt+Tab, Win+Tab or “show desktop”.

Above the painted content come live window pictures from the window manager (`compose/thumbs.rs`).

## Glass

A `Glass` is a backdrop, a tint, a rim, a shadow and content. All of them are tied by expressions to **five numbers in one property
set**: x, y, width, height, corner radius. The springs run on those numbers. The parts cannot drift apart while the shape
changes, because none of them has a size of its own.

Three backdrops: *live* (blurred windows behind, from the host backdrop brush), *wallpaper* (a blurred picture painted once, the
cheapest that still looks like glass) and *solid* (also used when Windows is told to show no transparency).

On battery Windows hands out plain black for the live one (seen on 11 26H2), so `App::glass` takes the wallpaper as long as the charger is out.
A window that went through that stays black with the charger back in, while a new one is fine. Hence `App::renew`, which makes new windows and devices.
The live backdrop shows what is behind the *window*, never the glass below in the same window. So a menu, which opens over panels, has a second
blur between backdrop and tint that takes care of those (`Glass::over`).

## Movement

`motion` describes springs by angular frequency and damping, and keeps an exact model of each one that runs. When a movement is
interrupted, the model supplies the position and the velocity at that moment and the next spring starts from there. This avoids asking
the compositor, whose answer would be a frame old.

Measured, because the documentation says otherwise: what the Windows spring animation calls `Period` is `1/ω`, not the time of one
oscillation.

Three things move on layers of their own, so that they never have to know about each other:

- An island sits in a *carrier* (`compose/play.rs`) that takes it over the edge of the screen and back. All islands set out from the pointer: the delay grows
  with the distance to it, and what is close starts smaller and is damped less, so it swings further. That is why the bar looks fullest where the
  pointer is. A carrier that is called back halfway turns around where it is.
- An app icon is two visuals. The outer one glides along the bar and grows under the pointer, by an expression; the inner one is squashed by a click
  and hops.
- The highlight of a button is squeezed, and a round light clipped to the button spreads from the click. It is thrown away afterwards.

To put a moving value somewhere *at once*, start an animation of a millisecond (`glass::put`). Stopping the old one and setting the value looks right
and is wrong now and then: the compositor skips a value it believes to be there already, and does not know where an animation has left it.
For the same reason a spring from a value to the same value is not started at all.

If Windows is set to show no animations, values jump and only short fades remain.

What opens in the middle of a list (`ui::Fold`, the month in the home panel) is painted once, open, in three pieces: above, the part itself
behind a window that grows, and below. The compositor moves them, and then the ordinary strips, already painted in their final state,
take their place.

## Painting

A view is a function `fn(&mut Ui)`. It draws itself and, in the same pass, records what it is made of: clickable spots with their action and
accessible name, and things that must move (progress, wave, caret, running text). The record is then used for hit
testing, keyboard focus, hover frames and screen readers. There is no tree of widgets that could disagree with the picture.

Everything that changes has a topic (a bit). A message sets bits, and a surface repaints if it cares about one of them. Long lists are
painted in strips, only near what is visible.

Direct2D draws into composition surfaces. The device is WARP, Windows' software rasteriser: the pictures are small and
rarely change, and on the computer this was written on the driver of a hardware device alone took the program from 31 to 110 MB. The blur, the springs and the blending are done by
the compositor on the graphics card either way. The device can be lost at any time, so everything on it can be rebuilt.

Icons are taken straight from the files they are in. The usual way, `IShellItemImageFactory`, leaves every icon it has touched in a list of the shell's, at
256×256 and for as long as the process lives, which made 48 MB for some 230 apps.

## The loop

```
wait → window procedures write events into a queue → events and messages from
threads change the state and set topics → repaint what cares → publish names
for screen readers → wait
```

A window procedure only writes down what happened. Nothing re-enters the program halfway through a change, which is what makes one
mutable `App` possible without locks.

Four things learned the hard way:

- wait in `GetMessageW` with a timer, not in `MsgWaitForMultipleObjects`: the compositor sends out changes from inside `GetMessageW`;
- `GetMessageW` handles *sent* messages without returning, so an event written down there is followed by a posted one;
- the dispatcher queue controller must live as long as its thread;
- do not touch the compositor in a tick that changes nothing, because every touch makes it draw a frame.

Slow work (files, network, icons, sound, media) lives on other threads and answers with messages.

## Keys

The low-level keyboard hook has a thread to itself and only runs a small state machine (`platform/keys.rs`, tested key by key). If the hook did
not return within the time Windows allows, it would be removed without notice, so nothing else may happen there. The machine also compares
its idea of the held keys with the real one, since key releases disappear behind the lock screen and administrator prompts. And a release always
goes where its press went: if Windows saw Ctrl go down and not come up, it would stay down for every program.

While a program that runs as administrator is in front, Windows shows the hook nothing at all. But the Windows key is also registered as a
hotkey, which is told in any case, and while the key is still down. A window nobody sees then takes the keyboard (`keys::step_in`), the hook
sees the rest, and Win+E and the like are handed back to whoever was in front. `wins::foreground` answers as if nothing had happened.

Should the Start menu of Windows open all the same, that menu coming to the front is reported like any other window (`wins::Change::Start`); ours then opens, Escape closes theirs, and ours asks for the keyboard until it has it (`App::claim`).

## DNS

Reading the settings of a connection is free, changing them takes an administrator. So the program starts a second copy of itself with
`--dns <connection> <addresses>`, for which Windows asks, and which takes nothing but a number and addresses (`jobs::choose_dns`). The
servers are set for the network, not for the adapter, so any other network goes on using its own.

## Bluetooth

`pair.rs` looks for devices with a `DeviceWatcher`, only while the page is open: it slows down music, so it starts by itself only if nothing is
connected. Windows ends each search after half a minute. A device that shows a number is held back (`Question`) until somebody has compared
it; leaving the page says no. A device is often there twice, once as low energy; the list shows it once, forgetting removes both.

`Out::spins` declares rings that turn. The compositor turns them, and one that is declared again just goes on.

## Dark and quiet

`Config::darken` changes the theme and swaps a painted `top_skin` with `other_skin`, the one it had on the other side. "Quiet" also sets
do not disturb in Windows (`quiet.rs`). There is no documented call for that; if it fails, only our own alerts are quiet.

## Signing in

Windows holds back whatever is under `Run` in the registry until the desktop has calmed down, about twenty seconds here. So *Start with
Windows* also makes a task of the user's own (`platform/logon.rs`), which runs at once. Both start `smooth --startup`; the second one finds
the first and leaves. The entry under `Run` is the switch: turned off in Task Manager, it stops the task as well.

## Handing on the keyboard

Start needs the keyboard, so its window is the one in front when something is launched from it. Windows lets a program we start take over from there,
but takes that right back at the next key, and the release of Enter is one. A browser that is running already never had it. The new window would then
lie on top without the keyboard. So whoever starts something says so (`App::expect`), and the first window that is new, or that flashes because it may
not come forward, is brought to the front by us. If the keyboard has moved on in the meantime, nothing happens. If no window comes, the keyboard
goes back to where it was before Start.

## What was copied

`core/stash.rs` keeps the list, `shell/clips.rs` does everything with it. Pictures are saved the way they were copied, each in a folder
of its own, so that the file can have a name that says something wherever it is dragged to. The folder is named after the
picture, so the same one is never there twice. There is room for 60 pictures and 150 other things; what is kept for good does not count.

Pasting is a short wait rather than an action. The thing goes on the clipboard, the window from before gets the keyboard back, and Ctrl+V is only
pressed once that window has had it for a moment and *every key is up*. An Enter still held down would repeat in the other window, and in a chat that
sends the message. If the window does not come, or runs as administrator, it stays with copying, and the pill says so.

A picture counts as a screenshot if it comes from a program that takes them, or right after the keys for one. It then flies from
the pointer to its place in the pill. While the editor of the Snipping Tool is in front, each stroke copies the picture again;
only the last version is worth keeping, so it replaces the one before.

Windows runs a drag in a loop of its own until the button is let go. That loop has a thread for itself (`shell/take.rs`), which borrows the state of the
mouse from ours, or the bar would stand still for as long. Only copying is offered, so no program can take the file out of the list.
The picture on the pointer is ours: Windows draws one only over programs that ask for it, and none on the way there. It leans back from the way it
goes, and a screenshot that nobody took flies back into the pill.

## Taskbar

1. `hide` writes the current state of the taskbar to `taskbar.txt`, then sets it to hide itself and hides its windows. While the file
   exists there is something to put back.
2. The guard process waits for the main one to end, for whatever reason, and puts it back. It is started by an intermediate process that ends at once,
   so it does not belong to the process tree of the main one and “End process tree” does not reach it.
   If Explorer is down at that moment, the guard keeps trying for ten minutes.
3. If both die, the next start (or `smooth --restore`) finds the file.
4. If Explorer restarts, it broadcasts `TaskbarCreated`. The new taskbar is hidden again.

Whoever asks Explorer for something waits for its answer. That is what the thread `taskbar` is for: the interface only ever leaves a
request there and goes on, even if Explorer never answers. On the way out it waits two seconds, and leaves the rest to the guard.

Each bar reserves its strip as an ordinary app bar, so maximised windows stay between them. A bar that hides by itself reserves nothing.
Windows keeps one strip for a window, so the dock's belongs to the showing window and the top bar's to the input window.
A second copy of the program (`--strip`, gone at once) says where the strip is: Windows hands the rectangle over in shared memory, but only
between two processes, and the first `Shell_TrayWnd` it finds is our own.

## Two bars

The dock at the bottom and the bar at the top share the pair of windows of their screen. `config::Bar` has four lists, the left, middle and right
part of the top bar and the dock (`Zone`), and an island is in one of them at most. The apps are always in the dock; the pill and the quick settings
are always somewhere.

- Each bar has a size of its own on top of the size of everything. `shell/layout.rs` lays a bar out as if it had its natural size, on a screen that
  is larger or smaller instead, and scales the result; `Ui::zoomed` does the same for what is painted. Panels are not affected.
- A panel belongs to the bar of the island it grows out of; what floats belongs to the nearer edge. The other bar may stay away meanwhile.
- While `What::Arrange` is open, both bars are out and their islands can only be dragged. The settings change with every step of the way, so
  the others make room at once. Over neither bar an island is taken off; it hangs on the pointer until it is let go.
- With `top_one` the islands at the top lie on one piece of glass (`layout::base`, `Overlay::lay`) and give up their own (`Glass::strip`), except while
  they are open, carried, showing a notification, or when the pill is out alone. A panel lies over its neighbours there instead of moving them.
  Hanging from the edge, the glass goes on beyond the screen by its radius, which leaves those corners square. The bar is never shorter than what is
  on it, and never lower: `Bar::resize` and `Bar::set_height` make room for each other.
- An island may be larger or smaller than its bar (`Bar::sizes`, `Bar::zoom`). `bar::fitted` is what the layout counts with, `bar::rest` how high an island is
  before that: on a bar in one piece it gives up the space around its content, and below `TWO` units the pill has one line instead of two.
- The top bar may have colours of its own (`Skin`). `State::wears` says which palette something has, and `Cx::pal` carries it to whatever paints or
  moves there, so nothing on a surface may ask `State::pal`. `Overlay::worn` adds the glass; without anything behind the islands (`Skin::Clear`)
  what comes out of the bar still gets the usual one.
- `Bar::gaps` is what every gap of an island is multiplied by (`Flow::gap`); with `Spacing::Auto` it falls as the island grows. `Flow::number` keeps
  the room of as many eights as there are digits, so that an island moves only when a number gets longer.
- Start floats above the dock instead of growing out of an island, since it is wider than any of them.
- Before that there was one bar with one list, `order`. `Bar::split_up` reads such a file.

## The window of the settings

It is an ordinary window (`win::desk`), so that it can be left open, found with Alt+Tab and moved to another screen. To the rest of the program it is one
more `Overlay`, the last in `App::screens`, with `desk` set and a single surface, which lets the mouse, the keyboard and screen readers work as they do on
the bars. `App::bars` are the screens without it; whatever is about monitors must use that. `App::at_desk` says that the keyboard is there.
While Windows moves or resizes it, our loop stands still; the ground behind the content follows by itself.

## Scrolling

A panel has one scrolled part at most (`Out::body`). The home panel makes it a list, or everything below the greeting when the screen is too low
(`home::rolls`). The wheel only starts a spring in the compositor; the highlight stays away until `Tick::Rest`, and pictures that arrive are painted
together (`Tick::Icons`), never while a list moves. The pictures of all apps are asked for soon after the list of apps is read (`Tick::Preload`) and stay.
Every notch is a movement of its own, and the list is where all of them together have brought it (`parts::Roller`). To stop a running spring and start
another costs the compositor a frame, which is a jerk at each notch.
It sets out with part of that speed, because a spring that starts from rest feels as if it hung behind the hand; a touchpad gets all of it.
The notches that follow pull more softly (`Motion::scroll`): with the stiff spring of the first one the list hurries and waits at each of them.

## Transparency of the bars

`top_clear` and `dock_clear` take away from the tint in `State::wears`, for islands only: panels stay readable. A painted theme lies on solid colour until then,
and gets the blur of the other glass (`Overlay::dress`). Where glass is switched off there is nothing behind the tint at all.

## Menus of the notification area

A menu goes when its program is no longer in front, so it must get there first: `tray::click` lets anybody forward, since the menus of Steam come from another process than
its icon. A click on a bar takes the keyboard from nobody; `App::send_guest_away` gives it back to whoever had it before.
They belong to other programs, which take the keyboard for them. `core/tray_menu.rs` says what that means for our panel. `Shell_NotifyIconGetRect` asks `Shell_TrayWnd` with a `WM_COPYDATA` of kind 3, once for the
corner (1) and once for the size (2); `tray::place` answers for the icon that was clicked last.

## Hiding

What a screen shows of each bar is one of four things (`Side` in `shell/overlay.rs`): all of it, only the pill, only a panel in the middle
of the screen, or nothing. A pure function decides, from whether the bar is unwanted there (a full-screen window, the setting, a window that
reaches it), whether the pointer called it back, whether something of it is open, and whether the pill has something to say.

- A pill that comes out alone takes the middle of the screen, and slides to its place if the rest of its bar follows.
- With nothing to show of either, the window is hidden too, so the system can hand the screen to a video or a game directly.
- The input window keeps a thread of two pixels along the edge of a bar that is away. Touching it lights up the place at once, and 30 ms later the bar comes out
  from there. It leaves once the pointer is 80 units away.
- What is full screen has the edge to itself, without the thread. A video has buttons down there, and in many games the pointer wanders about
  unseen while the mouse turns the view.
- The space between an island and the edge belongs to the island. The pointer that called the bar is right there, so it already points at something,
  and the edge is easy to hit.
- To notice windows that come close, Smooth listens to the end of every move, and to changes of place only from the thread of the window in
  front: listened to globally, they are reported for everything that moves, the pointer included. A look every two seconds catches the rest.

## Moving windows

A preview dragged out of the bar becomes a card of its own (`Overlay::haul`). It follows the pointer without a spring, on every
screen it touches, so between two screens each shows its part. The outline is where the window will go; no outline means that
letting go changes nothing: over the bar, over the place the preview came from, or on the same screen for a maximised window.

`wins::landing` works that out from the window as it is now, and `wins::move_to` does it. An ordinary window keeps its size,
corrected for the scale of the other screen, and its invisible edges do not count. A maximised one has to be restored first:
Windows keeps it on its screen otherwise. Everything is posted, never sent, so a program that hangs cannot take the bar with it.

The live picture is moved, not registered again, or it would blink with every step of the mouse.

## Notification-area icons

Programs send their icons to the window of class `Shell_TrayWnd`. Smooth has one of the same name in front of Explorer's, reads each request, and
passes it on unchanged, so Explorer stays up to date and takes over without a gap when Smooth ends. The layout of those requests is
not documented by Microsoft; the notes of the [ManagedShell](https://github.com/cairoshell/ManagedShell) project (Apache-2.0) were the source.
The parser accepts any bytes without panicking.

## Limits and faces

Plan limits are read, never asked for. `core/usage.rs` turns each source into the same accounts: the files T3 Code refreshes in
`~/.t3/caches` (only the limits; the rest of those files is left alone), the sessions Codex writes down, what Claude Code hands to its status
line, and files or addresses in a format of our own. The same account from two sources is one account, with the newer numbers. An
account T3 Code has not refreshed for a day longer than the others is a leftover and is not shown. Numbers, bars and rings say what is left, unless the settings ask for what is used.

The agents of T3 Code come from its database, `userdata/statev2.sqlite`. It is opened read-only and only for the length of one query (3 ms on a
database of 1.2 GB), because T3 Code replaces the file when it tidies up, and only after its write-ahead log has changed. The query asks for
titles and states, never for messages. `core/agents.rs` decides what they mean, by the rules T3 Code applies itself. A database this does not
understand is the same as none.

Windows gives other programs the words of a notification but not its picture. That is in the original text, which Windows keeps in
`wpndatabase.db`; it is opened read-only, with the SQLite that comes with Windows, and only when there is a new notification. If that ever stops working, the icon of the app
is shown instead.

The same text can say where a click leads. An address that anybody can open is opened; what only the sender understands is not guessed at, and the app
comes forward instead. A message never puts a window away, as a click on the icon does.

## Uninstalling

Windows has a list of apps and a list of uninstallers, and nothing that ties one to the other. `core/removal.rs` does, by the name without its
version, the program the entry shows as its icon, and the folder. A folder that holds several entries proves nothing, and two entries that fit equally
well are none. Then, and for everything without an entry, the menu leads to *Installed apps* in the settings of Windows.

Packages are removed by Windows directly, games by Steam, and the rest by their own uninstaller. Quite a few of those ask nothing, so Smooth does, and
names what the entry says: “Git”, not the “Git Bash” that was clicked. As uninstallers copy themselves elsewhere and end at once, the end of the
process means nothing. An app counts as gone when its entry is, and only then do its pins go.

## Updating

`shell/update.rs` does it, `core/release.rs` reads what GitHub says. Smooth looks 40 seconds after it starts and every six hours, and tells about each
version once. It never installs anything by itself.

A release counts if it is neither a draft nor a preview, its number is higher, and it has a file `smooth.exe` in this repository with a
SHA-256 sum. The sum is the one GitHub works out for every uploaded file, and nothing is run before it matches. It guards against a broken download, not
against somebody who can publish releases here; that would take a signature.

A running program cannot be overwritten, but it can be renamed. So:

1. The download goes next to the program as `smooth.new.exe`, and has to answer `--version` with `Smooth x.y.z`, the version it was announced as.
   A file for another processor, or one that a virus scanner took away, fails here, while nothing has changed yet.
2. The program is renamed to `smooth.old.exe`, the new one to `smooth.exe`.
3. `smooth.old.exe --handover` waits for the running copy to end, starts the new one and watches it for 20 seconds. If it ends badly or has no
   windows by then, the names are changed back, the old version starts, and says what happened.
4. The new copy deletes `smooth.old.exe` once that is over.

So two things have to stay as they are, because older versions rely on them: the name of the file in a release, and the answer to `--version`.

GitHub answers “not found” for a repository that is not public. In that case Smooth asks `gh`, GitHub's own command line tool, if it is installed;
it signs in by itself, and Smooth never sees a token.

## Files

In `%LOCALAPPDATA%\Smooth` (or the folder in `SMOOTH_HOME`):

| | |
|---|---|
| `config.toml` | settings; a wrong value falls back alone, an unreadable file is kept as `config.broken.toml` |
| `todos.json`, `events.json`, `stash.json`, `screen.json` | your data |
| `stash` | the pictures that were copied |
| `taskbar.txt` | there only while the taskbar is hidden |
| `timer.json` | there only during an update: the timer that was running |
| `update.json` | which version ran last, and which one you have been told about |
| `claude.json` | the last plan limits Claude Code reported |
| `crash.txt` | the last panic, if there was one; it is not sent anywhere |

Every file is written next to the old one and then swapped in, so a power cut leaves either the old or the new version.

## Trying things

- `smooth --try` starts beside the taskbar and takes no keys.
- `smooth --render <view> out.png [light] [pl] [scale=1.5] [room=600] [wall=picture.jpg]` paints one view with made-up data and no window: `bar`, `home`,
  `month`, `notes`, `start`, `search`, `clips`, `clips-pictures`, `shot`, `quick`, `wifi`, `sound`, `weather`, `switcher`, `settings-look`, `widget-ai`, `pill-timer`, `update`, `updating`…
- `smooth --render layers <folder> <view>…` takes views apart: the content without the glass, icons on their own, and `layers.json` with where it all goes.
  Views can have a value there, such as `pill-volume:0.4` or `search:timer 10`. Pictures and the film are put together from these.
- `SMOOTH_HOME` is the data folder. Two copies with different folders can run at once.
- `SMOOTH_SCREEN=1` uses that monitor only, counted from 0; `1,2` uses both. `SMOOTH_TEST=1` is for automatic checks: the program takes neither the focus nor the clipboard.
- `cargo run -p smooth-platform --example probe -- <part>` prints what the platform layer sees.

## Left out on purpose

- An assistant to chat with: not before 1.0. It needs keys, a renderer for answers, and a good reason to be in a shell.
- Updates that install themselves: a shell should not restart in the middle of something.
- Replacing Win+Tab and virtual desktops: Windows has no public interface for them.
