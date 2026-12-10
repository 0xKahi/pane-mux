# Design

## Context

See proposal.md for the motivation. These constraints shape the approach:

- **Every backend operation is a subprocess.** tmux operations go through `TmuxCli::run` in `src/tmux/client.rs`. Rex operations go through `RexCli::run`, then `Runner` / `ProcessRunner`, in `src/rex/client.rs` and `src/rex/runner.rs`. Neither has a timeout. tmux decodes stdout strictly as UTF-8; Rex decodes lossily.
- **The picker is single-threaded and synchronous** (`src/picker/app.rs`). Every 300 ms, `State::refresh` clones the whole `State` to detect changes (`src/picker/state.rs:324`). A background worker is out of scope here; that is Tier 3.
- **Rex capture** (`src/rex/capture.lua`) formats the whole history, then reads the tail through `blob_read`. Rust keeps the last `rows` lines. Rex API revision 37 adds `area = {from = {tag = "active", x = 0, y = 0}}` to `terminal.format`. Older servers ignore it.
- **The Rex snapshot** (`src/rex/snapshot.lua`) calls `session.list`, then `session.attach` once per session. Those attach calls are not wrapped in `pcall`.
- **`whoami` stays.** `RexCli::check_api_revision` gets the `endpoint` from it, and the recency history is keyed by that endpoint. `session.bootstrap` does not return an endpoint. The user decided to keep `whoami` and use bootstrap only to batch the attaches.
- **Float commands are slow.** `src/commands/float.rs`:
  - `toggle → clean → stash/unstash → clean` runs cleanup twice.
  - `find_stash` and `stash_windows` call `show-options` once per window, even though `tree()` already returns `Session.stash` and `Window.stash_source`.
  - `save` runs 8 `set-option` calls for each pane.
- **Downstream contract.** The Tier 3 change `async-picker-and-event-driven-rex` builds on `mux::process`, the `Tree::find_*` helpers, `Target::label`, change-tracked refresh, and the bootstrap snapshot. Their shapes must be stable and documented.

## Goals / Non-Goals

**Goals:**
- Cut the number of subprocesses and the bytes transferred on the startup, refresh, capture and float paths.
- Make every subprocess bounded and every startup failure path graceful.
- Have one implementation each of process spawning, tree lookup and target labelling.
- Have a smaller, honest test suite, keeping coverage of every spec scenario.

**Non-Goals:**
- Background threads, debouncing, event subscriptions, and Rex cross-session moves (all Tier 3).
- Changing the `select_app` ordering. Spec `Ambiguous Rex app fallback` makes the current order intentional.
- Changing the CLI, config, output format, or Rex minimum API revision.
- Re-keying the Rex recency history.

## Decisions

### D1. Shared `mux::process` runner with timeouts
- **What it is.** A new `src/mux/process.rs` exposes `run(program, args, env_remove, timeout) -> Result<Output, ProcessError>`, where `ProcessError` is `Spawn(io::Error) | Exit { stderr } | Timeout(Duration)`. stdout is decoded lossily.
- **How it waits.** The child is spawned with piped stdout and stderr. Reader threads drain both pipes so a full pipe buffer cannot deadlock the child. The runner waits with the `wait-timeout` crate. On timeout it kills the child and reaps it.
- **tmux.** `TmuxCli::run` maps `ProcessError` to its current messages and adds `tmux <cmd>: timed out after Ns`.
- **Rex.** `ProcessRunner` becomes a thin adapter over the shared runner. The `Runner` trait and `FixtureRunner` stay as they are, so the Rex tests remain unchanged. `RunnerError` gains `Timeout`.
- **Rex timeout flag.** `RexCli::run` also passes `--timeout 5s`, so `rex` reports a server-side stall cleanly. The process timeout of 6 s is a safety net for a hung connect.
- **Timeout value.** 5 s for both backends, as a constant in `mux::process`. It is not configurable in this change.
- **Alternatives considered.**
  - Polling `try_wait` with sleeps: adds latency to every call.
  - A per-call thread that waits for the child: more moving parts.
  - `wait-timeout` is tiny and widely used; the extra dependency is acceptable.
- **Why invalid UTF-8 is handled here.** Lossy decoding in this one runner is what satisfies the spec `Pane output with invalid UTF-8 previews`.

