# Tasks

## 1. Rex API spike

- [x] 1.1 Against a live Rex server, confirm the minimum `api_revision` providing `session.transfer_window`, and run a throwaway cross-session move (`new_window` -> `move_block` -> `block.close` -> `session.transfer_window` -> `float_block`). Check whether a shorter new-session flow exists (D3 spike option). Record response fixtures under `src/rex/fixtures/` and verify that they parse in a unit test.

## 2. Capability gating

- [x] 2.1 Introduce the named Rex revision feature table (`MIN_API_REVISION`, visible-screen capture, transfer window) with `RexCli::supports(feature)`, and replace the inline `>= 37` in `capture`. Verify that the existing capture tests still pass and add a unit test for unknown or older revisions.
- [x] 2.2 Make `RexCli::cross_session_moves()` return `supports(TransferWindow)`. Verify with `moving_tests.rs` that older-revision fixtures still produce `rex does not allow moving panes to different session` and keep the cut, and that capable fixtures open the prompt.

## 3. Cross-session move flows

- [x] 3.1 Implement cross-session `move_pane_to_new_window` (D2) with its rollback branches. Verify with fixture-runner tests: the success path issues the expected RPC sequence, and each failure point leaves the block alive and never closes a window containing it.
- [x] 3.2 Implement `move_pane_to_new_session` (D3) with `session.destroy` rollback. Verify with fixture tests for success, failure before transfer (destination destroyed, source clean), and placeholder-close failure (error reported, block intact).
- [x] 3.3 Implement cross-session `float_pane_in_window` (D4) with anchor pre-validation. Verify with fixture tests for success, missing anchor (no source mutation), `move_block` failure, and `float_block` failure.
- [x] 3.4 Update README / Rex docs to describe cross-session moves and the minimum Rex version, and verify that the docs lint step passes.

## 4. Integration verification

- [x] 4.1 Extend `tests/rex_integration.rs` (opt-in `PANE_MUX_REX_TESTS=1`) to cover a new session, a new window in another session, and a floating paste on a live server, and verify that the throwaway sessions are cleaned up.
- [x] 4.2 Run `just ci` and `just test-rex`, and verify that all unit, snapshot, schema, and integration tests pass.
