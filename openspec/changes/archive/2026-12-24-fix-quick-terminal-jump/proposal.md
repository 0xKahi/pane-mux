# Proposal

## Why

Jumping to an agent from the dashboard in Rex's Quick Terminal does not move the main Rex window to the agent's session or tab. Rex acknowledges `session.select` but leaves the main window unchanged while the Quick Terminal is active, so the jump only appears to work when the right tab was already showing. The upstream report is accepted but unfixed, and live testing showed that hiding the Quick Terminal first makes the switch work.

## What Changes

- A jump from the Quick Terminal hides the Quick Terminal, switches the main window to the agent's session and tab, and brings Rex to the front when it runs on the same machine.
- The dashboard keeps running while hidden. The user's Quick Terminal shortcut brings it back. This replaces the current promise that it stays visible in the Quick Terminal after a jump.
- If the switch fails after hiding, the Quick Terminal is shown again so the error is visible.
- Repeated Enter presses or clicks during one Quick Terminal jump do not bring the Quick Terminal back.
- Jumps from a normal tab or floating pane are unchanged.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-dashboard`: jumps from the Quick Terminal hide it before switching the main window, with defined behavior for failures, repeated input and other foreground apps.

## Impact

- `src/rex/client.rs`: jump sequence and Quick Terminal detection.
- `src/commands/agent_dashboard.rs`: handling of jumps queued during a Quick Terminal jump.
- `src/rex/tests.rs` and the command tests: new coverage.
- Uses Rex's `client.quick_terminal.toggle` client action and `rex app` command. No new crates or configuration.
- Quick Terminal jumps need Remote Control, as `session.select` already does.
