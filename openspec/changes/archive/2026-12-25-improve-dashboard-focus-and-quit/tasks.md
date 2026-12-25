# Tasks

## 1. Quit confirmation

- [x] 1.1 In `src/dashboard/state.rs`, add the armed-quit state and route both `q` exit paths through it, clearing it on other keys and mouse button presses. Update the existing tests that expect a single `q` to quit. Verify with unit tests for both tabs: confirm, expiry using a backdated time, cancel by key (which still acts) and by click, `q` twice from inside a group, key release ignored, and immediate `Ctrl+c`.
- [x] 1.2 In `src/dashboard/ui/mod.rs`, render the warning ahead of the status banner, choosing the longest wording that fits. Verify with render tests at wide and narrow widths, and with a status message set while armed that reappears after the warning ends.
- [x] 1.3 In `src/commands/agent_dashboard.rs`, redraw when the warning expires. Verify in a running dashboard that the hints return after about 2 seconds with no input.

## 2. Focus distinction

- [x] 2.1 In `src/dashboard/ui/agents.rs`, render the hovered and entered card titles from design.md, keep the chevron color constant, and apply the narrow-title order using display width. Verify with tests that check title text and cell styles for unfocused, hovered and entered cards, at wide and narrow widths and in a very short viewport.
- [x] 2.2 Replace the row's `▸` with `›`, keep the pane name on selected rows when it fits, and prefix the inspector's pane name with `Preview · ` unless the group is entered. Verify with tests that a hovered expanded group has no marked row, an entered one has exactly one, card heights match between the two, and sprite cells keep their foreground color.
- [x] 2.3 Update the footer hints in `src/dashboard/ui/mod.rs` for both focus levels. Verify with render tests that hints are correct and never cut off at narrow widths.
- [x] 2.4 Add a snapshot for a hovered expanded group and review the updated Agents tab snapshots. Verify that each snapshot difference is one described in design.md.

## 3. Integration checks

- [x] 3.1 Run `just check` and verify formatting, clippy and all tests pass.
- [x] 3.2 Run the built dashboard in Rex with at least two groups, above and below 80 columns. Verify that hovered and entered groups are easy to tell apart, sprites render correctly in the selected row, entering an expanded group does not shift the layout, and the quit warning confirms, cancels and expires as specified.
