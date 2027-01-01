# Contributing to the Linux Port

Thank you for helping improve this unofficial community Linux port of [Smooth](https://github.com/fursonek/smooth). Please also read the upstream guide in [`../CONTRIBUTING.md`](../CONTRIBUTING.md).

## Guidelines

1. **Keep upstream untouched:** Place Linux-specific code, scripts, and documentation under `linux/`. Do not modify upstream Windows crates unless coordinating with upstream.
2. **Never commit private data or build artifacts:** Do not commit `.dev/`, `target/`, `artifacts/`, personal `config.toml`, `clipboard.key`, `stash*.json`, screenshots, or logs.
3. **Avoid personal paths:** Use portable paths (`~`, `$XDG_CONFIG_HOME`, repo-relative paths) in code, tests, and docs.
4. **No new dependencies without justification:** Prefer standard library and existing GNOME/Ubuntu runtime interfaces. Any new Rust dependency must pass `cargo-deny check all` and `cargo-audit`.
5. **Security & privacy:**
   - Never invoke subprocesses through a shell (`shell=True` / `sh -c`) with untrusted input.
   - Verify IPC peer credentials and preserve `0700`/`0600` file permissions for private data.
   - Keep `unsafe` minimal, documented, and audited.
   - Never add telemetry, background polling while idle, or unrequested network calls.
6. **Respect licensing:** Keep `GPL-3.0-only` headers/attribution intact and preserve the `MIT OR Apache-2.0` license of `motion`, `shapes`, and `compose`.

## Checks Before Submitting a PR

```bash
cd linux
cargo fmt --check
cargo clippy --all-targets --locked
make test
make package
```

Also run `shellcheck`, `bandit`, `cargo-audit`, `cargo-deny check all`, and relevant isolated compositor tests (`tests/headless`, `tests/rollback`, etc.) whenever changing shell scripts, Python launchers, dependencies, or Shell extension code. Do not run tests that alter your live GNOME session or Ubuntu Dock settings outside the isolated test harness.
