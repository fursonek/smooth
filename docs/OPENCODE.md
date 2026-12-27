# OpenCode in Smooth

Smooth reads the plan limits of [OpenCode](https://github.com/anomalyco/opencode) from the computer it runs on and shows them with
the other AI limits: as a ring on the bar, and as a card with the numbers, the reset times and the pace under
*AI limits* when the island is clicked. Smooth has no OpenCode account and never signs in; it only reads what OpenCode keeps
locally.

The source is on by default and can be switched off under *Settings → AI limits → OpenCode*, or in `config.toml`:

```toml
[ai]
opencode = false
```

OpenCode has to be the desktop app (`%APPDATA%\rune-opencode.stable` and its like): the state it writes is where Smooth learns
whether the free models are limited and where the local server of the app listens. The command line server's message log is read
for the estimate described below.

## What is shown

OpenCode appears as one account, `OpenCode`, in the AI limits panel and on the bar.

| Plan | Window | Value |
|---|---|---|
| OpenCode Go | `rolling` (5 hours), `weekly` (7 days), `monthly` (30 days) | The percentage and reset time OpenCode's own usage call reports |
| Free | `Free` | 0% left and a reset countdown while limited; otherwise an estimate of the daily allowance used |

With a Go plan present, the Free window is only added while it is used up (99.5% or more), so the panel is not cluttered by a
free window that is mostly unused. Without a Go plan, the Free window is always there — an OpenCode account is visible on the
bar as long as the desktop app is installed and the source is on.

The ring on the bar follows the usual rules. With the default *What is left*, it starts full and empties as the limit is used.
In the small rings style it stays dim until 80% is used, turns amber above 80% and red above 92%; in the other styles it takes
the accent colour below 80%. In the rings style the name of the plan sits next to the ring; in the other styles the name follows
*Names too* as for every other source.

## The free models

OpenCode does not publish a remaining percentage for its free models. What it does write is the moment the limit is reached and
when it comes back: after a `429` with `provider.free-limit`, the desktop app stores `{"resetAt": <Unix ms>}` under `free-limit`
in its state database. Smooth turns that into:

- **Limit in force** (`resetAt > now`): the `Free` window is 100% used (0% left) with `resets_at = resetAt` and a window length
  of `resetAt - updated_at`. The panel shows the countdown; if the app has not refreshed it for over 30 minutes, the panel also
  says how long ago it was last seen.
- **Limit over or never reached**: the `Free` window is an estimate.

### How the estimate is worked out

In `%USERPROFILE%\.local\share\opencode\opencode.db`, the `session_message` table holds one row per assistant message. A row
counts as a request to a free model when its JSON `data` has no `error` and has `model.providerID == "opencode"`. (Rows with an
error — including the `429` that announces the limit — are not counted.)

```
recent = free requests with time_created in [now - 24 h, now]
cap    = free requests in the 24 hours before the most recent "provider.free-limit" error,
         if that error is no older than 30 days and at least 20 requests were counted
         250 otherwise
used   = min(99.0, 100 * recent / cap)
```

The estimate deliberately stops at 99%: only OpenCode itself can say a plan is used up, and that is what the `free-limit` state
is for. When the limit really is reached, the row is replaced by the exact "0% left + reset time" view.

This is a heuristic. The real allowance is not a fixed number — request sizes, models and the current free-tier rules all
change it, and the free quota is enforced per network address, so other devices on the same connection share it. A day that used
fewer or more requests before hitting the limit becomes the new divisor only after the next limit is hit. Expect the estimate
to be too high on some days and too low on others; the reset time shown while limited is exact.

## Where Smooth reads

| Path | What is read | Why |
|---|---|---|
| `%APPDATA%\rune-opencode.stable\opencode.sqlite` | Query on `state` where `name = 'opencode.global.dat'`: keys `free-limit` and `rune.outbox.sidecar_url` | Whether the free limit is in force, and the address of the local server |
| `%USERPROFILE%\.local\share\opencode\opencode.db` | `session_message` rows of assistant messages from the last day, plus the newest `provider.free-limit` error time | Counts requests to free models for the estimate |
| `%USERPROFILE%\.config\opencode\service.json` | The `password` string | Basic-auth password for the local server's usage call |

The Go limits are fetched from `GET http://127.0.0.1:<port>/api/experimental/usage/limits` with `Authorization: Basic
base64("opencode:" + password)`. Only loopback addresses are used, the request has a 2 s connect and 3 s read timeout, reads at
most 1 MiB, and only plain HTTP on `127.0.0.1`/`localhost` is allowed (`platform/web.rs::local`). If the call fails or its
`data` is `null`, there is no Go plan and only the Free window is shown.

Both databases may be locked by the running OpenCode app. Smooth first tries to open them directly; if that fails, it copies
the database and its `-wal`/`-shm` files to `%TEMP%\smooth-opencode-<pid>`, reads the copy, and removes the folder. Nothing is
ever written to OpenCode's files.

Nothing here is sent anywhere except the loopback request above.

## Configuration

`config.toml`, section `[ai]`:

| Key | Default | Meaning |
|---|---|---|
| `opencode` | `true` | Read OpenCode limits from this PC |

The rest of the AI settings (`detail`, `count`, `number`, `warn`) apply to OpenCode like to every other source.

## Code map

| Where | What |
|---|---|
| `crates/core/src/usage.rs` | `opencode_go`, `opencode_free`, `opencode_free_estimate`, `opencode_request`, tests `reads_opencode` and friends |
| `crates/platform/src/opencode.rs` | `present`, `desktop`, `free_use`, `usage_limits`, `read_rows`; tests for password, Basic auth and request counting |
| `crates/platform/src/web.rs` | `local` — HTTP restricted to loopback |
| `crates/shell/src/jobs.rs` | `limits()` — combines Go, the exact free limit and the estimate |
| `crates/shell/src/views/bar.rs` | Rings on the bar, and the name next to them in the rings style |
| `crates/shell/src/views/settings.rs` | The switch under *Settings → AI limits* |
| `crates/core/src/lang/*.txt` | Translations of the two new settings strings |

## Tests

```powershell
cargo test -p smooth-core opencode
cargo test -p smooth-platform opencode
cargo test -p smooth-shell
```

The shell test `search::tests::everything_has_a_translation` checks that all 16 language files cover every string.