### D2. Visible-screen capture with fallback
- **Request.** `capture.lua` calls `terminal.format` with `area = {from = {tag = "active", x = 0, y = 0}}` and the existing `max_bytes` budget.
- **New servers.** If the reply has no blob `id`, the reply is the visible screen. Return it with `partial = false`, and skip `terminal.size`.
- **Old servers.** If the reply carries a blob `id`, the server ignored `area`. Keep today's path: call `terminal.size` and read the tail with `blob_read`, and Rust keeps the last `rows` lines.
- **Non-terminal blocks.** The snapshot records `creator_name`. `Mux::capture` for a block that is not a terminal returns the placeholder text without spawning `rex`. This mirrors how the self-pane placeholder works.

### D3. Snapshot via `session.bootstrap`
- **Call.** `snapshot.lua` calls `rex.call("session.bootstrap", {event_scope = "session", attach_session_ids = <ids from session.list>})` and reads each view from `attached_sessions`. Bootstrap skips unknown ids, which covers sessions destroyed mid-snapshot.
- **Fallback.** If bootstrap errors (older API), fall back to the current loop, with every `session.attach` wrapped in `pcall`. A failed attach skips that session.
- **Verification.** The exact shape of `attached_sessions` (list order, `view` key) is checked against `rex api list --json` while implementing, and pinned with a fixture test.
- **Alternative considered.** `session.attach_all` was not chosen, because event-driven use belongs to Tier 3.

### D4. Float commands read stash state once
- **`StashState`.** One `stash_state(tmux, source_window) -> StashState { session: Option<SessionId>, windows: Vec<WindowId>, tree: Tree }` call fetches the tree once and reads `Session.stash` / `Window.stash_source` from it. This replaces `find_stash`, `stash_windows` and `window_exists`.
- **Cleanup once.** `toggle` cleans once, then calls internal `stash_with` / `unstash_with` functions that take the precomputed state.
- **Batched options.** A new `FloatMux::set_options(scope, target, &[(key, value)])` sends one `tmux set-option … \; set-option …` chain, the same pattern as `swap_and_kill`. `save` uses it.
- **Typed scope.** `enum OptionScope { Session, Window, Pane }` replaces the scope strings.
- **Safety.** The FakeTmux call-log tests are updated to assert the reduced call counts, which guards against regressions.

### D5. Model helpers in `mux/model.rs`
- **Lookups.** `Tree::find_session(id)`, `Tree::find_window(id) -> Option<(&Session, &Window)>` and `Tree::find_pane(id) -> Option<(&Session, &Window, &Pane)>`. These replace about 8 hand-written traversals, including Rex `pane_location` and `window_session`, picker `cut_target`, `pasted` and `initial_session`, and float `resolve`.
- **Labels.** `Target::label(level) -> String` moves `format_target` out of tmux. `Mux::display_target` becomes a default trait method using it, and the Rex and fake overrides are deleted.
- **Unused parameter.** The `tree` parameter is removed from `target_string` and `display_target`. `Exit::Pick` drops its `tree` field, so a pick no longer clones the tree.
- **Target resolution.** `Mux::resolve_or_current(target, inside) -> Result<String>` is a default method that replaces the duplicated blocks in `move_pane.rs` and `float.rs`. Each backend's `resolve_pane` owns the "pane not found" message, and callers no longer wrap it a second time (fixes the doubled message).
- **Rex helper.** A private `RexCli::locate_pane(id) -> Result<Current>` replaces four lookup-plus-error copies.

### D6. Change tracking instead of cloning `State`
- **What changes.** `refresh_at` compares only the parts that affect rendering:
  - the new tree against `self.tree`
  - the cursors and cut state before and after re-selection
  - the preview content
  - message and popup changes caused by refresh

  It returns `changed` without cloning.
- **Current markers.** `refresh_at` also refreshes `self.current` (spec `Current markers follow refresh`).
  - On Rex this costs nothing, because `current()` reads `last_current`, which `tree()` already filled.
  - On tmux it adds one `display-message` per tick, about 2 ms. That is acceptable, and the timeout covers it.
- **Preview parsing.** `Preview` caches the parsed `ratatui::Text<'static>` and re-parses only when its content changes. The cached value is not part of equality.
- **Startup.** `State::load` uses `preview_or_message` for the first capture, so a failure becomes preview text (spec `Preview errors do not abort startup`).
- **Reuse a fetched tree.** `PickerOptions` gains an optional prefetched `Tree`. `move-pane` passes the tree it already fetched, so `State::load` skips one `tree()`.
- **Rex history.** `RexCli` loads `rex-recent.json` once and caches it. Writes via `record` update the cache.

