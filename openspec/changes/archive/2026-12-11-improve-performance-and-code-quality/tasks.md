# Tasks

## 1. Test-suite cleanup (no production behaviour change)

- [x] 1.1 Trim `src/rex/fixtures/block_inspect.json` to the fields `Inspect` reads. Delete the unused `whoami.json` and `select_no_client.txt`. Inline the `core_whoami*.json` replies. Verify `cargo test rex` passes.
- [x] 1.2 Gate `tmux::fake` and its re-exports behind `#[cfg(test)]` in `src/tmux/mod.rs`. Move the `stash_command_overlays_snapshot_options` test into `commands/float.rs`. Verify `cargo build --release` and `cargo test` pass.
- [x] 1.3 Slim `src/tmux/fake.rs`:
  - add `window_mut`
  - share the active-pane fixup
  - add a default float-geometry const
  - use `..Default::default()` in `sample_tree`
  - merge the `move_pane_to_new_*` logic
  - drop self-tests that are fully covered by float tests, keeping the swap/zoom semantics tests

  Verify `cargo test` passes with no lost scenario coverage.
- [x] 1.4 Add a `preset_keymap()` helper. Rebuild the picker test fixtures in `state/tests.rs` and `ui/tests.rs` with `..Default::default()`. Merge the three tiny-terminal tests into one. Verify `cargo test picker` passes and the insta snapshots are unchanged.
- [x] 1.5 Fix vacuous and weak tests:
  - `find_smart_uppercase_does_not_match_lowercase_only` should move the cursor away first
  - rename the misnamed rex test at `rex/tests.rs:86`
  - remove the redundant `starts_with` assertions in `rex_integration.rs`
  - drop the dead `floating_supported` checks
  - remove the duplicated `#[cfg(test)]` in `state.rs`

  Verify each fixed test fails when its feature is deliberately broken, then passes.
- [x] 1.6 Deduplicate the config-validation cases across `schema.rs`, `settings.rs`, `tests/config_load.rs` and `tests/cli_errors.rs`, keeping one layer per concern (see design D10). Move the TempDir/Logs helpers to `tests/common/mod.rs`. Drop or justify the release-only assertion in `config_load.rs`. Verify `cargo test` passes.
- [x] 1.7 Replace the env-gated early returns in `tests/tmux_integration.rs` and `tests/rex_integration.rs` with `#[ignore = "needs …"]`. Update the `justfile` recipes and `.github/workflows/ci.yml` to run them with `--ignored`, keeping `--test-threads=1` only for those binaries. In `tmux_integration.rs`, add a `float_pane` helper and a shared stash lookup, and replace the 1.2 s sleeps with polling. Verify `cargo test` shows them as ignored and `just test-tmux` passes.

## 2. Shared model helpers and backend dedup

- [x] 2.1 Add `Tree::find_session`, `Tree::find_window` and `Tree::find_pane` to `src/mux/model.rs`, with unit tests. Verify `cargo test mux` passes.
- [x] 2.2 Replace the hand-written traversals with the `Tree::find_*` helpers:
  - Rex `pane_location`, `window_session` and `switch`
  - picker `initial_session`, `cut_target` and `pasted`
  - float `resolve` and `window_exists`

  Add `RexCli::locate_pane`. Verify `cargo test` passes.
- [x] 2.3 Add `Target::label(level)`. Make `Mux::display_target` a default method. Remove the `tree` parameter from `target_string` and `display_target`, and the `tree` field from `Exit::Pick`. Delete the Rex and fake `display_target` overrides. Verify `cargo test` passes and the pick output tests are unchanged.
- [x] 2.4 Add the `Mux::resolve_or_current` default method and use it in `move_pane.rs` and `float.rs`. Remove the extra "pane not found" wrapper. Add a test asserting the Rex unknown-target message appears exactly once. Verify `cargo test move_pane` passes.
- [x] 2.5 Add `run_unit` and `run_line` helpers in `tmux/client.rs`, plus `parse_num` and `ensure_id` in `tmux/format.rs`. Name the float-column offset constants. Add a JSON helper in `rex/client.rs` and hoist its local response structs. Verify `cargo test` passes.
- [x] 2.6 Config cleanup: merge each struct's two `cfg_attr(test, …)` lines into one, add a layer helper to `config/loader.rs` that parses each preset once, and derive `Debug` for `Finder`. Verify `cargo test config` and the schema test pass.

## 3. Shared process runner and timeouts

- [x] 3.1 Add the `wait-timeout` dependency and `src/mux/process.rs`. It returns `Spawn`, `Exit` or `Timeout`, decodes output lossily, drains pipes in threads, and kills the child on timeout. Add unit tests with `sleep`/`printf` children covering success, non-zero exit, timeout and invalid UTF-8. Verify `cargo test process` passes.
- [x] 3.2 Route `TmuxCli::run` through the shared runner with the 5 s timeout and a `timed out after` message. Add an integration test in which a capture of invalid UTF-8 output renders with replacement characters (spec `Pane output with invalid UTF-8 previews`). Verify `cargo test` and `just test-tmux` pass.
- [x] 3.3 Make `rex::ProcessRunner` an adapter over the shared runner, and add `RunnerError::Timeout`. Make `RexCli::run` pass `--timeout 5s` and map timeouts to an error naming the timeout. Add `FixtureRunner` tests for the picker error and exit code 2 (spec `Rex command timeouts`). Verify `cargo test rex` passes.
- [x] 3.4 Add a tmux timeout test that uses a stub `tmux` on `PATH` which sleeps, and assert that the error names the timeout with exit code 2 (spec `tmux command timeouts`). Verify `cargo test --test cli_errors` passes.

