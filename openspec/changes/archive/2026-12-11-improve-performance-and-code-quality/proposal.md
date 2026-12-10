# Proposal

## Why

A performance and code-quality review of pane-mux found avoidable work on every hot path:
- On Rex, a preview capture formats the block's entire scrollback. Measured on Rex 1.0.2-preview.2, that takes up to about 110 ms and moves 128 KiB, against about 20 ms and 8 KiB for the visible screen alone.
- `float toggle` on tmux spawns roughly 35–45 tmux processes.
- The picker clones its whole state on every 300 ms tick.

Robustness gaps can also leave the user stuck:
- No backend command has a timeout.
- A preview error aborts startup.
- SIGTERM or SIGHUP leaves the terminal in raw mode.
- A session closing mid-snapshot fails the whole Rex refresh.

On the code side, the backends duplicate logic: tree lookups, target labels, subprocess handling. The test suite carries about 2,000 lines of dead fixtures and some tests that cannot fail.

This change is tiers 1 and 2 of the review. Tier 3 (a background worker, event-driven Rex and Rex cross-session moves) is the separate change `async-picker-and-event-driven-rex`, which builds on this one.

## What Changes

**Performance (no behaviour change)**
- Rex preview capture asks the server for the visible screen only. Servers that ignore the request still get the existing bounded-tail fallback.
- The Rex snapshot attaches every session with one `session.bootstrap` call instead of one `session.attach` call per session.
- `float` stash, unstash and toggle read stash state from one tree snapshot. They do not repeat cleanup, and they write each pane's saved options in one tmux invocation instead of eight.
- The picker caches the parsed ANSI preview. It decides whether to redraw with change tracking instead of cloning its state. Row rendering only formats the visible rows.
- `move-pane` reuses the tree it already fetched instead of fetching it a second time.
- The Rex recency history file is read once per run instead of on every refresh.

**Robustness (observable behaviour)**
- Every `tmux` and `rex` invocation has a timeout. A hung server produces an error instead of freezing the picker.
- A preview capture failure at startup shows in the preview box instead of aborting the picker.
- SIGTERM and SIGHUP restore the terminal before pane-mux exits.
- Sessions that disappear while the Rex snapshot is being taken are skipped instead of failing the refresh.
- Non-terminal Rex blocks, such as tunnels, preview as a placeholder instead of an error.
- Invalid UTF-8 in tmux pane output no longer fails the capture.
- The picker's current-item markers follow the current pane when it changes while the picker is open.
- `move-pane` with an unknown Rex target no longer prints its error message twice.

**Code quality (no behaviour change)**
- Shared helpers in `mux` replace the copies in each backend:
  - tree lookups (find a session, window or pane by id)
  - a single target-label implementation
  - "explicit target or current pane" resolution
  - one subprocess runner used by both tmux and Rex, which also carries the timeouts
- An unused `tree` parameter is removed from the target-formatting methods, along with the whole-tree clone it forced when a target is picked.
- The test-only `tmux::fake` module moves behind `#[cfg(test)]` and is slimmed down. The dead `Popup::Input.title` field is removed.
- Large picker functions are split up, and enums replace string-typed modes.
- Tests are cleaned up:
  - trim `block_inspect.json` and delete unused fixtures
  - remove config-validation tests duplicated across layers
  - fix tests that cannot fail
  - mark live integration tests `#[ignore]` instead of letting them return early and report success
  - share temp-dir helpers in `tests/common`

## Capabilities

### New Capabilities
<!-- none -->

### Modified Capabilities
- `rex-backend`:
  - The preview-capture cost requirement changes to the visible screen only.
  - New requirements: snapshot robustness, command timeouts, and previewing non-terminal blocks.
- `tmux-picker`: new requirements:
  - a preview error does not abort startup
  - the terminal is restored on termination signals
  - current markers follow refresh
  - tmux command timeouts and tolerance of invalid UTF-8 in pane output

## Impact

- **Code:**
  - `src/rex/` (`client.rs`, `runner.rs`, `capture.lua`, `snapshot.lua`, `history.rs`, tests and fixtures)
  - `src/tmux/` (`client.rs`, `format.rs`, `fake.rs`)
  - `src/mux/` (`backend.rs`, `model.rs`, plus a new `process.rs`)
  - `src/commands/` (`float.rs`, `move_pane.rs`)
  - `src/picker/` (`state.rs`, `app.rs`, `terminal.rs`, `ui/*`)
  - `src/config/` (`loader.rs`, attribute tidy-up)
  - `tests/`
- **Dependencies:** adds `signal-hook` for SIGTERM/SIGHUP handling.
- **Compatibility:**
  - The Rex minimum API revision does not change. `session.bootstrap` and the visible-screen capture each have a fallback for servers that lack them.
  - No change to the CLI, config or output format.
- **Downstream:** `async-picker-and-event-driven-rex` (Tier 3) relies on these pieces:
  - the shared process runner
  - the `Tree` lookup helpers and `Target::label`
  - change-tracked refresh
  - the bootstrap-based snapshot
