# AGENTS.md

## Commands
- For routine verification, run `lint` from the repository root. Its Rust workflow formats in place, runs Clippy across all targets and feature combinations, and runs tests using `cargo +nightly`.
- For builds requiring the exact project toolchain, use `rust-toolchain.toml` (`nightly-2026-12-16`, edition 2024); `lint` uses the rolling nightly instead.
- `cargo test scroll_after_edit` exercises edits followed by keyboard or wheel scrolling before the next window tick.
- Unit tests live in separate test modules under `src/tests/` (rooted at `src/tests.rs` via `#[cfg(test)] mod tests;` in `src/main.rs`), rather than inline alongside production modules, and run via `cargo test`.
- `cargo test --test scroll_offset` exercises the simultaneous edit/resize edge case through a window draw without starting a server.
- `cargo test gutter_scroll` checks the rendered manifest row after default keyboard, wheel and gutter-toggle events, using a terminal emulator on the window socket output.
- Optional Nix entrypoint: `nix develop` provides the pinned Rust toolchain (via `github:mkxl/flake-rs` using `oxalica/rust-overlay` from `rust-toolchain.toml`, no manual `sha256` needed; run `nix flake update flake-rs` if bumping to a newer date not yet in `flake.lock`); `nix build` builds the crate via crane.

## Architecture
- This is a single binary crate, not a workspace. `src/main.rs` only parses `CliArgs` and dispatches.
- Default CLI behavior is connect mode: no subcommand calls `Client::connect`; `ftg serve` runs only the server.
- The client starts a server automatically if `/tmp/ftg.socket` is not accepting connections, waits 25 ms, then connects.
- The server always binds `/tmp/ftg.socket` and removes an existing socket path before binding.
- Runtime flow is `Server` -> `WindowMap`/`BufferMap` -> `Window` -> `ViewStateSet`/`View`; a 15 ms tick in `Server::step` handles key-map timing, refreshes logs only when a window is showing logs, and redraws only invalidated windows or elapsed UI deadlines.
- Resize events are coalesced per window and applied immediately before its next draw (ignoring unchanged dimensions); the render interval uses `MissedTickBehavior::Skip` instead of replaying overdue frames, and unchanged draws suppress redundant title commands and empty socket writes.
- `Window::on_view_action` dispatches cursor movement, deletion, and scrolling to the active editor view. Only `ViewAction::Scroll` refreshes scroll bounds. It passes the latest pending terminal size (or the applied size) to `WindowRenderState::get_buffer_area`, which uses the same tab, status-bar, and gutter layout as drawing without consuming the pending resize.
- Keyboard scroll commands pass a `mkutils::Direction` and count to the active editor. Wheel input converts to a direction once and chooses the editor or tab list using the last drawn window areas; calculating new editor bounds must not replace those hit targets. The editor uses `ScrollViewState::scroll`; the tab list uses `scroll_along_axis` for a one-column horizontal step or one tab-height vertical step.
- Each draw records the earliest scrollbar hide time returned by `mkutils::ScrollView::render()` for the tabs and active editor. The window redraws when that time arrives and recomputes it from the new frame.
- When the editor viewport narrows enough to clip previously fitting text (for example, when showing tabs), the horizontal scrollbar appears for its normal timeout. Widening the viewport clamps the horizontal offset to the new scroll range.
- `View::update_scroll_view_state` passes the buffer content size and final viewport size together to `mkutils::ScrollViewState::set_latest_sizes` before the gutter or editor reads the offset. Keep view lookup free of size updates: clamping against the old viewport can discard an offset that would be valid after layout.
- When refreshing bounds, the editor resets the scrollbar timer only when the current content width fits the old viewport but exceeds the new, nonempty viewport.
- Editor horizontal offsets and `Buffer::content_size().x` are in Ratatui terminal cells; rope positions, selections, and edit ranges are in extended graphemes. LF/CRLF render as a selectable space, other controls reserve an unstyled blank cell (no tab expansion), and zero-width graphemes occupy no cells. A partially visible wide glyph fills its visible cells with spaces in its selection style. Actual terminal glyph widths may differ from Ratatui's.
- `Buffer` lazily caches the widest displayed line and sparse cell-to-grapheme checkpoints. Unit-width prefixes can seek directly by grapheme; after the first non-unit width on a line, checkpoints bound the width scan to one 256-grapheme interval before the viewport. `rope_mut` invalidates the cache on edits and `set_rope` on load. Rebuilding after a change visits the whole buffer (only chunk lengths and newline indices for entirely single-byte text); unchanged redraws reuse the cache.
- Finite one-shot background work (such as buffer loading) is modeled as data-driven `Task` / `TaskOutput` enums wrapping payload structs (`LoadBuffer`, `BufferLoaded`) in `src/task.rs` and scheduled via `TaskQueue` in `src/task_queue.rs` (`push_task` / `get_next_task_output`, bounded by `config.max_concurrency` clamped to at least 1), with completed outputs applied on the main loop in `Server::on_task_output`.

