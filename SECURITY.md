# Security Policy

## Supported Versions

This repository maintains the security-hardened **Windows 10 & Windows 11** port of [Smooth 0.4.1](https://github.com/fursonek/smooth).

| Version | Supported |
| --- | --- |
| 0.4.1 (Windows 10 & 11 hardened) | Yes |
| Older upstream builds | See upstream repository |

## Reporting a Vulnerability

Please report security issues privately through **GitHub Security Advisories** (the *Security* tab → *Report a vulnerability*) rather than opening a public issue.

Include:
- Windows version and build number (`winver`)
- Steps to reproduce or a minimal proof of concept
- Affected crate/file if known

## Hardening Summary

This edition applies the following security and privacy measures:

- **Hardened GitHub updater:** stays compatible with upstream `fursonek/smooth` releases (toggleable in *Settings → About*, size and SHA-256 verified) over hardened HTTPS only, with the external `gh` CLI subprocess completely removed (no `PATH` hijack or user token reuse). Building with `--features offline` disables update checks entirely.
- **Ephemeral 2FA / OTP codes:** detected one-time codes remain in memory only (45 seconds) and are never persisted in `stash.json`. When copied, clipboard exclusion flags (`ExcludeClipboardContentFromMonitorProcessing`, `Clipboard Viewer Ignore`, `CanIncludeInClipboardHistory = 0`, `CanUploadToCloudClipboard = 0`) are applied.
- **Strict shell/process launching:** `util::open()` enforces an allowlist (local drive paths, `http(s)://`, explicit Windows shell URIs) and blocks UNC paths (`\\server\...`), `file:`, `ms-msdt:`, `search-ms:`, `javascript:`, and control characters. System binaries (`explorer.exe`, `taskmgr.exe`, `cmd.exe`, `powershell.exe`) resolve through `%SystemRoot%`. `uninstall()` rejects command metacharacters.
- **Minimal local storage:** Claude Code statusline integration stores only `rate_limits` in `claude.json` (never `cwd`, `transcript_path`, or `session_id`). Removed calendars prune their orphaned `.ics` cache files. Failed atomic writes remove `.tmp` files. Wi-Fi password buffers are overwritten in memory with `zero_string()`.
- **Hardened HTTPS client:** TLS 1.2/1.3 enforced, cookies and automatic redirects disabled (fail-closed), manual redirect loop (max 5) refusing HTTP downgrade, URL credential rejection (`user:pass@`), SSRF blocking for local/private/link-local/CGNAT (`100.64.0.0/10`) IPv4 and IPv6 addresses, strict `WinHttpCrackUrl` bounds checks, neutral `User-Agent` (`Smooth`), and explicit error past the response size limit.
- **Optional compile-time offline mode (`--features offline`):** completely omits WinHTTP from the binary so zero network DLLs are imported and all outbound requests fail closed.
- **Win32 memory and path guards:** clipboard reads honor `CanUploadToCloudClipboard == 0`, enforce size/pixel caps with checked arithmetic, release global memory on error, validate `l.0 != 0` and `cbData <= 65536` on window messages, reject UNC `IconUri` values, match the exact `%SystemRoot%\explorer.exe` path, validate GitHub profile links and strict ASCII hex colours (including custom picker swatches), and prevent `..` traversal in stash cleanup and image reads.

## Known Trade-offs / User-Controlled Behaviour

- Locally compiled binaries are **not Authenticode-signed**. Release workflows publish `SHA256SUMS.txt` alongside `smooth.exe` so downloads can be verified.
- `crash.txt` stays strictly local in `%LOCALAPPDATA%\Smooth\` and is never transmitted.
- Optional feeds (Open-Meteo weather, `.ics` calendars, GitHub public contributions, custom `https://` AI limit endpoints) only connect when explicitly configured.
- When *Remember what I copy* is enabled, ordinary copied text and images (excluding password-manager entries and 2FA codes) are stored unencrypted locally in `%LOCALAPPDATA%\Smooth\stash.json` and `stash\`.
