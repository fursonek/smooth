# Layout flags and overflow app priority

This experimental change adds fixed-width layout flags to the existing status island and makes app overflow items movable onto the bar. Other input languages keep their ISO code. The flag label includes the Windows language name for screen readers.

The app context menu offers Show first on the bar. It pins the chosen app and moves it before the existing pins, preserving them. Dragging a previously unpinned app onto the bar explicitly pins that app; unrelated running apps stay unpinned. Dropping inside the overflow list before entering the bar leaves ordering unchanged.

Keyboard updates use existing shell language and foreground-window notifications, without a periodic polling timer or new hooks. No new dependencies or configuration fields are introduced. New UI strings have Russian translations and English fallback entries in the other catalogs.

## Checks on Windows x64

- cargo fmt --all: passed.
- cargo test --workspace --locked --profile fast: 277 passed, 3 ignored.
- cargo build -p smooth-shell --locked --profile fast: passed.
- cargo clippy --workspace --all-targets --locked --profile fast: passed with two warnings in unchanged event-handler code.
- git diff --check: passed.
- Dark and light bar renders inspected. The modified EXE runs with the existing profile, whose settings file was byte-identical across the final restart.

![Russian layout in dark mode](images/creative-relab-ru.png)
![English layout in light mode](images/creative-relab-en-light.png)

## Still needs hands-on validation

This should remain a draft until real pointer dragging and language switching have been tried. The UI automation tool could not bind to session windows. Multi-monitor mixed DPI, elevated windows, old consoles and TSF/IME profiles have not been verified. Flags represent the language region, not the physical key arrangement; variants of the same language need an optional text mode. Escape cancellation after entering the bar is a follow-up.

Related input-language proposals already exist: #1260, #1117 and #1046. The flag rendering is an alternative presentation; this change does not claim to replace their broader IME support. The overflow priority behavior is separate from Start-menu pin reordering requested in #687.