## Config And Commands
- The built-in default config is defined as inline MKL via `indoc::indoc!` in `Config::try_default` (`src/config.rs`) and parsed with `to_value_from_mkl_slice`; update it with any config schema/key binding changes.
- User config is loaded with `--config-file` as MKL (`to_value_from_mkl_reader`) and must deserialize into `Config` in `src/config.rs`.
- Editor commands are serde-tagged as snake_case in `src/command.rs`; command enum changes must match MKL `binding.command` values.
- Logging is configured via `LoggingArgs` (`--log-file`, `--tokio-console`, `--tokio-console-port`); JSON logging is enabled (defaulting to stderr in `serve` mode and a random temp file in embedded-server `connect` mode).

## Style Guide
- Separate runs of assignments (including `let` bindings) from runs of standalone function or method calls with a blank line.
- Follow the existing `mkutils::Utils` extension style for small conversions and control flow (`.ok()`, `.some()`, `.output_ok()`, `.check_present()?`, `.pipe_into(...)`) instead of spelling out obvious `Ok(...)`/`Some(...)` wrappers.
- Keep module-local behavior in inherent `impl` blocks with small private helpers and `const` names for fixed labels, durations, and defaults.
- New collection/state holder types commonly expose `empty()` constructors; use `derive_more::Constructor` when the code needs a field-wise `new` constructor.
- Prefer `const fn` for trivial accessors when possible; existing accessors return references directly rather than adding extra abstraction.
- Match local import aliases such as `anyhow::Error as AnyhowError` and `std::io::Error as IoError`; avoid introducing inconsistent `Result` type aliases.
- Use `camino::Utf8Path` / `camino::Utf8PathBuf` consistently for filesystem paths instead of `std::path::Path` / `PathBuf` (converting via `.as_std_path()` only at external API boundaries that require `&std::path::Path`).
- Existing code uses early-return `let ... else` for absent optional state and logs/drops recoverable per-window/per-file errors instead of crashing the server loop.

## Agent Maintenance
- Every agent change must review `AGENTS.md` and update it in the same change whenever commands, tests, architecture, config behavior, style conventions, or workflow constraints change, keeping agent documentation in sync with the code.
- When reviewing a feature branch, flag concrete mkutils bugs or missing APIs that would remove an ftg workaround. Record the affected branch and call site, proposed upstream behavior, regression case, and code ftg could drop. Check the current mkutils version first; distinguish fixes already available from new work, and optional simplifications from merge blockers.

## Code Constraints
- `Cargo.toml` denies Rust warnings and denies Clippy `all`, `cargo`, `nursery`, and `pedantic`; expect new warnings to fail `cargo clippy`.
- Formatting is customized in `rustfmt.toml` (`max_width = 120`, crate-level import grouping), so run rustfmt instead of hand-wrapping to defaults.
- `crossterm` is patched to a specific git revision in `Cargo.toml`; avoid changing the dependency source unless that is the task.