## 4. Rex capture and snapshot

- [x] 4.1 Change `capture.lua` to request `area = {from = {tag = "active"}}`, return the screen directly when no blob id comes back, and keep the `size` + `blob_read` fallback. Add fixture tests for both reply shapes (spec `Rex preview capture cost bounded`). Verify `cargo test rex` passes, and `just test-rex` passes the existing preview scenarios.
- [x] 4.2 Change `snapshot.lua` to use `session.bootstrap` with `attach_session_ids`, falling back to per-session `session.attach` wrapped in `pcall`. Record `creator_name` per block. First confirm the shape of `attached_sessions` with `rex api list --json`. Add fixture tests, including a vanished session (spec `Rex snapshot robustness`). Verify `cargo test rex` and `just test-rex` pass.
- [x] 4.3 Have `RexCli::capture` return the no-terminal-preview placeholder for non-terminal blocks without spawning `rex` (spec `Rex non-terminal block preview`). Add a test asserting no runner call is made. Verify `cargo test rex` passes.
- [x] 4.4 Cache `rex-recent.json` in `RexCli` so it is loaded once per run, and have `record` update the cache. Add a test asserting the file is read once across several `tree()` calls. Verify `cargo test rex` passes.

## 5. Float command efficiency

- [x] 5.1 Add `OptionScope` and `FloatMux::set_options` (one chained `set-option` invocation) to the tmux client and the fake. Switch `save`/`stored` to named option-key constants. Verify `cargo test float` passes.
- [x] 5.2 Replace `find_stash`, `stash_windows` and `window_exists` with a single `stash_state` call. Make `toggle` clean once and dispatch to `stash_with`/`unstash_with`. Extract `untile_zoom`. Update the FakeTmux call-log assertions to the reduced counts. Verify all `floating-pane-stash` scenario tests pass, and that a toggle on the fake issues at most 10 tmux calls.
- [x] 5.3 Run `just test-tmux` to confirm stash, unstash and toggle behave the same against real tmux.

## 6. Picker robustness and efficiency

- [x] 6.1 Make `State::load` use `preview_or_message` for the first preview. Add a test in which the first capture fails and the picker still loads with the error shown in the preview (spec `Preview errors do not abort startup`). Verify `cargo test picker` passes.
- [x] 6.2 Replace the whole-`State` clone in `refresh_at` with explicit change tracking, and refresh `self.current` there. Add tests showing that a refresh with no changes returns false without a clone, and that the current marker moves after `current()` changes (spec `Current markers follow refresh`). Verify `cargo test picker` passes.
- [x] 6.3 Cache the parsed ANSI `Text` in `Preview`, re-parsing only when the content changes. Add a test that the cache is invalidated on new content. Verify `cargo test picker` passes and the insta snapshots are unchanged.
- [x] 6.4 Add an optional prefetched `Tree` to `PickerOptions`. Have `move-pane` pass the tree it already fetched, so `State::load` skips one `tree()`. Add a fake call-count test. Verify `cargo test move_pane` passes.
- [x] 6.5 Add the `signal-hook` dependency and a SIGTERM/SIGHUP thread in `terminal::setup` that restores the terminal and exits with `128 + signo`. Add an integration test that spawns the picker under a pty-less `/dev/tty` fallback, or a unit test of the handler. Verify manually that `kill -TERM` from another pane leaves the terminal usable (spec `Terminal restored on termination signals`).

## 7. Picker structure and tmux parsing

- [x] 7.1 Split `State::apply` into `apply_focus`, `apply_edit` and `apply_find`, with a `KillWord` that uses `rfind`. Remove `Popup::Input.title` in favour of `InputPurpose::title()`. Verify `cargo test picker` passes and the snapshots are unchanged.
- [x] 7.2 Refactor `ui/columns.rs` to a `Row` struct that formats only the visible range and borrows ids. Derive `PartialOrd` on `Level`, replacing `column_index`. Add `enum Mode` for the status line. Split `ui/popup.rs::render` into a function per popup. Verify the insta snapshots are unchanged and `cargo clippy --all-targets` has no `too_many_lines` hits in these files.
- [x] 7.3 Change `PANE_FORMAT` to `\x1f` separators. Add a live tmux test with a tab in a window name. Verify `just test-tmux` passes.
- [x] 7.4 Check whether `#{window_layout}` output is JSON on the supported tmux build. If it is, replace `parse_layout_floats` with `serde_json` deserialization, keeping the existing tests; if not, record the finding in design.md and keep the parser. Verify `cargo test format` passes.
- [x] 7.5 Add a file lock to `history::record`, mirroring the lock in `float.rs`. Add tests covering corrupt-history handling and lock contention. Verify `cargo test history` passes.

## 8. Integration check

- [x] 8.1 Run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `just test-tmux` and `just test-rex`, and confirm all of them pass.
- [x] 8.2 Re-measure the Rex hot paths (startup, capture of a block with scrollback, a refresh tick) and a tmux `float toggle` spawn count. Record the before/after numbers in the PR description.

## Workflow follow-up

- Notify the owner of `async-picker-and-event-driven-rex` once this change is merged, so Tier 3 can be applied on top of it.
- Archive the change after review.
