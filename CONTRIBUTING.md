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
- Put interface text through `tr("…")` and [check the translations](#translations).
- New dependencies need a reason. There are few on purpose.

## Translations

Use the English text as the key. Run these commands from the workspace root.

```
cargo run --locked -p smooth-i18n -- pending
cargo run --locked -p smooth-shell -- --render audit target/i18n/previews
```

The first command works even when the app cannot build. It lists problems with source locations and
writes missing lines to `target/i18n/pending/<tag>.txt`. Fill them in and add them to
`crates/core/src/<tag>.txt` as `English key = translation`. Rerun the check until it passes.
Keep placeholders such as `{}` and `{name}` in each form. For counts, use `plural(n, tr("{} item|{} items"))`.
Separate forms with `|` (two in English, three in Polish, one in Chinese, Japanese and Korean).

The checker reads Rust syntax, including common UI calls and the date and search tables. When introducing
a new UI helper or a table of indirect keys, extend the visitor in `tools/i18n/src/main.rs` and its tests.
Review computed text manually. The second command renders the sample screens in every language in dark
and light mode and flags visible text that exceeds its box. Inspect the PNGs for clipping and overlap.

For a new language, add one row to [locales.rs](crates/core/locales.rs) and use the pending file to
start its catalogue. Use a short native name and the kebab-case tag of the enum variant. Auto tries
the Windows display tag, then its primary language, then regional formats, then English.
Choose a rule by how numbers behave, not just by the number of forms. For a new rule, add its count
in `catalogue.rs` and selection in `src/i18n.rs`. Check dates, search aliases and the rendered picker.

## Making a release

1. Write a section `## x.y.z` at the top of [CHANGELOG.md](CHANGELOG.md). It is the text of the release and what people read before they update.
   Use headings, lists and plain sentences; the program shows nothing else.
2. Set the same version in `Cargo.toml`, and run `cargo check` so that `Cargo.lock` follows.
3. Commit, then `git tag vx.y.z` and `git push origin main vx.y.z`.

[The workflow](.github/workflows/release.yml) compares the three, tests, builds and publishes. Every copy of Smooth offers the new version within six hours,
so try the build before the tag. To take a release back, delete it on GitHub and publish a higher number: nobody goes back to a lower one.

## Reporting a problem

Say which build of Windows you have (`winver`), how many screens and at what scaling, and whether it also happens with `--try`. If Smooth ended by itself,
add `%LOCALAPPDATA%\Smooth\crash.txt`.

## Licence

Contributions to `motion`, `shapes` and `compose` are under MIT or Apache-2.0, at the choice of whoever uses them; everything else is under GPL-3.0.
