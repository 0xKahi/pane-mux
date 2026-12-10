# Design

## Context

`Mux::cross_session_moves()` (`src/mux/backend.rs`) already gates cross-session pastes in the picker (`state.rs`), and `RexCli` returns `false` unconditionally. `RexCli::check_api_revision()` parses `api_revision` from `rex whoami --json` at startup and caches it. Visible-screen capture separately checks `api_revision >= 37` inline (`client.rs:~506`), next to `MIN_API_REVISION = 18`. Same-session moves already use `session.move_block`, `block.close`, `finish_move`, and `restore_focus`. This design builds on those helpers.

Rex's `session.transfer_window` moves a **whole window** between sessions. There is no API that moves a single block across sessions. Every flow below therefore isolates the block in a temporary window first.

## Goals / Non-Goals

**Goals:**
- All three cross-session paste targets on capable servers, with the same guarantees as same-session moves: the program keeps running, the view is unchanged, and empty windows are closed.
- No partial failure may lose or kill the moved block.
- One place that defines which Rex revision enables which feature.

**Non-Goals:**
- Atomic multi-step moves. Rex offers no transactions, so we guarantee safety, not atomicity.
- Fixing `REX_SESSION` staleness in transferred programs. This is documented Rex behavior, and pane-mux looks blocks up by id across sessions.
- Any picker threading or refresh-cadence changes (see `picker-input-responsiveness`).

## Decisions

### D1: Named revision feature table

- Replace the inline literal with named constants (or a small `RexFeature` enum with a `min_revision()` method): `MIN_API_REVISION` (18), `VISIBLE_SCREEN_CAPTURE` (37), and `TRANSFER_WINDOW` (minimum revision confirmed by spike 1.1, expected 37).
- `RexCli` exposes `supports(feature)` based on the cached `api_revision`. An unknown revision means unsupported.
- `cross_session_moves()` returns `supports(TransferWindow)`.
- **Alternative considered:** probe `session.transfer_window` at call time and fall back on error. Rejected because the picker must decide *before* opening a prompt whether to refuse, which keeps the existing `Rex cross-session moves are refused` behavior exact.

### D2: Flow for a new window in another session (`move_pane_to_new_window`, cross-session)

1. Snapshot the source and destination session views.
2. Create `tmp_win` in the source session (`focus: false`, label = requested name). This creates a placeholder block.
3. `session.move_block(src, pane, placeholder)`, then `block.close(src, placeholder)`. `tmp_win` now holds only `pane`.
4. `session.transfer_window(src, tmp_win, dst, focus: false)`.
5. `finish_move` on the source (close the emptied original window, restore focus) and `restore_focus` on the destination.

**Rollback:**
- Failure in step 2: nothing to undo.
- Failure in step 3, before `pane` moves: close `tmp_win`.
- Failure in step 3, after `pane` moves: leave `pane` in `tmp_win` in the source session. Report the error, and never close `tmp_win`.
- Failure in step 4: same as the previous case.

### D3: Flow for a new session (`move_pane_to_new_session`)

1. `session.create` the destination, recording `dst` and its initial placeholder window.
2. Run D2 into `dst`.
3. `session.close_window(dst, initial_placeholder_win)`.

**Rollback:** if D2 fails before the transfer, `session.destroy(dst)` and apply D2's rollback in the source. If step 3 fails, report it and leave the extra placeholder window. Harmless leftovers are preferred over a risky cleanup.

**Spike option (task 1.1):** check whether `session.create` followed by a direct transfer into the new session's placeholder window gives a shorter flow. Adopt it only if it keeps the same guarantees.

**Spike outcome (adopted):** on revision 37, `session.create` with only a `label` and no `initial_windows` creates an empty session. Transferring `tmp_win` into it makes that window active, so the flow has no initial placeholder window and no step 3. Rollback: if D2 fails before the transfer is attempted, `session.destroy(dst)`. If the transfer call itself fails, which could be a timeout that actually succeeded, destroy `dst` only after an inspect confirms it has zero windows. If the inspect fails, leave `dst` alone.

### D4: Floating paste into another session's window (`float_pane_in_window`, cross-session)

1. Validate that the target window has a tiled anchor block **before** touching the source session (`Rex target window has no tiled block`).
2. Run D2 steps 2-4 to bring `pane` into `dst` inside `tmp_win`.
3. `session.move_block(dst, pane, anchor)`. Moving the sole block out auto-closes `tmp_win`, and `finish_move` double-checks this.
4. `session.float_block(dst, pane, bounds(floating))`.
5. Clean up and restore focus in both sessions.

**Rollback:**
- Failure in step 3: `pane` stays alive in `tmp_win` in `dst`.
- Failure in step 4: `pane` stays tiled in the target window.
- In both cases, return the combined error.

### Invariant across all flows

pane-mux never issues `close_window` or `destroy` against a window or session that currently contains the moved block. Every rollback branch is tested against this rule.

## Risks / Trade-offs

- **[Risk] Rex API is a preview (1.0.2-preview.2); `transfer_window` semantics may shift.** -> Gate by revision, keep recorded fixtures, and include it in opt-in live integration tests (`PANE_MUX_REX_TESTS=1`).
- **[Risk] Non-atomic flows can leave a stray temporary window on failure.** -> Preferring a leftover window over a lost program is deliberate. The error message names the leftover window.
- **[Trade-off] Up to ~6 sequential RPCs per cross-session paste.** This is a rare, explicit user action, and the latency is acceptable.
