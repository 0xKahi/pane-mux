# Tasks

## 1. Debounced preview capture

- [x] 1.1 Add `preview_due` plus `mark_preview_pending(now)` / `capture_due(tmux, now)` to `State` (`src/picker/state.rs`), and route navigation, Find, and focus selection changes through `mark_preview_pending` instead of `update_preview`. Keep mutations on `refresh`. Verify with state tests: 10 rapid selection changes produce zero captures before the debounce and exactly one capture for the final pane after it; `<Enter>` before the debounce picks the right target with no capture.
- [x] 1.2 Render a pending-preview placeholder (dimmed previous content or `...`), and verify it with a UI snapshot test.
- [x] 1.3 Update existing state tests that assumed inline capture, using a helper that advances the clock past `PREVIEW_DEBOUNCE` and runs `capture_due`. Verify that `cargo test picker` passes.

## 2. Event loop draining and scheduling

- [x] 2.1 In `src/picker/app.rs`, drain all queued events with `event::poll(Duration::ZERO)` before drawing, returning immediately on `Exit`. Verify with a loop-level test (fake event source or extracted drain function) that 3 queued keys produce one draw.
- [x] 2.2 Draw the first frame before the initial capture. `State::load` no longer captures and sets `preview_due = now`. Verify with a test where a slow fake `capture` (200 ms) starts only after the first frame has been drawn.
- [x] 2.3 Schedule the poll timeout from the earliest of `preview_due` and `next_refresh`. Skip periodic refresh while input is pending or `preview_due` is set. Measure `next_refresh` from refresh completion. Verify with tests for `Refresh deferred while typing`.

## 3. Backend refresh cadence

- [x] 3.1 Add `Mux::refresh_interval()`, defaulting to `REFRESH_TICK`, and use it in `app.rs` in place of the constant. Verify that tmux behavior and its tests are unchanged.
- [x] 3.2 Implement `RexCli::refresh_interval()`: 1 s for `unix://` endpoints, and `max(2 s, 4 x last tree() duration)` for remote endpoints, timing `tree()` inside `RexCli`. Verify with fixture-runner unit tests covering local, remote-fast (100 ms -> 2 s), and remote-slow (900 ms -> 3.6 s).
- [x] 3.3 Document the refresh cadence and the debounced preview in the README's Rex and picker sections, and verify the docs build/lint step passes.

## 4. Verification

- [x] 4.1 Run `just ci` (and `just test-rex` with `PANE_MUX_REX_TESTS=1` against a local server). Verify that all unit, snapshot, schema, and integration tests pass.
- [ ] 4.2 Manually hold `j` for 2 s on a local Rex server and on tmux. Verify that the cursor stops on release without overshoot and that the preview settles within ~100 ms.