### D7. Signal restore
- **Mechanism.** `terminal::setup` registers SIGTERM and SIGHUP with `signal_hook::iterator::Signals` on a small thread. On a signal, the thread calls `restore()` and `process::exit(128 + signo)`.
- **Why a thread rather than a flag.** A thread works even while the main thread is blocked in a subprocess, which a flag polled by the event loop would not. It also composes with the existing panic hook and `RestoreGuard`.
- **Lifetime.** The thread is registered once, like the panic hook.

### D8. Picker structure
- `State::apply` is split into `apply_focus`, `apply_edit` and `apply_find`. `KillWord` uses `rfind` / `truncate`.
- `ui/columns.rs::column` uses a `Row { id, prefix, name, indicator }` struct. It formats only the rows in the visible range, and borrows ids instead of cloning them. `Level` derives `PartialOrd`, which replaces `column_index`.
- The status line uses `enum Mode { Picker, Input, Confirm, Help, Which }`, which provides each mode's label, style and hint.
- `Popup::Input.title` is removed. `InputPurpose::title()` supplies the title.
- `ui/popup.rs::render` is split into a function per popup.

### D9. tmux parsing
- **Separator.** `PANE_FORMAT` uses `\x1f` as the field separator instead of `\t`. A live tmux integration test with a tab in a window name verifies this. If tmux escapes control characters in names, the test documents that and the separator change is still harmless.
- **Layout parsing.** `parse_layout_floats` is replaced by a `serde_json` deserialization only if `window_layout` output is confirmed to be JSON on the supported tmux build. If it is not, the current parser stays, and only its magic column offsets become named constants. This is checked first while implementing.
- **Shared parsers.** `parse_num<T>` and `ensure_id(value, prefix)` replace three copies of a number-parsing closure and three copies of an id-prefix check.

### D10. Test-suite policy
- **`tmux::fake`.** The module is behind `#[cfg(test)]` and is slimmed with `window_mut`, a shared active-pane fixup, `..Default::default()` and a geometry constant. Its self-tests stay only where they pin tmux semantics, such as swap and zoom.
- **Live tests** use `#[ignore = "needs …"]`. `just test-tmux`, `just test-rex` and CI run them with `--ignored`. CI keeps `--test-threads=1` only for those integration binaries.
- **Fixtures.**
  - `block_inspect.json` is cut to the fields the code reads.
  - `whoami.json` and `select_no_client.txt` are deleted.
  - The `core_whoami*` fixtures are inlined.
- **Config validation tests.** Each case is kept at one layer. The loader tests own the message content, and `cli_errors` keeps one case per config file type for exit code 2.
- **Helpers.** `tests/common/mod.rs` holds `TempDir`. Unit tests share a `preset_keymap()` helper.

## Risks / Trade-offs

- [Visible-screen capture differs from the tail path on edge cases (wrapped lines, alternate screen)] → The existing Rex scenarios in `Rex preview and self-block suppression` are run live through `just test-rex` against both paths. The fallback path stays covered by fixture tests.
- [A 5 s timeout can kill a legitimately slow call on a remote Rex] → 5 s is well above the measured 20–110 ms. Rex's own default is 10 s. The constant can be raised later, and Tier 3 removes polling for remote servers.
- [Batched `set-option` chains change the FakeTmux call log] → The call-count assertions are updated deliberately in the same task.
- [Removing `#[cfg(test)]`-less `pub` items (`tmux::fake`) breaks external users of the library crate] → pane-mux is a binary. `tests/` only uses `FloatGeometry`, which stays public.
- [Cleaning up tests drops real coverage] → Delete a test only when another test covers the same spec scenario. Note which test covers it in the commit message.
- [Ambiguity in the shape of `session.bootstrap`] → A fixture test plus a live `just test-rex` run guards it, with the `pcall` fallback.

## Migration Plan

There is no data or config migration. Implement in task order. Each group leaves `cargo test`, `cargo clippy --all-targets` and `cargo fmt --check` green. Rollback is a plain revert. The Tier 3 change is applied after this one is merged.
