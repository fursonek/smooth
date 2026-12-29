# Smooth for other programs

Scripts, other apps and AI assistants can read and change what Smooth keeps: to-dos, events, the timer, music, sound, settings and more.
It is off until you switch on *Settings → Privacy → Let other programs in*. A second switch below it opens what is private.

Only programs that run on this computer under your own account get in. There is no port, so neither the network nor a web page can reach it.

## AI assistants

`smooth.exe --mcp` is a server of the [Model Context Protocol](https://modelcontextprotocol.io) over standard input and output. The button in
the settings copies the line for Claude Code:

```
claude mcp add smooth -- "C:\path\to\smooth.exe" --mcp
```

Other programs want the same as JSON:

```json
{ "mcpServers": { "smooth": { "command": "C:\\path\\to\\smooth.exe", "args": ["--mcp"] } } }
```

An assistant sends what it reads to whoever runs it. Notifications and copied texts are also written by others, who may try to give your assistant
orders that way. Leave the second switch off unless you need it.

## The command line

```
smooth --api                                        what there is
smooth --api todos_add text="Water the plants"
smooth --api todos_update id=1766650000000 done=true
smooth --api events_add title=Dentist start=2026-12-28T15:00
smooth --api settings_set key=bar.hide value=never
```

The answer is JSON. The exit code is 0, or 1 with the reason on standard error. A single argument that starts with `{` is taken as JSON with all parameters.
A shell does not wait for Smooth to end unless its output goes somewhere; in PowerShell, write `smooth --api todos_list | Out-String`.

## The pipe

Underneath is a named pipe, `\\.\pipe\Smooth-…`, one for each data folder, that speaks [JSON-RPC 2.0](https://www.jsonrpc.org/specification): one
request on a line, one answer on a line, UTF-8, at most 256 KB for a request. Its name may change; the two ways above will not.

## Methods

Days are `2026-12-24`, times are `2026-12-24T15:30` on the clock of this computer. Ids are whole numbers. Nothing unknown is ignored: a parameter that does
not exist or a value that does not fit is an error, and nothing is changed.

| | Takes | |
|---|---|---|
| `status` | | version, local time, whether private methods are allowed |
| `todos_list` | `done`, `day` | |
| `todos_add` | **`text`**, `day` | returns the to-do with its id |
| `todos_update` | **`id`**, `text`, `done`, `day` | |
| `todos_remove` | **`id`** | |
| `events_list` | `from`, `to` | events of subscribed calendars have no id and cannot be changed |
| `events_add` | **`title`**, **`start`** | |
| `events_update` | **`id`**, `title`, `start` | |
| `events_remove` | **`id`** | |
| `quick_add` | **`text`** | “Dentist tomorrow 3 pm” makes an event, without a time a to-do |
| `timer_get` | | |
| `timer_start` | **`seconds`**, `focus` | |
| `timer_control` | **`action`**: `pause`, `resume`, `stop` | |
| `media_get` | | |
| `media_control` | **`action`**: `play`, `pause`, `next`, `previous`, `seek`; `position` | |
| `sound_get` | | `programs` is only filled while the sound panel is open |
| `sound_set` | `volume` (0–100), `muted`, `device` | |
| `pill_say` | **`title`**, `body` | a message in the pill; `shown` is false when the user does not want to be disturbed |
| `apps_list` | `query`, `limit` | |
| `apps_open` | **`id`** | goes to its window, or starts it |
| `system_get` | | bytes; `cpu` in per cent, only while the processor is on the bar |
| `weather_get` | | |
| `limits_get` | | AI plan limits, per cent used |
| `settings_get` | `key` | as in `config.toml`, such as `bar.hide` |
| `settings_set` | **`key`**, **`value`** | not for what is started or loaded (`bar.pins`, `bar.start_pins`, `bar.icons`, `bar.profiles`, `tools`, `ai.ask_claude`, `ai.ask_codex`), what is remembered of what was copied (`feeds`), and what is sent to others (`search.own`, `weather.town`, `pill.lyrics`) |

With the second switch:

| | Takes | |
|---|---|---|
| `clips_list` | `query`, `limit` | what you copied; login codes Smooth found in messages are left out |
| `clips_add` | **`text`** | |
| `clips_copy` | **`id`** | |
| `clips_remove` | **`id`** | |
| `notifications_list` | `limit` | one in which Smooth finds a login code comes without title and body |
| `notifications_dismiss` | **`id`** | |
| `windows_list` | | with titles |
| `windows_control` | **`id`**, **`action`**: `activate`, `minimize`, `close` | |
| `screen_time_get` | `day` | |

Not there on purpose: shutting down, uninstalling, starting something as administrator, passwords, login codes, the addresses of your calendars, and
the two switches themselves.
