# Contributing

Start with [docs/DESIGN.md](docs/DESIGN.md) and [SECURITY.md](SECURITY.md) for the architecture and hardening rules.

## Building

[Rust](https://rustup.rs) (1.90+) and the Visual Studio C++ Build Tools on Windows are all that is needed.

```powershell
cargo build -p smooth-shell --profile fast     # fast local build
target\fast\smooth.exe --try                   # beside your taskbar, no keys taken
```

Please use `--try` while working. If you hide the taskbar and something goes wrong, `smooth.exe --restore` brings it back.

## Before sending a change

```powershell
cargo fmt --all --check
$env:RUSTFLAGS = "-Dwarnings"
cargo clippy --workspace --all-targets --locked
cargo test --workspace --locked
```

- Logic belongs in `core`, with unit tests. Bug fixes should include a regression test.
- View changes should be checked visually with `smooth.exe --render <view> out.png` (dark, light, and `pl`).
- Nothing should poll or spin while idle.
- Any taskbar handling must survive `taskkill /F` at any moment.
- Keep `unsafe` confined to `platform`, `compose`, and the minimal window modules in `shell`.
- Route UI strings through `tr("…")` and add matching Polish entries in `crates/core/src/pl.txt`.
- Avoid adding unnecessary dependencies.
- Keep Windows 10 compatibility (`build < 22000`), do not re-introduce the external `gh` CLI fallback, and keep `--features offline` working cleanly.

## Making a release

1. Update the top `## x.y.z` section in [CHANGELOG.md](CHANGELOG.md).
2. Set the matching version in `Cargo.toml` and run `cargo check` so `Cargo.lock` stays in sync.
3. Commit, then push a tag `vx.y.z`.

The [release workflow](.github/workflows/release.yml) verifies version agreement, runs all tests, compiles `smooth.exe`, generates `SHA256SUMS.txt`, and publishes the GitHub release.

## Reporting issues

Include your Windows build (`winver`), monitor count and scaling, and whether the issue reproduces with `--try`. If Smooth crashed, inspect `%LOCALAPPDATA%\Smooth\crash.txt` (do not post private data).

## Licence

Contributions to `motion`, `shapes`, and `compose` are licensed under MIT or Apache-2.0; all other crates are licensed under GPL-3.0.
