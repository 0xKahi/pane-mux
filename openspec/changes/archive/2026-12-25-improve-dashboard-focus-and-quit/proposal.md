# Proposal

## Why

A single stray `q` closes the agent dashboard, which is easy to do when leaving a group. It is also hard to tell whether a group card is only hovered or has been entered, because both states use the same border, title and chevron color.

## What Changes

- `q` at group level on the Agents tab, or anywhere on the Usage tab, shows `Press q again to exit` in the footer. A second `q` within 2 seconds exits. `Ctrl+c` still exits immediately.
- A hovered group shows a `›` cursor on a tinted title. An entered group shows a filled `AGENT` chip in its title, and the `›` cursor moves to the selected agent row.
- An expanded group that has not been entered labels its inspector `Preview`.
- `▸`/`▾` on the Agents tab's card titles mean only collapsed or expanded; `▸` no longer marks the selected row.
- Footer hints name what `j`/`k` moves between: groups or agents.
- The selected agent row keeps its pane name when space allows, and card titles use all the width available to them.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-dashboard`: quitting with `q` needs confirmation, and hovered and entered groups must be visually distinct.

## Impact

- `src/dashboard/state.rs`: quit confirmation state and input handling.
- `src/dashboard/ui/mod.rs`: footer warning and hints.
- `src/dashboard/ui/agents.rs`: card titles, agent rows and inspector label.
- `src/commands/agent_dashboard.rs`: redraw when the warning expires.
- Dashboard unit tests and snapshots. No config, CLI or dependency changes.
