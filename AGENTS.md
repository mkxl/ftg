# AGENTS.md

## Commands
- Use the pinned nightly toolchain from `rust-toolchain.toml` (`nightly-2026-12-16`, edition 2024); do not assume stable Rust works.
- Fast verification: `cargo fmt --check`, `cargo clippy --all-targets --all-features`, then `cargo test`.
- Unit tests live in separate test modules under `src/tests/` (rooted at `src/tests.rs` via `#[cfg(test)] mod tests;` in `src/main.rs`), rather than inline alongside production modules, and run via `cargo test`.
- The headless process regression in `tests/server_startup.rs` launches the built CLI with a private runtime directory and terminates only its own child.
- Optional Nix entrypoint: `nix develop` provides the pinned Rust toolchain (via `github:mkxl/flake-rs` using `oxalica/rust-overlay` from `rust-toolchain.toml`, no manual `sha256` needed; run `nix flake update flake-rs` if bumping to a newer date not yet in `flake.lock`); `nix build` builds the crate via crane.

## Architecture
- This is a single binary crate, not a workspace. `src/main.rs` only parses `CliArgs` and dispatches.
- Default CLI behavior is connect mode: no subcommand calls `Client::connect`; `ftg serve` runs only the server.
- Connect mode starts a separate `ftg serve` process in its own Unix session for an absent or refused socket. The child signals successful initialization on a private pipe; the client bounds the wait and can attach to a concurrent starter. The server survives its clients. Only connect mode queries the terminal size.
- The endpoint is `$XDG_RUNTIME_DIR/ftg/server.socket`, falling back to `/tmp/ftg-<uid>/server.socket` when `XDG_RUNTIME_DIR` is unset. Use only private, user-owned runtime directories. Server startup locks the directory while binding or reclaiming a refused socket; never unlink a live listener, symlink, or non-socket.
- Existing file buffers are keyed by `(dev, ino)` and missing paths by their absolute path through the nearest existing canonical parent. Missing files open empty without writing to disk. Closing a window evicts buffers and identity entries no longer used by any tab, including inactive tabs; late loads for evicted IDs are ignored.
- Movement clamps regions to the rope’s grapheme bounds. Edits map ordered regions to collapsed result cursors in the edited coordinates. Each window lazily retains a fallback view for draws without an active tab.
- Runtime flow is `Server` -> `WindowMap`/`BufferMap` -> `Window` -> `ViewStateSet`/`View`; a 15 ms tick in `Server::step` handles key-map timing, refreshes logs only when a window is showing logs, and redraws only invalidated windows or elapsed UI deadlines.
- Resize events are coalesced per window and applied immediately before its next draw (ignoring unchanged dimensions); the render interval uses `MissedTickBehavior::Skip` instead of replaying overdue frames, and unchanged draws suppress redundant title commands and empty socket writes.
- Each draw records the earliest scrollbar hide time returned by `mkutils::ScrollView::render()` for the tabs and active editor. The window redraws when that time arrives and recomputes it from the new frame.
- Finite one-shot background work (such as buffer loading) is modeled as data-driven `Task` / `TaskOutput` enums wrapping payload structs (`LoadBuffer`, `BufferLoaded`) in `src/task.rs` and scheduled via `TaskQueue` in `src/task_queue.rs` (`push_task` / `get_next_task_output`, bounded by `config.max_concurrency` clamped to at least 1), with completed outputs applied on the main loop in `Server::on_task_output`.

## Config And Commands
- The built-in default config is defined as inline MKL via `indoc::indoc!` in `Config::try_default` (`src/config.rs`) and parsed with `to_value_from_mkl_slice`; update it with any config schema/key binding changes.
- User config is loaded with `--config-file` as MKL (`to_value_from_mkl_reader`) and must deserialize into `Config` in `src/config.rs`.
- Editor commands are serde-tagged as snake_case in `src/command.rs`; command enum changes must match MKL `binding.command` values.
- Logging is configured via `LoggingArgs` (`--log-file`, `--tokio-console`, `--tokio-console-port`); JSON logging is enabled (defaulting to stderr in `serve` mode and a random temp file in auto-started server mode).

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

## Code Constraints
- `Cargo.toml` denies Rust warnings and denies Clippy `all`, `cargo`, `nursery`, and `pedantic`; expect new warnings to fail `cargo clippy`.
- Formatting is customized in `rustfmt.toml` (`max_width = 120`, crate-level import grouping), so run rustfmt instead of hand-wrapping to defaults.
- `crossterm` is patched to a specific git revision in `Cargo.toml`; avoid changing the dependency source unless that is the task.
