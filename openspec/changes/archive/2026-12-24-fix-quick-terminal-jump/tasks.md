# Tasks

## 1. Quick Terminal jump sequence

- [x] 1.1 In `src/rex/client.rs`, record from `agent_snapshot` whether the dashboard's own block is in the `quick-terminal` session, clearing it when the block is missing. Verify with unit tests for the Quick Terminal session, another session, and a block that disappears.
- [x] 1.2 Extend `RexCli::jump_to_block` with the resolve, toggle, select order from design.md, and report whether it toggled along with any hint. Verify with `FixtureRunner` tests that check call order for a successful jump, and that a normal-pane jump and a target in the Quick Terminal session make no toggle call.
- [x] 1.3 Handle failures: no toggle when the app is ambiguous or missing, no select when the toggle fails, and a second toggle when select fails. Verify with one test per case that checks both the calls made and the hint text.
- [x] 1.4 Read `REX_APP` in `RexCli::new` and run `rex app` after a successful Quick Terminal jump only when that path exists, ignoring failures. Verify with tests for path present, path missing, and a failing `rex app`.

## 2. Repeated activation

- [x] 2.1 In `src/commands/agent_dashboard.rs`, drain queued jumps after a jump that toggled, still exiting on a queued shutdown. Verify with tests that two queued jumps cause one toggle, that a queued shutdown is honored, and that normal jumps are not dropped.

## 3. Integration checks

- [x] 3.1 Run `just check` and verify formatting, clippy and all tests pass.
- [x] 3.2 With the built dashboard running in the Quick Terminal, jump to an agent in another session and to one in another tab. Verify each time that the main window title shows the target, the agent's pane has focus, and the Quick Terminal is hidden. Reopen it and verify the dashboard kept its state.
- [x] 3.3 Repeat a jump with the Quick Terminal opened over another app and verify Rex comes to the front. Press Enter twice quickly and verify the Quick Terminal stays hidden.
- [x] 3.4 Run the dashboard in a normal tab, jump to another session, and verify the main window switches and the Quick Terminal does not appear.
