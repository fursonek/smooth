# Third-Party Notices & Licensing

## Project License & Authorship

This repository is an **unofficial community fork** of [Smooth](https://github.com/fursonek/smooth) by **fursonek** and upstream Smooth contributors. It is not affiliated with, endorsed by, or maintained by the upstream project.

- **Original project (`crates/`, root workspace, upstream Windows shell):** Licensed under the **GNU General Public License v3.0 only (`GPL-3.0-only`)** — see [`../LICENSE`](../LICENSE).
- **Reusable upstream crates (`crates/motion`, `crates/shapes`, `crates/compose`):** Dual-licensed under **`MIT OR Apache-2.0`**, preserved unchanged.
- **Linux port (`linux/`):** Community modifications for Ubuntu / GNOME Shell 50 / Wayland, distributed under **`GPL-3.0-only`** as a derivative work reusing `smooth-core` and upstream view sources. Copyright and attribution for all original upstream code remain with their original authors (`fursonek` and Smooth contributors).

## Bundled Font Assets

All bundled fonts live in `linux/extension/` and are registered privately in Smooth's Pango font maps without changing system font settings.

| File | SHA-256 | Source & License |
| --- | --- | --- |
| `selawk.ttf` | `e9d98518d8ac2817782a9a382430463a2e0793ea68350b695bb727d9a830ee1c` | [Microsoft Selawik 1.01](https://github.com/microsoft/Selawik/releases/tag/1.01) — Copyright 2015 Microsoft Corporation, **SIL Open Font License 1.1** ([`extension/Selawik-LICENSE.txt`](extension/Selawik-LICENSE.txt)). Reserved Font Name: `Selawik` (unmodified original font files). |
| `selawksb.ttf` | `0a9e9d0549a10f24bef9b3a29e06fe6e0b5c21e7a784c503b048a307841a7783` | Same as above (Semibold, unmodified). |
| `selawkb.ttf` | `f0db5e174a90e0956ad7d2844bdca1d5e6da92ec65b2c04e57ba9b180668c904` | Same as above (Bold, unmodified). |
| `SmoothSymbols.ttf` | `bd349c16495d72b685363e8e7b80b0901cfe1ad973f4dd10511abd5cfcae21f6` | 107 icon glyphs derived from [Microsoft Fluent UI System Icons](https://github.com/microsoft/fluentui-system-icons) — Copyright (c) 2020 Microsoft Corporation, **MIT License** ([`extension/Fluent-LICENSE.txt`](extension/Fluent-LICENSE.txt)). |

## Optional Runtime Assets (Not Committed to Git)

When built locally with optional bundled OCR packages, `tesseract`, `eng.traineddata`, and their Debian copyright notices (`tesseract-ocr` and `tesseract-ocr-eng`, **Apache-2.0**, Copyright Hewlett Packard Company / Google Inc.) are copied into `target/package/ocr/` only. Fresh clones use the distribution's `tesseract-ocr` and `tesseract-ocr-eng` packages on `PATH`.

## Rust Dependencies

All 75 crates in `linux/Cargo.lock` originate exclusively from `https://github.com/rust-lang/crates.io-index` and are verified via `cargo-deny` (`linux/deny.toml`) against the following allow-listed SPDX licenses:

- `GPL-3.0-only` (project & `smooth-core`)
- `MIT`
- `Apache-2.0`
- `BSD-3-Clause`
- `0BSD`
- `Unicode-3.0`
- `Zlib`

External data attribution:
- Weather data (when enabled by the user): [Open-Meteo](https://open-meteo.com) (CC BY 4.0).
