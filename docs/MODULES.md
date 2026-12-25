# Your own modules

A module adds commands to Start and search without changing Smooth itself. A module is one TOML file in
`%LOCALAPPDATA%\Smooth\modules` (or `$SMOOTH_HOME\modules`). It is data, never code: Smooth reads it at startup and when
you choose *Reload*, and nothing from it runs until you pick one of its results.

Open *Settings → Modules* to see what is installed, switch modules on or off, open the modules folder, reload it, or open
this guide. A new module is **off until you switch it on**. The switch is saved in `config.toml`:

```toml
[modules]
enabled = ["getting-started"]
```

Copy [`examples/modules/getting-started.toml`](../examples/modules/getting-started.toml) into the modules folder, choose
*Reload*, then switch *Getting started* on. Type `qw rust lang`, `inbox`, `explore C:\Games` or `sig Ada` in Start.

## Quick start

```toml
format = 1
id = "my-tools"
name = "My tools"
description = "A web search and a folder of my own."
version = "1"
author = "Me"

[[commands]]
title = "Search with DuckDuckGo"
subtitle = "Search the web with what you type"
keywords = ["ddg", "duck"]
icon = "search"
action = { type = "open", target = "https://duckduckgo.com/?q={args_encoded}" }

[[commands]]
title = "Projects"
subtitle = "Open my projects folder"
keywords = ["projects", "proj"]
icon = "folder"
action = { type = "open", target = "C:\\Users\\me\\Projects" }
```

## What happens when you type

1. A command answers when what you type **starts with** one of its keywords, as a whole word. `ddg rust` answers; `ddgx`
   does not. Leading spaces and repeated spaces are ignored.
2. Keywords and what you type are compared without case or accents (`żółw` and `ZOLW` match), the same folding Start
   uses for apps. If two keywords of one command match, the longer one wins.
3. What follows a keyword is its **arguments**: `ddg rust lang` gives `rust lang`. A command whose action contains no
   placeholder only answers when nothing follows the keyword, like `Projects` above.
4. The result is titled `Title: arguments` (or just `Title` with no arguments). Its subtitle is the command's
   `subtitle`, or the module's `description` when the command has none. Choosing it runs its action.

Module results are sorted with everything else in Start. A keyword of `n` letters scores `970 + 2n`, plus `12` when
nothing follows it, so module results rank above the built-in web shortcuts (`yt`, `gh`, `wiki`…) and typed addresses, and
near the built-in commands. The calculator (1000) and timer (990) still come first for short queries; a long static keyword
can pass them. Apps and other built-in results are scored as usual.

## File format

Every key is optional unless said otherwise; unknown keys are rejected so that a typo is reported instead of silently
ignored. TOML errors are reported with the line they are on; mistakes inside a command name the command number.

| Key | Rules |
|---|---|
| `format` | Optional. Must be `1` if present. |
| `id` | Required. 1–64 characters: `a`–`z`, `0`–`9`, `.`, `-`, `_`; starts with a letter or digit. Upper case is folded to lower case. Unique among files in the folder. |
| `name` | Up to 64 characters, one line. Defaults to `id`. |
| `description` | Up to 300 characters, one line. Shown under the module's switch and as the fallback subtitle. |
| `version` | Up to 32 characters. Shown in the settings, nothing depends on it. |
| `author` | Up to 64 characters. |
| `[[commands]]` | Required, at least one and at most 100. |

Each `[[commands]]` entry:

| Key | Rules |
|---|---|
| `title` | Required, up to 100 characters, one line, not empty. |
| `subtitle` | Optional, up to 200 characters, one line. |
| `keywords` | Required, 1–16 entries. Each one word of 1–32 characters. Folded for matching; the same folded keyword cannot be used twice in one module. |
| `icon` | Optional picture from the ones the interface already has: `link` (default), `globe`, `search`, `settings`, `folder`, `file`, `code`, `bolt`, `copy`, `window`. |
| `action` | Required table with a `type`, see below. |

Text fields (`name`, `description`, `version`, `author`, `title`, `subtitle`, `program`, `open.target` and `run.args`
entries) must be a single line without control characters. `copy.text` may contain newlines and tabs, but no other
control characters. A file is rejected whole if any one command is wrong; other files still load.

### Actions

