# Smooth AirDrop companion

This independent Windows program is distributed under GPL-2.0-only. The accompanying LICENSE applies to this program. Smooth is a separate GPL-3.0-only application. The two programs exchange JSON lines over standard input and output.

The protocol and radio work is based on [NekoDrop](https://github.com/zheznanohana/nekodrop), including the Rust AirDrop engine by the NekoDrop contributors. Reference checkout [0f4a4e7](https://github.com/zheznanohana/nekodrop/tree/0f4a4e7cfbacf5bff72f5c46279eed88f2025859). Changes for Smooth through 2027-01-01 include a separate CLI, receive pipeline integration, JSON commands and events, RTL8852CE session management, background operation, a restricted radio service and DriverStore-only binding in the distributed version.

The identity proof module includes work from owly-airdrop, copyright (c) 2026 T4T5. The MIT notice is in crates/airdrop-proto/LICENSE.owly. apple_root_ca.der is the public Apple Root CA trust anchor from the same NekoDrop source distribution. It is only used to verify records. No user identity material is included.

Build the independent workspace from its own directory with stable Rust on Windows x64. Populate the locked Cargo cache first. Run `cargo test --offline --locked --workspace -- --test-threads=1` and `cargo build --release --offline --locked -p airdrop-send`. Windows MSVC releases use a static CRT. The source and packaging recipe are also in the [release tag](https://github.com/SharkChili77/smooth/tree/v0.7.3). The installer template must be bound to the SHA-256 of the built companion by the packaging step.

The NekoDrop radio, AWDL tools, Wintun and drivers are external prerequisites. They are not included in this distribution.
