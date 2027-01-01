# Write an add-on for Smooth

This guide targets the experimental Add-ons build on Windows. The examples work in an isolated profile. No GitHub account, calendar login or helper program is needed for the first exercise.

| You want to… | Start with |
| --- | --- |
| Display a changing value or download progress | [Transfer in a fresh profile](#try-a-card-locally) |
| Add a form or a task list to an existing island | [Queue in Network](#attach-a-panel-to-an-island) |
| Check, update or start a separate executable | [Companion tool](#manage-a-companion) |
| Show progress and handle button clicks | [Pill and independent windows](#show-a-card-in-the-pill-or-a-separate-window) |
| Show counts or open a conversation | [Messaging apps](#connect-a-messaging-app) |
| Turn a score or respawn timer into a card | [League of Legends and CS2](#show-live-game-data) |
| Supply meetings and reminders | [A local calendar](#supply-a-calendar) |
| Choose which cards share a window | [Orbit Island](#orbit-island) |
| Synchronise private calendars | [CalDAV Calendar](#caldav-calendar) |
| Release an add-on and update it from its own repository | [Publishing](#publish-on-github) |

An add-on **describes** what Smooth can show. A provider **writes** its data. A layout **chooses** the order of the cards. One program can publish a download snapshot and another can supply a calendar. Turning the layout off leaves the calendar and its reminders available. Smooth owns the drawing, controls and notifications.

## Try a card locally

Use a fresh PowerShell window at the root of this checkout. See [building Smooth](../CONTRIBUTING.md#building) for the prerequisites. The following commands create a unique profile and copy three small test add-ons. Keep this PowerShell window for the next steps.

```powershell
cargo build --locked --profile fast -p smooth-shell
if ($LASTEXITCODE -ne 0) { throw 'Build failed' }
$env:SMOOTH_HOME = Join-Path $env:TEMP ("smooth-addons-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $env:SMOOTH_HOME | Out-Null
Copy-Item -LiteralPath .\examples\addons -Destination $env:SMOOTH_HOME -Recurse
$addons = Join-Path $env:SMOOTH_HOME 'addons'
function Write-SmoothSample([string]$Path, [string]$Text) {
    [IO.File]::WriteAllText($Path, $Text, [Text.UTF8Encoding]::new($false))
    $digest = (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash
    [IO.File]::WriteAllText("$Path.sha256", $digest, [Text.Encoding]::ASCII)
}
Start-Process -FilePath .\target\fast\smooth.exe -ArgumentList '--try'
```

1. Open **Settings → Add-ons**. Expand **Transfer** and turn it on. The switch and the disclosure arrow are independent.
2. Select **Pill → Automatic** or switch on **New window**. To group cards together, try the [minimal layout](#minimal-layout) or [Orbit](#orbit-island).
3. The [example snapshot](../examples/addons/transfer/data/transfer.json) reports 720,000,000 of 1,000,000,000 bytes. Look for **film.mp4** and **72%**.
4. Enable **Team agenda**. Find **Plan tygodnia** on Monday at 09:00 in the calendar. Close the Transfer window and check that the meeting is still there.

![Transfer settings in the light German interface, with an English description](images/addons/transfer.png)

*The host is in German. Transfer supplies English defaults and a Polish translation, so the description uses English here.*

## Build your own provider

Give each add-on a stable ID such as `build_status`. Use 1–40 lowercase ASCII letters, digits, underscores or hyphens. Avoid Windows device names such as `con`, `nul`, `com1` and `lpt1`. Smooth accepts up to 64 providers. The directory supplies the ID locally. On GitHub it comes from the asset filename.

```text
<profile>/
  addons.json                     preferences owned by Smooth
  addons/
    build_status/
      manifest.toml
      manifest.toml.sha256
      data/
        build_status.json
        build_status.json.sha256
      bin/                        optional companion files
      locales/                    optional companion resources
```

The profile is `SMOOTH_HOME` when set or `%LOCALAPPDATA%\Smooth` otherwise. **Open folder** in the expanded row opens that add-on’s directory. Smooth also reads the earlier flat layout. Keep only one copy of each ID.

### Create a manifest and a snapshot

Run these commands after the first exercise. They only create a new folder. Choose a different ID if that folder already exists. The `example/…` repositories in this guide are local placeholders.

```powershell
$provider = Join-Path $addons 'build_status'
if (Test-Path -LiteralPath $provider) { throw 'Choose an unused add-on ID' }
foreach ($part in 'data','bin','locales') {
    New-Item -ItemType Directory -Path (Join-Path $provider $part) | Out-Null
}
$manifest = Join-Path $provider 'manifest.toml'
$snapshot = Join-Path $provider 'data\build_status.json'
Write-SmoothSample $manifest @'
name = "Build status"
version = "1.0.0"
repository = "example/smooth-build-status"
description = "Shows the current build and its progress."
accent = "#59c8ed"
tags = ["build", "progress"]

[[options]]
key = "detail"
label = "Show build number"

[i18n.pl]
name = "Stan kompilacji"
description = "Pokazuje postęp bieżącej kompilacji."

[i18n.pl.options.detail]
label = "Pokaż numer kompilacji"
'@
Write-SmoothSample $snapshot @'
{"summary":"Compiling","percent":40,"i18n":{"pl":{"summary":"Kompilowanie"}}}
'@
```

Enable **Build status** and switch on **New window**. Expect **Compiling · 40%**. The shell watches the directory, including `data/`. No restart is required. The sample writes a static value. A real build tool would update the snapshot when progress changes.

### Read a setting and send a notice

Enable **Notifications** and **Show build number** in the provider row. Wait for the first card to appear. The next snippet reads the option and publishes a completed build. The provider chooses how the option affects its data.

```powershell
$prefs = Get-Content -LiteralPath (Join-Path $env:SMOOTH_HOME 'addons.json') -Raw -Encoding UTF8 |
    ConvertFrom-Json
$show = $prefs.items.build_status.options.detail -eq 1
$result = @{
    summary = 'Build passed'
    percent = 100
    notice = 'Build finished'
    i18n = @{ pl = @{ summary = 'Kompilacja udana'; notice = 'Kompilacja zakończona' } }
}
if ($show) { $result.detail = 'Build 1042' }
Write-SmoothSample $snapshot ($result | ConvertTo-Json -Compress -Depth 5)
```

The card should show **100%** and **Build 1042**. A new, non-empty `notice` on an existing card is eligible for a notification. Identical notices and the first snapshot are silent. Delivery depends on Smooth’s notification setting, quiet mode, an available message slot and a five-second interval between add-on notices. A missed notice is not queued. Add-ons have no access to the Windows notification history through this interface.

### Files and integrity

| File inside the add-on | Required content | Limit |
| --- | --- | --- |
| `manifest.toml` | UTF-8 TOML with `name`, `repository` and `version` | 16 KiB |
| `data/<id>.json` | UTF-8 JSON with a non-empty `summary` | 16 KiB |
| `data/<id>.ics` | iCalendar events when `calendar = true` | 2 MiB |
| `<filename>.sha256` | 64 hexadecimal characters for the exact bytes next to it | 80 bytes |

A manifest needs its own checksum even if there is no data file. Hash every data file separately. Line endings, spaces and a byte order mark change the digest. For a production writer, prepare complete temporary files beside the targets and replace the data and checksum in succession. A reader between the two writes can reject that sample. Never recompute a checksum just to suppress a warning about someone else’s download.

**Test rejection.** In your test profile, append a space to `$snapshot` without changing the checksum. The data becomes unavailable. Run the previous `Write-SmoothSample` call to restore a verified file. A bad manifest prevents loading the add-on. A bad snapshot affects that input. A digest check cannot protect against someone who can replace both files.

## Choose fields and settings

| Field | Rules |
| --- | --- |
| `name`, `description` | English defaults. Up to 48 and 320 characters respectively. Description is optional. |
| `repository`, `version` | Exact `owner/repository` and a three-part version such as `1.0.0`. |
| `api`, `min_smooth` | Optional. The current API is `1`. Older manifests default to 1. `min_smooth` is a canonical version like `"0.7.1"`. Both checks apply to discovery, install and update. |
| `panel` | A single destination for an ordinary data card. See [Attach a panel](#attach-a-panel-to-an-island). |
| `tags`, `screenshots` | Up to 10 tags of 24 characters and 6 PNG basenames such as `overview.png`. Reserved for discovery. This build has no store or gallery. |
| `[[options]]` | Up to eight unique ID-like keys. A label can have 48 characters. Use a switch by default, `choices` for 2–4 labels of up to 12 characters, or `max` for a slider from zero through 2–255. CalDAV account options support switches and choices. Set `inline = true` to reuse an option in a panel. |
| `calendar`, `credentials`, `caldav` | Optional flags. CalDAV requires the other two. Use only `calendar` for an ordinary ICS provider. |
| `standalone` | Enable settings and updates for a separately started app with its own UI. Smooth creates no card, Pill entry, floating window or shared island tab. Incompatible with layouts, inbox, calendar, credentials and card styles. |
| `inbox` | An optional host-rendered count for the notification sender selected by the user. Mutually exclusive with calendar, credentials and layout flags. |
| `island` | An ordered list for a layout. Cannot be combined with calendar or credential flags. |

Smooth stores choices as zero-based indices under `items.<id>.options.<key>` in the profile’s `addons.json`. Missing values mean zero, the first choice or off. Read only the fields you need. Keep option IDs and choice order stable across releases. Smooth owns the preferences file.

**Snapshots.** Use up to 64 characters for `summary` and 120 each for `detail` and `notice`. For progress use an integer `percent` from 0 to 100 or `download` with non-negative integer `received` and `total` in the same unit. The total must be positive and at least as large as the received count. Providing both formats invalidates the snapshot. See [Transfer’s manifest](../examples/addons/transfer/manifest.toml) for a choice between MB and MiB. The writer formats the displayed text.

**Languages.** Write English directly on the manifest and snapshot. Add `[i18n.pl]` or another lowercase Smooth locale for translated text. Use `[i18n.pl.options.detail]` for an option label and its translated choices. Match the original number and order of choices. The snapshot can translate `summary`, `detail` and `notice` independently. A translated notice needs a base notice. Missing fields fall back to English. Smooth reads these translations inline. Companion programs may use `locales/` separately.

**Appearance.** Cards follow Smooth by default. To offer a second palette, put `accent` with the top-level keys, then add a style table. Use `#RRGGBB` values and a name up to 16 characters.

```toml
[style]
name = "Lagoon"
background = "#0d1b27"
text = "#f1f8ff"
border = "#2c5063"
```

Users choose the palette in the expanded row. Smooth falls back to its own colours if text contrast is below 4.5:1. High contrast takes precedence. Animation speed, motion style and disabled animations follow Smooth.

## Attach a panel to an island

Use [Queue’s manifest](../examples/addons/queue/manifest.toml) and [snapshot](../examples/addons/queue/data/queue.json) in the trial profile above. The example records settings and actions locally. It never changes network traffic.

1. Add **Network** under **Settings → Islands** if needed. Enable **Queue** in **Settings → Add-ons**, expand it and turn on **Show on the bar**. This defaults to off.
2. Click the Network island. Select **Queue** beside the original graph. The original tab remains available. The **Open** button in add-on settings and the body of a pinned card also open the panel from the Pill.
3. Choose **High**, set the limit to **35** and click **Apply**. Inspect the result with `(Get-Content "$env:SMOOTH_HOME\addons.json" -Raw | ConvertFrom-Json).items.queue.action`. Click **Pause** on one file and check that the key identifies that file.
4. Switch off **Allow actions**. The bars and settings remain available. Smooth removes the saved request, hides provider buttons and rejects further button requests. A companion may have already consumed the previous request.

| Original Network view with the extra tab | Provider panel |
| --- | --- |
| ![Network and Queue tabs in Polish](images/addons/queue-network.png) | ![Two jobs, priority, bandwidth and actions](images/addons/queue.png) |
| ![Expanded controls in German](images/addons/queue-settings-de.png) | ![German panel in light mode](images/addons/queue-de.png) |

### Move a panel

After enabling **Show on the bar**, use **Position** in the expanded add-on row. The manifest supplies the initial destination. The user can move the panel without editing the manifest.

- Choose an island such as **Disks** to attach the panel there. Add that island to the bar if it is hidden.
- Choose **Pill** to pin the card, replacing a previous pin. Press the body of the card to open the full panel.
- Choose **New window** to show the compact card independently. Expand the card and press **Open** to reach the full panel with its rows and actions.

![Queue in a separate window with Open and its two primary actions](images/addons/queue-window.png)

Moving chooses one destination. The separate Pill and window controls can add mirrors afterwards. The profile stores the selection across restarts and compatible updates. Standalone programs still own their native windows.

### Panel contract

```toml
api = 1
min_smooth = "0.7.1"
panel = "network"

[[options]]
key = "limit"
label = "Bandwidth limit (MB/s)"
max = 100
inline = true
```

Add the top-level fields before the first TOML table. Supported destinations are `pill`, `ai`, `network`, `disk`, `memory`, `cpu`, `gpu`, `github`, `screen-time` and `wallpaper`. Choose `pill` to skip the second tab on a native widget. Other destinations need the corresponding island on the bar. Layouts, standalone programs, inboxes, calendars and credential providers cannot claim a panel.

Several providers can share a native widget. Enable **Show on the bar** for each one. The native tab stays visible. Smooth shows one or two provider tabs directly. With three or more, use **Previous** and **Next** to cycle through them in add-on ID order. A missing or invalid snapshot hides only its own tab. Opening a panel directly from settings or the Pill still shows that provider alone. The pinned Pill keeps its single-provider rule.

```json
{
  "summary": "1 download",
  "target": "queue-42",
  "rows": [{
    "title": "Design assets.zip",
    "detail": "720 MB / 1 GB",
    "percent": 72,
    "button": {"key":"pause-assets","label":"Pause"},
    "i18n": {"pl":{"title":"Materiały.zip"}}
  }],
  "actions": [{"key":"apply","label":"Apply"}]
}
```

A snapshot can include up to 24 scrollable rows within the existing 16 KiB limit. Each row has a required title (64 characters), optional detail (120), optional progress (0–100), translations and an optional button. Row and primary button keys must be unique across the snapshot. Include a new target for each new set of jobs. Validate the target and key again in the companion.

The form uses the same translated controls and stored values as the expanded settings row. Edits persist immediately. Use a button for explicit submission. For the full Queue example, one request looks like this.

```json
{"key":"apply","target":"queue-42","request":"1798759886545053500","values":{"mode":2,"limit":35}}
```

Only declared inline controls contribute to `values` while the panel is enabled. Missing or invalid values resolve to zero. The field is omitted for ordinary buttons without inline values. Consumers should ignore unknown optional fields. By default the latest request replaces the previous one. To preserve successive clicks, [opt in to ordered actions](#process-actions-in-order). Store the last handled request ID, check the current target, and publish the result as a new verified snapshot. Keep secrets and free-form private messages out of settings and request files. Use an independent companion for private input.

### Reply to a panel action

A provider can include an optional `reply` in its next snapshot. Smooth shows the message in place of the detail line and includes it in the accessible panel name. Use `ok` for the outcome and describe the result in words. The English message and each translation can contain up to 120 characters. Keep the snapshot’s `target` unchanged and echo the exact `request` string. A new click, a different target or revoking action permission hides the old reply. Omit `reply` from the next snapshot to restore the detail line. A missing reply means the outcome is unknown.

After clicking **Apply** in Queue, run this once in the same trial PowerShell session. It acknowledges the example request without performing a download. Click **Pause** to see the acknowledgement disappear.

```powershell
$p = (Get-Content "$env:SMOOTH_HOME\addons.json" -Raw | ConvertFrom-Json).items.queue
$a = $p.action
if (!$p.enabled -or !$p.panel -or $p.block_actions -or $a.key -cne 'apply' -or
    $a.target -cne 'queue-42' -or $a.request -cnotmatch '^[0-9]{1,39}$') { throw 'Expected Queue Apply' }
$path = Join-Path $addons 'queue\data\queue.json'
if ((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -ne [IO.File]::ReadAllText("$path.sha256").Trim()) {
    throw 'Invalid snapshot digest'
}
$snapshot = [IO.File]::ReadAllText($path) | ConvertFrom-Json
if ($snapshot.target -cne $a.target) { throw 'Snapshot changed' }
$reply = @{ request = $a.request; ok = $true; message = 'Demo settings received'
            i18n = @{ pl = 'Odebrano ustawienia demonstracyjne'; de = 'Demo-Einstellungen empfangen' } }
$snapshot | Add-Member -NotePropertyName reply -NotePropertyValue $reply -Force
Write-SmoothSample $path ($snapshot | ConvertTo-Json -Depth 10 -Compress)
```

For an error, send `"ok": false` and an actionable message, for example `"File moved. Refresh the list."`. Do not copy raw service errors, tokens or local paths into the message. The reply is the provider’s report. Smooth cannot independently confirm a remote operation.

### Process actions in order

Add `queued_actions = true` at the top level of a **new** card or panel manifest. The default is `false`. An update cannot silently switch delivery modes. Use a fresh installation when changing the contract. The Queue sample above uses the default mode.

In this mode, Smooth writes `items.<id>.pending` in `addons.json` instead of `action`. Each entry has the same request shape as above. Treat a missing array as empty. A provider with two pending clicks might see the following.

```json
{"pending":[
  {"key":"apply","target":"queue-42","request":"101","values":{"mode":2,"limit":35}},
  {"key":"pause-assets","target":"queue-42","request":"102","values":{"mode":2,"limit":35}}
]}
```

1. Read only `pending[0]`. Check that the provider is enabled, actions are allowed and the key, target and values still make sense. Save the outcome by request ID so a restart or delayed settings write cannot repeat the operation.
2. Publish the outcome with the same snapshot target and an updated SHA-256. For the first click, include `"reply":{"request":"101","ok":true,"message":"Settings applied"}`. A failure with `ok: false` also finishes that request. Leave the reply in the snapshot until Smooth removes the head.
3. Wait until `pending[0]` changes before processing the next click. An early reply for `102` cannot remove `101`. Smooth owns the settings file. The provider only writes its snapshot.

Smooth keeps up to **16 pending requests per provider**. The panel and expanded settings show the count. At capacity, action buttons disappear until a slot opens. Saved requests survive a restart. Disabling the add-on, turning off its panel or revoking **Allow actions** clears its pending work. A new snapshot target discards requests for the old target. This cannot cancel work already started by a provider. If a provider stops responding, revoke permission before restarting it to discard its backlog.

## Use an independent window owned by the add-on

Set `standalone = true` in the manifest for a companion that draws its own interface. Smooth still validates the manifest and stores options. It neither installs nor starts an executable. Start the companion separately and have it read `items.<id>.enabled` and `options` from `addons.json`. Hide its windows and stop processing when disabled. This mode does not consume a widget snapshot. Changing between a card and a standalone app requires reinstallation.

```toml
name = "Independent panel"
repository = "example/panel"
version = "1.0.0"
standalone = true

[[options]]
key = "appearance"
label = "Appearance"
choices = ["Original", "Smooth"]
```

### Optional clock button and bottom docking

[Smooth Keyboard 1.0.1](https://github.com/damian5602/smooth-keyboard/releases/tag/v1.0.1) demonstrates both features. Its [manifest](https://github.com/damian5602/smooth-keyboard/blob/v1.0.1/keyboard.toml) offers **By clock** and **Own island**. The [companion](https://github.com/damian5602/smooth-keyboard/blob/v1.0.1/src/native.rs) registers the button, responds to clicks and withdraws its dock request when the panel floats. The [original keyboard](https://github.com/fursonek/smooth/pull/2004) is by @Battataa.

An enabled standalone companion in `addons/<id>/bin` can place a button after the clock without creating a Pill card or notch tab. Find the `SmoothShellHost` window whose title matches the absolute profile path. Check for the `SmoothAddonStatusV1` window property before registering.

1. Set `SmoothStatusHost` on your listener window to the host HWND. Set `SmoothStatusIcon` to one Segoe icon code point in the private use range U+E000 through U+F8FF. For a keyboard use U+E765.
2. Post `WM_APP + 4` to the host with your listener HWND in `wParam`. Smooth resolves the executable location and uses the localized manifest name for the tooltip. Keep a separate button until the host acknowledges registration.
3. Handle `WM_APP + 5` on your listener. Verify that `wParam` matches the host HWND. An `lParam` of 1 confirms attachment, 0 restores the separate button, and 2 means the user pressed the button.
4. Remove both properties and post the registration message again to detach. If the clock is hidden or unavailable, keep the separate button accessible.

For a full bottom panel, check `SmoothAddonDockV1`, set `SmoothDockHost` on the visible panel to the same host HWND and post `WM_APP + 3` with the panel HWND in `wParam`. Repeat after resizing. Clear that property and notify again on close or undock. Smooth measures the actual panel and extends its drawing area above it. The normal AppBar reservation policy still applies. Trial mode leaves the Windows work area alone.

### Stop a listener when the user quits Smooth

Smooth owns the windows it draws. An external listener owns its own process. To follow the lifetime of a Smooth session, use the same hidden window that `smooth.exe --quit` targets. Its class is `SmoothShellHost` and its title is the profile directory. Use the same absolute `SMOOTH_HOME` path in both programs, or the default `%LOCALAPPDATA%\Smooth`.

```text
host = FindWindowW("SmoothShellHost", profileDirectory)
on each listener poll:
    current = FindWindowW("SmoothShellHost", profileDirectory)
    if host exists and current differs from host:
        stop accepting work, finish pending writes and exit
    host = current
```

A listener started first can wait for the bar to appear. Once attached, it exits when that session ends. Start the listener again for the next session. Keep a separately opened preview independent. Never close programs by executable name or use this window lookup as authentication.

[The VPN listener](https://github.com/damian5602/smooth-vpn/blob/v1.1.2/src/bridge.rs) implements this pattern. Its [Windscribe example](https://github.com/damian5602/smooth-vpn/blob/v1.1.2/ADAPTATION.md#windscribe-example) also shows how an external client can supply connection status and available destinations without adding provider code to Smooth.

## Show a card in the Pill or a separate window

The same verified snapshot can appear in the Pill, a small independent window, the shared island or all three. The user decides which surfaces to enable. A provider cannot open arbitrary native windows, set their screen coordinates or execute a command.

![Transfer settings showing the Pill modes and the independent window switch](images/addons/options.png)

| Setting | Behaviour |
| --- | --- |
| **Pill → Off** | The default. Notices remain an independent choice. |
| **Automatic** | A data card appears while its percentage is below 100 or its unread count is positive. Among simultaneous activities the lowest add-on ID in alphabetical order wins. |
| **Pinned** | The card remains available even at 100%. Pinning a different provider switches the previous pin off. A pin takes precedence over automatic cards. |
| **New window** | A separate floating window for this provider. Hover to expand, click the body to keep it open and click again to collapse. Several providers can have windows at once. |

Smooth’s existing alerts, volume indicator, timers, media, imminent meetings and busy agents keep their priority. The provider returns when the Pill is free. On a vertical bar the compact ring expands on hover. Windows use the main screen, avoid other Smooth surfaces and hide if there is no room, in game mode or under full-screen coverage. Turning off Orbit leaves these windows and the Pill available.

### A window with two buttons

Use the **Transfer** copy from the first exercise. Expand its settings and enable **New window**. Choose **Automatic** to show the same progress in the Pill. No Orbit installation is required. Run the snippet in the test profile’s PowerShell window.

```powershell
$transfer = Join-Path $addons 'transfer\data\transfer.json'
Write-SmoothSample $transfer @'
{
  "summary": "Archive.zip",
  "detail": "720 MB / 1 GB",
  "download": {"received":720, "total":1000},
  "target": "job-42",
  "actions": [
    {"key":"pause", "label":"Pause", "i18n":{"pl":"Wstrzymaj"}},
    {"key":"cancel", "label":"Cancel", "i18n":{"pl":"Anuluj","de":"Abbrechen"}}
  ]
}
'@
```

| Horizontal Pill | Independent window |
| --- | --- |
| ![A transfer at 72 percent with Pause and Cancel](images/addons/pill.png) | ![The same snapshot expanded in a separate light window](images/addons/window.png) |

| German button labels | Compact vertical bar |
| --- | --- |
| ![A light Pill with German Pause and Cancel actions](images/addons/pill-de.png) | ![A ring with the current value on the vertical bar](images/addons/pill-up.png) |

Click **Pause** once and inspect the request written by Smooth.

```powershell
$file = Join-Path $env:SMOOTH_HOME 'addons.json'
$action = (Get-Content -LiteralPath $file -Encoding UTF8 -Raw | ConvertFrom-Json).items.transfer.action
$action | Select-Object request, target, key
```

Expect a new `request` string, `target = job-42` and `key = pause`. This sample has no download manager attached. The click supplies a request to a running provider. To handle it in your program, read the initial request marker on startup, then watch `addons.json` for replacements. Here is the dispatch logic in pseudocode.

```text
on preferences changed:
    p = read preferences for my own add-on ID
    if p.action is missing or p.action.request == last_seen: return
    last_seen = p.action.request
    if not p.enabled or p.action.target != current_job.id: return
    if p.action.key == "pause": pause the current job
    if p.action.key == "cancel": ask for confirmation before cancelling
    publish the new snapshot and its checksum
```

- A snapshot accepts up to two primary buttons plus one optional button per panel row. Each needs a unique `key` in the add-on ID format and a label of 1–16 characters. Keep translated labels short. `i18n` maps language codes to labels.
- `target` is an optional ID for the current job, conversation or other object. Change it when the object changes. Smooth rechecks the target and key against the current snapshot before saving the request.
- By default, `action` is a single slot for the latest request. Providers can opt in to [ordered actions](#process-actions-in-order). Rapid clicks can overwrite one another. Keep operations idempotent and avoid replaying an old request after a restart. Validate the target again in the companion. Local preference files can be edited. Never pass values from them to a shell.
- To show the result, publish the next snapshot with updated labels, such as **Resume** after a pause. A provider can remove the buttons when the job ends. A calendar without a snapshot can show its next event. For CalDAV, **Refresh** requests a sync for active accounts.

### Preview without installing anything else

Use the test profile from the first exercise and its verified snapshot. The optional `snapshot` parameter requires a matching `.sha256`. Without that parameter these views use fictional sample data for ordinary providers.

```powershell
.\target\fast\smooth.exe --render pill-addon pill.png en addon=transfer "snapshot=$transfer" scale=2
.\target\fast\smooth.exe --render addon-window window.png light addon=transfer "snapshot=$transfer" scale=2
```

## Connect a messaging app

Choose one source. Smooth can show a count derived from Windows, or your companion can provide app-specific information through its own authorised connection.

### A local count from Windows

An author can add `inbox = true` to the root of a manifest. This is the complete declaration for that kind of card.

```toml
name = "Message count"
repository = "example/message-count"
version = "1.0.0"
inbox = true
```

Enable the Home notification list. When the application has a notification, expand the add-on and select its sender. Only one sender is selected at a time. Click the selected sender again to clear it. Choose **Pinned** or **New window**. The card counts current, unmuted Windows notifications for that sender. **Open** follows Smooth’s existing action for the most recent matching notification.

A Windows notification count can differ from an app’s unread count. Muted senders and denied notification access yield no messages. The preference stores the selected application identifier. Smooth does not export message bodies or notification IDs to the provider. This mode ignores provider JSON and cannot request credentials, a calendar or a layout.

### An app’s own unread count

A companion with an authorised API connection can publish its own count and actions. For example, [Telegram’s TDLib](https://core.telegram.org/tdlib) supports a signed-in client. The [WhatsApp Business Platform](https://developers.facebook.com/documentation/business-messaging/whatsapp/about-the-platform) targets business messaging. For personal desktop notifications, start with the local Windows option above. For Steam, check the [Steamworks Web API](https://partner.steamgames.com/doc/webapi_overview) for the specific data you need. A local download counter requires a source that actually exposes it.

```json
{"summary":"Team chat","detail":"Mentions","unread":3,"target":"thread-82","actions":[{"key":"open","label":"Open"},{"key":"mute","label":"Mute"}]}
```

![A fictional team chat count with Open and Mute buttons](images/addons/chat.png)

`unread` is a non-negative 32-bit integer. Publish zero to clear the activity when there is no other work in progress. Use an opaque local target. Leave messages, sessions and keys out of the snapshot. Your companion implements **Open** and **Mute**. The host has no service-specific client.

## Show live game data

Reuse the sample writer and the test copy of Transfer. Choose **Pinned** for a score without a percentage. Use **New window** for a separate desktop view or include `widgets` in your layout. The following examples are simulated inputs. No game client, receiver or configuration file ships with the add-on system.

| League of Legends | Counter-Strike 2 |
| --- | --- |
| ![The local team leads 21 to 17 with eight seconds until respawn](images/addons/league.png) | ![Counter-Terrorists lead 8 to 5 in round 14 with C4 planted](images/addons/cs2.png) |

### League of Legends

A companion can use [Riot’s Live Client Data API](https://developer.riotgames.com/docs/lol#game-client-api_live-client-data-api) during a match. Read `activeplayername` and `playerlist` from `https://127.0.0.1:2999/liveclientdata/`. Match the active Riot ID to exactly one player. Sum `scores.kills` by team, putting the local team first. When `isDead` is true, round `respawnTimer` up to whole seconds. Clear the timer when the player returns. Stop reading when the match ends.

```powershell
Write-SmoothSample $transfer '{"summary":"LoL · 21 – 17","detail":"Respawn in 8 s","i18n":{"pl":{"detail":"Odrodzenie za 8 s"}}}'
```

### Counter-Strike 2

Use a separate, opt-in [Game State Integration receiver](https://github.com/Counter-Strike-HUD/gsi-documentation/blob/main/STRUCTURE.md). Bind it to loopback, use a per-installation token, verify it before processing packets and keep it out of snapshots. The companion owns its game configuration. Smooth never edits game files.

1. Read `map.team_ct.score` and `map.team_t.score`. Convert the zero-based `map.round` to the displayed round number.
2. Use `player.team` and `player.state.health` only when `player.steamid` matches `provider.steamid`. Keep the last known local team when spectating.
3. Map `round.bomb` or `bomb.state` to planted, defused or exploded. Request a **Next round** notice on a confirmed round advance or local return to life. A death alone is insufficient. Clear `notice` between repeated events. Do not invent a respawn countdown.

```powershell
Write-SmoothSample $transfer '{"summary":"CS2 · CT 8 – 5 T","detail":"Round 14 · C4 planted","notice":"C4 planted"}'
```

Only publish changes. Replace stale scores with a disconnected or final state when the source stops. These surfaces do not draw on game icons or over exclusive full-screen games. The host’s quiet mode and notification settings still apply.

## Supply a calendar

Copy the [Team agenda manifest](../examples/addons/agenda/manifest.toml) and the [weekly event](../examples/addons/agenda/data/agenda.ics) as a starting point. Set `calendar = true` with the root keys. Write `data/<id>.ics` and its checksum. Use stable event UIDs. Keep names and event details out of source control unless they are demonstrably fictional.

Smooth imports the enabled source into the existing calendar and reminders. A layout with `widgets` can show the next event when there is no JSON card. A user who only needs a public ICS subscription can also use Smooth’s existing calendar settings.

## Orbit Island

Paste `https://github.com/damian5602/smooth-orbit` into **Settings → Add-ons**. Select **Next**, review the [published manifest](https://github.com/damian5602/smooth-orbit/blob/v1.1.0/orbit.toml), install and enable it. Orbit uses only its manifest. Its appearance and behaviour are implemented by the shell.

![Orbit expanded in dark mode with the Smooth palette selected, Hover and Floating active](images/addons/orbit.png)

*Switch from Smooth to Lagoon, or change Floating to Notch. The activation switch is independent of the expanded settings.*

### Minimal layout

For a fully local layout, run this in the PowerShell window from the first exercise. Skip this step if Orbit is already installed. A second layout conflicts even when the first is disabled.

```powershell
$layout = Join-Path $addons 'week'
if (Test-Path -LiteralPath $layout) { throw 'Layout folder already exists' }
New-Item -ItemType Directory -Path $layout | Out-Null
Write-SmoothSample (Join-Path $layout 'manifest.toml') @'
name = "Week"
version = "1.0.0"
repository = "example/smooth-week"
island = ["clock", "calendar", "widgets"]

[[options]]
key = "open"
label = "Expand on"
choices = ["Hover", "Click"]

[[options]]
key = "shape"
label = "Shape"
choices = ["Floating", "Notch"]
'@
```

Enable **Week**. A layout must include `clock`. Each entry can appear once. Other entries are `music`, `weather`, `calendar`, `system`, `network`, `battery` and `widgets`. Availability depends on device and data. `calendar` shows today’s agenda. `widgets` inserts cards contributed by enabled providers. Layouts select built-in views and their order. A TOML file cannot define a new renderer.

Expand **Week** in Settings. Choose **Click** and **Notch** to attach the island to the screen edge. Enable **Transfer** and use the dots or wheel to reach its card. The same buttons work in the island and in the independent window. Disable **Week** to close the island while leaving the other window open.

Orbit uses `open` for hover or click, `shape` for floating or notch, and `activity` for automatic or manual compact content. The switches `hide_calendar`, `hide_stats` and `hide_widgets` hide groups. The [Orbit source](https://github.com/damian5602/smooth-orbit/tree/v1.1.0) shows the option definitions and translations.

## CalDAV Calendar

Paste `https://github.com/damian5602/smooth-caldav` and review the [CalDAV manifest](https://github.com/damian5602/smooth-caldav/blob/v1.3.2/caldav.toml). It declares `calendar = true`, `credentials = true` and `caldav = true`. This combination uses the host’s specific CalDAV account flow. Other protocols should publish a local snapshot or ICS file.

![Light theme sample showing the DAV URL input, one account, a refresh button and local and automatic colours](images/addons/caldav.png)

1. Enable **CalDAV Calendar**. Enter the final HTTPS DAV URL, for example `https://cloud.example.org/remote.php/dav/`. Avoid credentials, tokens, query strings and fragments in the URL. Press **Enter** or **+** and use the Windows prompt. Prefer a read-only test account and app password.
2. Smooth checks the login and discovers calendars using read-only HTTPS requests. If the check fails, verify the final URL, credentials and permissions. A successful check stores the credential in Windows Credential Manager. Expand the account. Repeat for a second account if needed.
3. Download `SmoothCalDAV.exe` and `SmoothCalDAV.exe.sha256` from [release 1.3.2](https://github.com/damian5602/smooth-caldav/releases/tag/v1.3.2). Put them in the **test profile’s** `addons/caldav/bin/`. Smooth only downloads the manifest. The program requires .NET Framework 4.8. Review its source and verify the download before choosing to run it.

```powershell
$helper = Join-Path $addons 'caldav\bin\SmoothCalDAV.exe'
$expected = (Get-Content -LiteralPath "$helper.sha256" -Raw).Trim()
$actual = (Get-FileHash -LiteralPath $helper -Algorithm SHA256).Hash
if ($actual -ne $expected -or $actual -ne 'C17A53474B64CC37BB648F9F3341F294995CEA450AE09303DCB3960D826FC4DC') {
    throw 'Unexpected SmoothCalDAV.exe for v1.3.2'
}
Start-Process -FilePath $helper -ArgumentList '--listen' -WindowStyle Hidden
```

4. Check the calendars you want. New calendars start unselected. **A** follows the server colour and otherwise uses the Smooth accent. A chosen swatch overrides it locally. Neither colours nor events are written back to the server.
5. A changed selection or **Last sync → Refresh** requests an account sync. Confirm the expected server when prompted. After the first successful sync in that session the helper follows the account’s interval of 5, 15 or 60 minutes, or manual. Look-ahead options are 30, 90 or 365 days. Failed refreshes preserve the last successful time and events.
6. Stop the listener before starting the helper without arguments for its separate panel. **Refresh list** discovers calendars and server colours. **Sync now** fetches events for active accounts. Use `& $helper --stop` to stop the background listener separately. The listener also [stops with the matching Smooth profile](#stop-a-listener-when-the-user-quits-smooth).

### Account data and privacy

Smooth writes account preferences to `items.caldav.accounts`. The companion reads the request marker for each account and writes these files under `addons/caldav/data/`, each with a matching digest.

| File | Purpose |
| --- | --- |
| `caldav.collections.json` | Discovered calendars, addresses and server colours, up to 512 KiB |
| `caldav.<account-key>.ics` | Selected events for that account, up to 2 MiB |
| `caldav.sync.json` | Last attempt, success, request marker, status and count by account, up to 128 KiB |

See [Profile.cs](https://github.com/damian5602/smooth-caldav/blob/v1.3.2/Profile.cs) for the companion’s data contract. The profile stores addresses and metadata in plain text. Calendar files can contain private event details. The saved secret is a Windows credential named `Smooth/Addons/<id>/<account-key>`. Generic credential providers use `Smooth/Addons/<id>`. Other programs running as the same Windows user may have access. Exclude real profiles from repositories, screenshots and release archives.

## Publish on GitHub

1. Use one public repository per add-on. Replace the sample repository with your exact `owner/repository`. Give the manifest a canonical version such as `1.0.0`. Retain the same add-on ID between releases.
2. Test in a new profile. Include a README with the data format, permissions, screenshots made from sample data and any companion installation steps. Publish checksums for independently downloaded files.
3. Create a stable release tagged `v1.0.0` or `1.0.0`. Attach exactly one TOML file, `<id>.toml`. For the tutorial, copy `manifest.toml` to `build_status.toml` before uploading. The default branch alone is insufficient. Additional assets may include images and a separately verified helper.
4. Paste the repository URL into a fresh Smooth profile. Check the preview and install. The installer verifies the asset path, size, version and GitHub SHA-256, saves `manifest.toml` and its checksum, then creates `bin/`, `data/` and `locales/`. New installations start disabled. Supply the actual data separately.
5. Publish a higher version, then use **Refresh** and **Update now**. The installer preserves data and preferences. Keep the ID, base name, repository, flags, action delivery mode, panel destination and ordered layout stable. Preserve existing option IDs, types, slider maxima, inline placement and English choice order. New choices can be appended within the limit. For a change to the integration type, document a fresh installation. Helper binaries have a separate update cycle.

## Manage a companion

[tools/companion.ps1](../tools/companion.ps1) is optional. Run it from a trusted checkout in PowerShell on Windows. The Smooth application has no script runner. Starting a native helper gives it your ordinary Windows permissions. The add-on switches govern what Smooth displays and records. They cannot sandbox the executable.

Install the provider manifest through Smooth first. The tool uses the current `SMOOTH_HOME` or `%LOCALAPPDATA%\Smooth`. Supply `-ProfilePath` to select a different profile explicitly. Use the same profile for the bar and companion. The following example uses the keyboard. Check the actual release and replace the asset name if a newer version is available.

```powershell
$tool = '.\tools\companion.ps1'
$provider = @{ Id = 'keyboard'; Executable = 'SmoothKeyboard.exe' }
& $tool @provider -Action Update -Repository damian5602/smooth-keyboard -Asset SmoothKeyboard-1.0.1-windows-x64.zip
& $tool @provider -Action Status
# Enable the provider in Smooth before starting.
& $tool @provider -Action Start
& $tool @provider -Action Restart
& $tool @provider -Action Stop
```

- **Update** installs or replaces the executable only on request. For upgrades, stop the listener, update the manifest in Smooth, then run Update. It uses GitHub CLI (`gh`) for the latest stable release and checks the installed manifest against the GitHub asset digest. It requires the exact release URL, a SHA-256 digest and a size of 1 byte to 64 MiB. A direct EXE must match the requested name. For ZIP files the tool reads only `<id>/bin/<name>.exe` and its `.sha256` and verifies both the archive and the inner program. A successful update leaves the program stopped.
- **Status** checks the manifest and EXE sidecars and lists PIDs at that profile’s exact executable path. A changed checksum or missing file raises an error. Verify the publisher separately before running an executable.
- **Start** requires an enabled provider and runs `--listen`. **Restart** and **Stop** use the companion’s cooperative `--stop` protocol. A standalone window must be closed first. A timeout reports failure without forcing termination. For helpers that implement it, `-Demo` adds `--demo` to the listener. Quit detection is the listener’s responsibility as described above.
- **Offline check**. Run `.\tools\test-companion.ps1`. It substitutes release metadata and inert bytes in a fresh temporary profile. It checks installation, replacement, disabled starts, mismatched hashes, a mismatched release and preservation of data.

## Roll back an update

**Settings → Add-ons → expand the provider → Roll back** restores the previous manifest. Check both versions shown on the button row. Smooth verifies the installed manifest and the SHA-256 of `manifest.toml.previous`, then checks that the current version was a compatible update of that manifest. The button appears only when there is a compatible older copy. This restores one version. Options, calendars, saved credentials and provider data stay in place.

Executable updates are separate. Stop the listener first. The companion tool keeps the previous distinct EXE and its checksum beside the installed pair. Restore it only if you trust that version and it matches the manifest you intend to use.

```powershell
& $tool @provider -Action Stop
# Restore the corresponding manifest in Smooth if necessary.
& $tool @provider -Action Rollback
& $tool @provider -Action Status
```

Rollback verifies both pairs and leaves the executable stopped. It consumes the saved EXE. An older version may have bugs or be unable to read data written by a newer version. Back up your profile before downgrading. Local checksums detect accidental changes. An application with write access to both a file and its checksum can replace both.

## Report connection status

A provider may publish `addons/<id>/data/<id>.status.json` and its `.sha256` sidecar. Keep the UTF-8 JSON within 1 KiB. For example, in the trial session run the following command.

```powershell
Write-SmoothSample (Join-Path $addons 'queue\data\queue.status.json') '{"state":"connected"}'
```

Use `connecting`, `connected`, `offline` or `error`. Refresh the file at least once a minute while online. The expanded settings row uses the verified file’s modification time. After 120 seconds it reports **Not available** on the next clock refresh. A missing report leaves the connection state unspecified. The separate **Activity** timestamp comes from the last verified snapshot, calendar or sync report. It does not confirm that a process is running. Existing providers work without this file.

### Detect a stalled listener

To opt in, include the listener’s own numeric process ID in the status file, for example `{"state":"offline","pid":1234}`. Refresh the status from the event loop that needs to remain responsive, even when the VPN tunnel is offline or the keyboard is hidden. On normal exit write `{"state":"offline"}` without a PID.

Smooth checks that the process is still running from this add-on’s `bin` folder and started no later than the report. With a matching live process it rechecks every 30 seconds. When the report is older than 120 seconds, the next check shows **No response** and records the incident. A missing process, a reused PID or a PID outside that folder cannot trigger this diagnosis. A recent report clears the warning. Sleep, heavy load and delayed disk writes can also delay reports. Smooth never stops or restarts the process automatically.

[VPN 1.1.2](https://github.com/damian5602/smooth-vpn/releases/tag/v1.1.2) reports tunnel state. [Keyboard 1.0.1](https://github.com/damian5602/smooth-keyboard/releases/tag/v1.0.1) reports whether the keyboard has found its host. [CalDAV 1.3.2](https://github.com/damian5602/smooth-caldav/releases/tag/v1.3.2) summarises account outcomes during this session. A responsive listener may report an offline service.

**Error history** keeps the last five detected problems for each provider in `addons.json`. Entries contain a timestamp and a category for a missing response, connection, data file, panel action, update or calendar sync failure. Smooth omits service messages, event contents and credentials. Use **Delete** beside the history to clear it. Use the existing per-account sync reports for CalDAV details.

## Diagnose and remove

| Symptom | Check |
| --- | --- |
| `API` or `Smooth < min_smooth` | Use a compatible host and add-on. Changing the version string cannot add missing host support. |
| `SHA-256`, `UTF-8` or `> 16 KiB` | Check the file, sidecar, encoding and byte length. Verify both files after writing. |
| `TOML`, `JSON` or `rows / panel` | Check required fields, types and bounds. Rows need a panel declaration. |
| Missing add-on | Check the ID, unknown TOML fields, byte limits and checksum. Look for another add-on with the same repository, name in any locale or layout ownership. |
| Settings visible, no card | Enable the provider. Choose **New window**, **Pinned** or a layout with `widgets`. Check the JSON filename, contents and digest. |
| No completion notice | Publish an initial snapshot, then a different notice. Check provider and Smooth notification switches and quiet mode. |
| CalDAV lists calendars but has no events | Select a calendar, run the verified listener with the same profile, confirm the server and request a refresh. Inspect **Last sync**. |
| Update unavailable | Check that the release is stable, the version is higher, there is one TOML asset and the GitHub digest is available. |

Disable the add-on, stop its companion and move the add-on directory out of `addons/`. Disabling preserves account preferences and credentials. Remove unneeded credentials through Windows Credential Manager and handle cached event files separately. To end the isolated Smooth session, run `.\target\fast\smooth.exe --quit` from the same PowerShell window with the test `SMOOTH_HOME` still set.

## Check the translated interface

These are native `--render settings-addons` previews with sample data. The German host labels and English add-on fallbacks exercise the same layout in both themes.

| Orbit in light mode | CalDAV in dark mode |
| --- | --- |
| ![German Orbit settings with appearance and activation choices](images/addons/orbit-de.png) | ![German CalDAV settings with a sample account and calendar colours](images/addons/caldav-de.png) |
