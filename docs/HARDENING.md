# Smooth hardening: Windows acceptance checks

The six hardening changes should be verified in a disposable Windows 11 profile before publishing a new tagged release. Do not run destructive tests on real files or use real API keys. Keep the previous executable and configuration available; start the candidate with `--try` for initial smoke testing.

## Update channel

- Run `smooth.exe --version` and `smooth.exe --update-identity`; the latter must return `fursonek/smooth` and the announced version.
- Confirm the updater uses official releases only. A release and candidate binary must match the exact tag, architecture, digest, and identity.
- Verify update rollback using isolated test files. Existing official versions must still be able to update to the new candidate.

## File safety and Explorer

- Create only disposable files and directories. Exercise ordinary delete, cancel, restore, permanent delete with confirmation, and a destination with a same-name file. Verify the existing destination is not overwritten.
- Test ordinary deletion on removable drive/network fixtures, folder permissions, and archives with existing destination files. Check errors and ensure no unrelated file changes.
- Win+E and explicit Smooth Files actions should open the custom manager. Independently launched native Explorer windows must remain open, including those with multiple tabs.
- Navigate to a folder that cannot be opened in Smooth and verify the native Explorer fallback is offered. Try Shift/right-click and fast desktop clicks; unknown targets must pass through to Windows.

## Gemini and clipboard

- Feed synthetic Gemini/Antigravity quota JSON through `--gemini-statusline`. Verify the saved snapshot excludes extra fields; malformed or oversized input is rejected and stale/expired windows display unavailable.
- Copy harmless sample text and pictures; verify persistent history and stored pictures are DPAPI-protected. Try valid legacy plaintext fixtures and a foreign-account protected fixture. Failure must preserve existing files and never create a plaintext fallback.
- Open or drag a synthetic stored image and check an ordinary temporary export is supplied without decrypting the history file. Confirm cleanup for an eligible old export after restart and normal paste/drag semantics.

## Release gate

Run `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked --keep-going`, `cargo test --workspace --locked`, and `cargo build --release --locked -p smooth-shell` on Windows with required build tools. Record the x64 and ARM64 results separately, and test the executable on desktop interaction before releasing. No release should be tagged or distributed based on a Linux cross-check alone.
