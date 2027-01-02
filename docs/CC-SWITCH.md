# Codex limits and daily tokens

Add **AI limits** to the bar in the Islands settings. In **Settings → AI limits**, enable either of the following sources. Both are off by default.

## CC Switch · Codex

This needs a Windows build of [CC Switch with the optional quota pipe](https://github.com/farion1231/cc-switch/issues/11286). A build without that endpoint will show **Not connected**. Signing into the Auth Center alone cannot enable it.

### Changes on the CC Switch side

- Add the Windows-only `src-tauri/src/codex_quota_ipc.rs` module. Start it after startup has settled in `src-tauri/src/lib.rs`. Enable Tokio I/O utilities and the `Win32_Security_Authorization` feature of `windows-sys`.
- Enumerate Auth Center Codex accounts, including those without a provider card. Read the existing per-account cache. CC Switch handles authentication and background refresh, honoring its manual-query preference.
- Serve a display-only snapshot over the owner-only local pipe `\\.\pipe\CCSwitch.CodexQuota.v1`. Accept `GET /v1/codex/quota\n` with a single LF. Return one UTF-8 JSON line with `version: 1`, `app: "codex"` and an `accounts` array. The companion change documents the fields in `docs/codex-quota-pipe.md`.

### Enable the pipe

Fully quit CC Switch, including the tray process. In PowerShell, from the folder containing the compatible executable, use the file name of your build.

```powershell
$env:CC_SWITCH_CODEX_QUOTA_PIPE = '1'
Start-Process -FilePath '.\cc-switch.exe'
```

The value `1` requests aliases. Use `names` only if you want the Auth Center login and workspace in the panel. Any local application running as the same Windows user can then read those labels, including email addresses. To disable the endpoint, clear the variable and restart CC Switch.

Enable **CC Switch · Codex** in Smooth. Each managed account starts with a separate numbered ring. Per-account visibility and the existing used/remaining preference still apply. If another source already displays the same account, hide the extra row in settings. Open the island to check each window, reset time, plan and account status. A dash means the reading is missing. In manual mode, refresh from the Auth Center. Smooth does not need access to CC Switch's database or OAuth files.

## Codex · Tokens

This independent switch enables the seven-day chart, even without CC Switch. The value at the top is today's total across local accounts. It is a local estimate. Usage on other devices and sessions deleted from disk cannot be included.

Smooth reads Codex JSONL files in `sessions` and `archived_sessions` under `CODEX_HOME`, defaulting to `%USERPROFILE%\.codex`. It groups token records by local calendar day. It takes `last_token_usage.total_tokens` or falls back to input plus output, with no second addition for cached input or reasoning. A repeated cumulative counter within the same rollout is counted once. When an archived file has the same name, the larger copy wins. A trailing partial line waits for its newline. An asterisk flags a partial scan after a file access error.

The scanner keeps offsets and token counts in memory. It does not persist or transmit conversation text. It runs on the existing limits worker and schedule.

## Preview with synthetic data

```powershell
smooth --render island-ai rings.png cc-demo
smooth --render widget-ai details.png cc-demo light
smooth --render widget-ai login.png cc-demo cc-error zh-cn
```
