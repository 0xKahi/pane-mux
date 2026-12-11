# Proposal

## Why

The picker event loop handles one key per iteration and captures the preview synchronously on every navigation and Find keystroke (`State::handle_key` -> `update_preview`). A local Rex capture costs ~19-20 ms and a snapshot ~22-23 ms (see `archive/2026-12-11-improve-performance-and-code-quality/measurements.md`), so holding `j`/`k` queues keys behind captures and the cursor overshoots after release. On Rex, the tree is also re-fetched every 300 ms, which is ~8% of a core while the picker is open locally and an unbounded serial-RPC load against remote servers. Most of this can be fixed on the existing single thread, without the worker-thread and event-stream machinery originally bundled in `async-picker-and-event-driven-rex`.

## What Changes

- **Key draining:** apply every queued key/resize event before drawing the next frame.
- **Debounced preview capture:** navigation, Find typing, and focus changes no longer capture inline. The preview is marked pending and captured once input has been quiet for ~35 ms. Key repeat therefore produces at most one capture for the final selection.
- **First paint before first capture:** the picker draws the tree first and then captures the initial preview.
- **No refresh while typing:** a periodic refresh is skipped while input is pending or a preview capture is pending.
- **Backend refresh cadence:** tree refresh cadence becomes backend-defined. tmux keeps 300 ms. Local Rex refreshes about once per second. Remote Rex refreshes no more often than every 2 s and backs off to 4x the last measured snapshot time.

## Capabilities

### New Capabilities

### Modified Capabilities
- `tmux-picker`: add `Responsive input under key repeat` (key draining, debounced preview capture, first paint before capture, no refresh while input is pending).
- `rex-backend`: add `Rex refresh cadence bounded` (local ~1 s refresh, remote adaptive cadence of at least 2 s).

## Impact

- **Affected code:** `src/picker/app.rs` (event loop, draining, debounce timer, tick scheduling), `src/picker/state.rs` (split "mark preview pending" from "capture"), `src/picker/mod.rs` (`REFRESH_TICK`), `src/mux/backend.rs` (a `refresh_interval` default method on `Mux`), `src/rex/client.rs` (Rex cadence based on endpoint and measured snapshot time), and the picker state tests.
- **Untouched:** the `Mux` trait stays single-threaded (no `Send + Sync` requirement and no `RefCell` -> `Mutex` change). There is no new subprocess, no event stream, and no new crate.
- **Independent of** `async-picker-and-event-driven-rex` (now scoped to Rex cross-session moves). The two changes can land in either order.
