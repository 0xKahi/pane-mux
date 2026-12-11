# Proposal

## Why

Rex v1.0+ supports `session.transfer_window` (verified on Rex v1.0.2-preview.2, API revision 37). That removes the server limitation that forced pane-mux to refuse every cross-session pane move on Rex. Moving a pane to another session works on tmux but is refused on Rex today, and that is the most visible gap between the two backends.

> **Scope note:** This change originally also bundled a background picker worker thread and an event-driven `rex events` refresh. A review found that the local latency does not justify threads and that the event stream costs more than it saves. Input responsiveness now lives in the separate `picker-input-responsiveness` change, and threads and events are deferred until a remote-Rex trace justifies them. The change directory keeps its original name, but its scope is cross-session moves only.

## What Changes

- **Capability gating:** decide whether cross-session moves are allowed from the connected server's API revision, which is already recorded at startup from `rex whoami --json`. A single named table of Rex revision features replaces the inline `>= 37` literal used for visible-screen capture.
- **Cross-session paste targets on Rex:**
  - into a new session (`move_pane_to_new_session`);
  - into a new window of another session (`move_pane_to_new_window`);
  - as a floating block in a window of another session (`float_pane_in_window`).
  All three use `session.transfer_window`. Running programs keep running, the app's displayed session does not change, and emptied source windows close.
- **Failure safety:** each multi-step flow cleans up the temporary windows and blocks it created. It never closes or destroys a window that still contains the moved block.
- **Older servers:** the existing refusal `rex does not allow moving panes to different session` still applies, now only on servers without `session.transfer_window`.

## Capabilities

### New Capabilities

### Modified Capabilities
- `rex-backend`: add `Rex cross-session pane moves` (all three paste targets, with cleanup on partial failure). Modify `Rex cross-session moves are refused` so it applies only to servers lacking `session.transfer_window`.

## Impact

- **Affected code:** `src/rex/client.rs` (revision feature table, `cross_session_moves`, the three move flows, rollback helpers), `src/picker/state.rs` (only if the refusal path needs adjusting; it already branches on `Mux::cross_session_moves()`), `src/rex/fixtures/` (new response fixtures), `src/picker/state/moving_tests.rs`, `tests/rex_integration.rs`, README.
- **Untouched:** the picker event loop, threading model, refresh polling, `src/tmux/*`, `src/config/*`, `src/commands/float.rs`, `snapshot.lua`, `capture.lua`.
- **External:** requires a Rex server with `session.transfer_window` for the new behavior. Older servers keep the current refusal.
- **Independent of** `picker-input-responsiveness`. The two changes can land in either order.
