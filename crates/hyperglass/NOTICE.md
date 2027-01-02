# smooth-hyperglass

The HyperGlass engine of RustyFiles (`crates/rf-glass`), MIT, Copyright (c) 2026 Özer Güzel (gelenmedya).
See `LICENSE`. Imported from the `rustyfiles-main` source snapshot of January 2027.

The shader header and `lib.rs` credit the optical model to tomacco/amazing-glass (MIT, (c) 2026 Ivan Tomac).

Changes made by Smooth:

- `LookParams::lighting` (scales the rim light and inner dark line; 50 is the original look).
- `set_session_only`: fail instead of falling back to capture that hides windows from screenshots.
- `set_full_rate`: do not pace click-through glass windows as background windows.
- `on_state_change`: a callback, so the program does not poll.

Internal names (thread names, log messages, `RUSTYFILES_*` variables, the window mark) are unchanged.
The window mark lets Smooth and RustyFiles leave each other's glass out of their captures.
