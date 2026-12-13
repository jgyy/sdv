# sdvbot: repository rules

A bot that plays Stardew Valley (Rust, `src/`) through a SMAPI mod (C#, `bridge/`). See README.md for how it works.

## Rust rules (every change must keep these green)

| Rule | How it is kept here |
|---|---|
| Language version | Stable toolchain pinned in `rust-toolchain.toml`; `edition = "2021"` in `Cargo.toml` |
| Style and lint | `cargo fmt --check` (house style in `rustfmt.toml`: 200 columns) and `cargo clippy --all-targets -- -D warnings` |
| Static typing | `#![deny(warnings)]`, `#![deny(missing_docs)]` and `#![deny(clippy::missing_docs_in_private_items)]` in `src/lib.rs` and `src/main.rs`; `#![deny(warnings)]` in `tests/all/main.rs` |
| Docstrings | `///` on every item, private ones too (fields: a lower-case fragment; the rest: a sentence), `//!` on modules; `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps` must pass (and with `--document-private-items`) |
| Error handling | `Result<T, E>` and `?`; error types derive `thiserror::Error`; no `unwrap()`/`expect()` outside tests (`#![deny(clippy::unwrap_used, clippy::expect_used)]`, tests allowed by `clippy.toml`) |
| Resource management | RAII: files and sockets close on `Drop` |
| Data models | `serde` / `serde_json` with `#[derive(Serialize, Deserialize)]` for every model: what is written to disk (`days.jsonl`, `seasons.jsonl`, `season.json`, the notes in `memory.json`: `Memory::note_as` / `recall_as`) and what the bridge sends (`world`, `data`, `data::extra`, menus, shop stock, `/npcs`, `/island`, answers). Bridge models read leniently: `#[serde(default)]` plus a `base::lenient` reader on each field, so a missing or mistyped field is its default; a bridge shape that differs from the model goes through a private `Raw...` struct and `#[serde(from = ...)]`. `serde_json::Value` is left only where JSON is open-ended: the bridge's answers before they are read into a model, `Menu::raw` (for the log), outgoing action parameters, and the memory's note store (scalars and tiles; structured notes go through `note_as`) |
| Package manager | cargo, with `Cargo.toml` and `Cargo.lock` committed |
| CLI | `clap` derive API with subcommands and typed arguments (`src/cli.rs`: `run`, `status`, `service <action>`, `route [FROM TO \| order START STOP..]`, `agenda [all]`, `seeds [SEASON DAY GOLD TILES]` ...) |
| Progress bars | `indicatif` for long command-line work (`sdvbot route`) |
| Run | `cargo run --release -- <cmd>` |
| Tests | `#[cfg(test)]` unit tests beside the code, integration tests in `tests/all/`; run with `cargo test --release` |
| `.gitignore` | ignores `/target` |

## Project rules

- No source file over 1,000 lines and no directory over 10 files (`tests/all/test_size.rs` enforces both, for `bridge/` too).
- Internal modules are `pub(crate)`; only what `main.rs` and `tests/` use is public (and documented).
- The bot runs on Linux and macOS. What differs between them (where Steam and the game are, how Steam is started, how
  running programs are listed, what keeps the machine awake) is a method of `Os` in `src/host/os.rs`, so both systems'
  answers are tested on either; nothing else asks which system it is. Scripts keep to bash 3.2 (what macOS ships).
- Verify changes against the live game (see README "Running 24/7"), not only with tests.