| `type` | Keys | What choosing the result does |
|---|---|---|
| `open` | `target` (required, up to 4096 characters, one line) | Opens anything Windows can open: `https://…`, `mailto:…`, `ms-settings:…`, `ms-screenclip:`, a file or a folder. Calls the same `ShellExecuteW("open")` as a search result. |
| `run` | `program` (required, up to 1024 characters, one line, not empty), `args` (optional list of up to 32 strings, each up to 1024 characters, one line), `admin` (optional boolean, default `false`) | Starts `program` with `args` as its command line. With `admin = true` it asks Windows for elevation with `runas`, which shows the UAC prompt. Smooth hands the arguments straight to `ShellExecuteW`, never through a shell of its own, so batch syntax is only interpreted if the program you name is itself a shell. |
| `copy` | `text` (required, up to 4096 characters, may have newlines, not empty) | Copies the text to the clipboard and shows the usual *Copied* pill. |

`program` is literal: placeholders are not substituted in it. An argument or target may use placeholders below. For
`run`, after substitution each argument is quoted by the Windows command-line rules (backslashes before quotes and at
the end of an argument, empty arguments become `""`), so the program receives the same list however your typing is
spaced. An empty `args` list and no placeholders make a static command.

### Placeholders

Placeholders work in `open.target`, every entry of `run.args`, and `copy.text`.

| Placeholder | Becomes |
|---|---|
| `{query}` | The whole trimmed query, as typed. |
| `{args}` | What follows the keyword, trimmed, as typed. |
| `{query_encoded}` | The whole query percent-encoded as UTF-8, for a URL. Letters, digits and `-_.~` stay; a space becomes `%20`. |
| `{args_encoded}` | The arguments, percent-encoded the same way. |
| `{{` and `}}` | Literal braces, so `{{x}}` produces `{x}`. |

Any other `{name}`, an unclosed `{` or a lone `}` is a parse error that names the field. An action that contains a
placeholder accepts extra words after the keyword; an action without one is static. A placeholder in a command also
makes its result show `Title: arguments` once there are arguments.

## Safety and privacy

- **Modules are not programs.** Smooth has no scripting engine and runs no guest code. A module can only use the three
  actions above, within the limits in the tables; the format itself has no file, network, UI or background API of its own.
- **Nothing runs while nothing happens.** Files are read at startup and when you choose *Reload*. Matching happens as
  you type and only looks at strings. An action runs only when you choose its result in Start.
- **Off until switched on.** A file is listed in the settings, but its commands do not answer until its `id` is switched
  on. The action is checked against the enabled list again at the moment it runs.
- **What an action can do is what you allow.** `open` opens links, pages, files and folders through the shell; `run`
  starts programs, and with `admin = true` Windows asks for elevation; `copy` writes text to the clipboard. Only install
  modules you would trust as a shortcut or script: a module can send typed arguments to a URL or program it names.
  `run` never passes your typing through a shell; placeholders become separate, quoted arguments.
- **No elevation for Smooth itself.** A module with `admin = true` starts a separate elevated program through the usual
  Windows UAC prompt; Smooth keeps running as you.
- **Removing a module** is deleting its file. Its id stays in `config.toml` so putting the file back keeps the switch as
  it was. Invalid files and duplicate ids are shown as *Not loaded* with the reason; they never affect other modules.

## Settings and files

*Settings → Modules* shows:

- **Modules folder** opens `%LOCALAPPDATA%\Smooth\modules`, the folder next to `config.toml` (or `$SMOOTH_HOME\modules`).
- **Reload modules** reads all `.toml` files in it again, sorted by file name. Subfolders and other extensions are
  ignored.
- Each valid file: its module `name`, file name, version, command count and author, a switch, the description, and up
  to eight commands as `Title: keyword, keyword` (followed by `…` if there are more).
- Each invalid file: the file name, *Not loaded*, and the error, such as `line 12: …`, `command 3: unknown icon …` or
  `id "x" is already used by a.toml`. When two files share an `id`, the first by file name wins.
- **How to write a module** opens this guide in the browser.

Files can also be edited by hand. The switch writes ids to `config.toml` under `[modules] enabled`; they are trimmed,
lower case and deduplicated when the config is read.

## Examples

The example file in the repository is a working module with four commands. Smaller pieces:

