# Changing Smooth

Start with [docs/DESIGN.md](docs/DESIGN.md); it is short and says which rules must hold.

## Building

[Rust](https://rustup.rs) and the Visual Studio C++ build tools are all that is needed.

```
cargo build -p smooth-shell --profile fast     builds in seconds, runs like the release
target\fast\smooth.exe --try                   beside your taskbar, no keys taken
```

Please use `--try` while working. If you do hide the taskbar and something goes wrong, `smooth --restore` brings it back.

## Before you send a change

```
cargo fmt --all
cargo clippy --workspace --all-targets
cargo test --workspace
```

- Logic belongs in `core`, with a test. A bug that can be tested gets a test that failed before the fix.
- A change to a view comes with a picture: `smooth --render home out.png`, dark and light, and once with `pl`, since Polish texts are longer.
- Nothing may run while nothing happens. After a change to timers or animations, look at the processor time of an idle copy.
- Anything near the taskbar must survive `taskkill /F` at any moment.
- `unsafe` stays in `platform`, `compose` and the few window files of `shell`, close to the call that needs it.
- Texts of the interface go through `tr("…")`. English is the key; Polish is in `crates/core/src/pl.txt`, one line each. Another language is
  one more such file.
- New dependencies need a reason. There are few on purpose.

## Making a release

1. Write a section `## x.y.z` at the top of [CHANGELOG.md](CHANGELOG.md). It is the text of the release and what people read before they update.
   Use headings, lists and plain sentences; the program shows nothing else.
2. Set the same version in `Cargo.toml`, and run `cargo check` so that `Cargo.lock` follows.
3. Commit, then `git tag vx.y.z` and `git push origin main vx.y.z`.

[The workflow](.github/workflows/release.yml) compares the three, tests, builds and publishes. Every copy of Smooth offers the new version within six hours,
so try the build before the tag. To take a release back, delete it on GitHub and publish a higher number: nobody goes back to a lower one.

A canary is a test build for the Canary channel, published when there is something to test before a release. Set the version
in `Cargo.toml` to the release it leads to, then tag `vx.y.z-canary.1` (then `.2`, and so on) and push the tag. The same
workflow publishes it as a prerelease, so Stable copies never see it. Its notes are the `## x.y.z-canary.1` changelog
section when there is one, else the `## x.y.z` section. A canary exists only when one is tagged; that is the channel.

Nightly needs nothing: [the nightly workflow](.github/workflows/nightly.yml) builds `main` once a day and republishes the
one rolling `nightly` prerelease, unless main has not moved since the last one. It can also be run by hand from the Actions
tab. The first nightly appears after the first run of that workflow on `main`.

## Reporting a problem

Say which build of Windows you have (`winver`), how many screens and at what scaling, and whether it also happens with `--try`. If Smooth ended by itself,
add `%LOCALAPPDATA%\Smooth\crash.txt`.

## Licence

Contributions to `motion`, `shapes` and `compose` are under MIT or Apache-2.0, at the choice of whoever uses them; everything else is under GPL-3.0.