```toml
# Search with your own site.
[[commands]]
title = "Wikipedia"
keywords = ["wiki2"]
action = { type = "open", target = "https://en.wikipedia.org/w/index.php?search={args_encoded}" }

# Email someone with a subject line. {args} stays as typed, so @ and dots are kept.
[[commands]]
title = "Email"
keywords = ["mail"]
action = { type = "open", target = "mailto:{args}?subject=Smooth" }

# Open a folder or file from what you type.
[[commands]]
title = "Open in Explorer"
keywords = ["open"]
icon = "folder"
action = { type = "run", program = "explorer.exe", args = ["{args}"] }

# Start a program with arguments; placeholders are quoted separately.
[[commands]]
title = "Paint"
keywords = ["paint"]
action = { type = "run", program = "mspaint.exe", args = ["{args}"] }

# Run a script as administrator (Windows asks first).
[[commands]]
title = "Restart the print spooler"
keywords = ["spooler"]
action = { type = "run", program = "powershell.exe", args = ["-NoProfile", "-Command", "Restart-Service Spooler"], admin = true }

# Copy a sign-off; write {{ and }} if the copied text needs literal braces.
[[commands]]
title = "Sign-off"
keywords = ["sig"]
icon = "copy"
action = { type = "copy", text = "Best regards,\n{args}" }
```

In TOML, write Windows paths in basic strings with doubled backslashes (`"C:\\Tools\\app.exe"`) or in literal strings
with single quotes (`'C:\Tools\app.exe'`). Paths with spaces are fine: `program` is one string and `args` are quoted for
you.

## The API in Rust

Everything that can be decided without Windows lives in `smooth_core::module` (`crates/core/src/module.rs`) and is
unit-tested. The shell only reads the folder and carries out actions.

| Item | Purpose |
|---|---|
| `Module::parse(&str) -> Result<Module, String>` | Parses, validates and compiles one module file. `FORMAT` is the supported number. |
| `Module::{id, name, description, version, author, command_count, powers, commands}` | Read-only view for the settings, search and reviews. `commands()` yields `(title, subtitle, folded keywords)` per command; `powers()` says which action kinds the module uses. |
| `Module::search(&str) -> Vec<Answer>` | Commands that answer the query, with placeholders filled in and a score, best first. |
| `Answer { title, sub, icon, action, score }` | One result. `action` is already concrete. |
| `Action::{Open { target }, Run { program, args, admin }, Copy { text }}` | The only things a module may ask for. |
| `Icon`, `Powers` | The available pictures and which action kinds a parsed module uses. |
| `command_line(&[String]) -> String` | The Windows quoting used for `run` arguments. |

How the shell uses it:

- `crates/shell/src/modules.rs` reads the folder (`dir`, `Store::load`), checks duplicate ids and turns switched-on
  modules' `Answer`s into Start `Hit`s (`hits`). `crate::search::results` appends them before sorting.
- `config.rs`'s `Config.modules.enabled` (`ModuleCfg`) holds the switches; `App::set` refreshes an open search when it
  changes.
- `Act::Module(id, action)` in `crates/shell/src/acts.rs` runs an action after checking the id is still enabled. `open`
  and `copy` reuse `Act::Url`/`Act::Copy`; `run` calls `util::run` on a worker thread. `Act::ModulesReload` reloads the
  store and `Act::ModulesFolder` opens the folder.
- `crates/shell/src/views/settings.rs` draws *Settings → Modules* with the existing list controls.

To add a new declarative action: add its variant and validation/placeholder compilation in `core/module.rs` (plus tests
in the same file and an example in this document), map it in `shell/src/acts.rs`, and add interface text through
`tr("...")` with its Polish line in `crates/core/src/pl.txt`. Keep guest code out, keep parsing and matching in `core`
with tests, keep `unsafe` out of `core`, and let nothing run while the program is idle.

## Troubleshooting

- **A file is shown as Not loaded:** read the error under it. TOML syntax errors name a line; command errors name the
  command number. Unknown keys and unknown placeholders are rejected on purpose.
- **A keyword shows nothing:** is the module switched on? Does the query start with the keyword as a whole word? Did
  the action contain a placeholder if you typed arguments after the keyword? Did you press *Reload* after editing?
- **The wrong result is first:** every matching result is listed; type more of the desired keyword or arguments to
  narrow it. Module results score near built-in commands, above web shortcuts.
- **`run` does nothing:** check `program` is a full path or a name Windows can find (`notepad.exe`, `explorer.exe`),
  and that arguments are separate list entries. For a path with spaces in TOML, use single-quoted literal strings.
- **UAC prompt:** that is `admin = true`; Smooth itself never asks for administrator rights.

Modules currently add Start and search commands. Islands, bar widgets, panels and theme hooks are not part of this
format; those remain built-in code in the shell.
