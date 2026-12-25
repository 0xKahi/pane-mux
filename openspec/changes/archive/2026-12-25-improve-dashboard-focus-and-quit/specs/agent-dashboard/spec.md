# Spec Delta

## ADDED Requirements

### Requirement: Quit confirmation
Where `q` would exit the dashboard, the first press SHALL show `Press q again to exit` in the footer and a second press within 2 seconds SHALL exit with code 0. Any other key or a mouse click SHALL cancel the warning and still perform its normal action. `Ctrl+c` SHALL exit without confirmation.

#### Scenario: Confirmed quit
- **WHEN** the user presses `q` at group level or on the Usage tab, then presses `q` again within 2 seconds
- **THEN** the first press shows the warning and the second exits with code 0

#### Scenario: Warning expires
- **WHEN** 2 seconds pass after the first `q` with no further input
- **THEN** the footer returns to its normal content without needing input, and the next `q` shows the warning again

#### Scenario: Another key cancels
- **WHEN** the warning is showing and the user presses `j`
- **THEN** the warning disappears, focus moves as usual, and the next `q` shows the warning again

#### Scenario: Leaving a group does not count as the first press
- **WHEN** the user presses `q` twice while inside a group
- **THEN** the first press returns to group level, the second shows the warning, and the dashboard keeps running

#### Scenario: Background message arrives
- **WHEN** a status or error message arrives while the warning is showing
- **THEN** the warning stays visible until it is confirmed, cancelled or expires, and the message is shown afterwards if it is still current

#### Scenario: Narrow footer
- **WHEN** the footer is too narrow for `Press q again to exit`
- **THEN** it shows a shorter warning such as `q again to exit` or `q again` instead of a cut-off one

### Requirement: Distinct hovered and entered groups
The dashboard SHALL distinguish a hovered group from an entered one without relying on color alone. A hovered group SHALL show a `›` cursor in its title. An entered group SHALL instead show an `AGENT` chip in its title and a `›` cursor with a tinted background on the selected agent row. Entering or leaving an already expanded group SHALL NOT change its card height.

#### Scenario: Hovering an expanded group
- **WHEN** focus is at group level on an expanded group
- **THEN** its title shows `›`, no agent row is marked, and its inspector is labelled `Preview`

#### Scenario: Entering a group
- **WHEN** the user presses `Enter` on a hovered group
- **THEN** its title shows the `AGENT` chip instead of `›`, the selected agent row shows `›`, and the inspector has no `Preview` label

#### Scenario: Other groups while one is entered
- **WHEN** one group is entered
- **THEN** the other groups show no cursor or chip and keep their normal agent state colors

#### Scenario: Limited space
- **WHEN** a card is too narrow for its full title, or too short to show agent rows or the inspector
- **THEN** its title still shows `›` when hovered, or the chip (shortened if needed) when entered

### Requirement: Agent row pane names
An agent row SHALL show the agent's pane name when space allows, whether or not the row is selected.

#### Scenario: Selecting a row
- **WHEN** focus moves to an agent row that shows its pane name
- **THEN** the row still shows the pane name

## MODIFIED Requirements

### Requirement: Persistent two-tab dashboard
`pane-mux agent-dashboard` SHALL open a persistent alternate-screen TUI with two tabs—`Agents` and `Usage`—switchable with `Tab` and `Shift+Tab` or by clicking the tab headers. Jumping to an agent pane SHALL NOT close the dashboard; only explicit quit (confirmed `q` outside a group or `Ctrl+c`) SHALL exit.

#### Scenario: Switching between tabs
- **WHEN** the user presses `Tab` or `Shift+Tab`, or clicks the `Usage` tab header
- **THEN** the dashboard switches between the Agents tab and the Provider Usage tab while preserving group expansion and cursor state

#### Scenario: Dashboard stays open after jump
- **WHEN** the user activates an agent to jump to its Rex pane
- **THEN** Rex switches to the target pane and `pane-mux agent-dashboard` remains running

### Requirement: Dashboard hierarchy
The dashboard SHALL highlight the active tab and focus, show global state counts when space permits, and fit contextual shortcuts without partial labels.

#### Scenario: Inside a group
- **WHEN** focus moves to an agent
- **THEN** the footer prioritizes jump and back actions instead of group commands, and labels `j/k` as moving between agents

#### Scenario: At group level
- **WHEN** focus is on a group
- **THEN** the footer labels `Enter` as entering the group and `j/k` as moving between groups

### Requirement: Keyboard navigation and group focus
On the Agents tab, pane-mux SHALL support `j`/`k` to move between groups (or between agents when inside a group), `Ctrl+u`/`Ctrl+d` for half-page scrolling, `e` to expand and `c` to collapse the focused group, `Enter` on a group to expand (if collapsed) and enter it, `Esc`/`q` inside a group to leave back to group level without auto-collapsing, and `Enter` on an agent inside a group to jump to its Rex pane.

#### Scenario: Entering and leaving a group preserves expansion
- **WHEN** the user presses `Enter` on a collapsed group and then presses `Esc`
- **THEN** the group expands when entered, focus returns to the group level on `Esc`, and the group remains expanded

#### Scenario: Quitting from top level vs inside a group
- **WHEN** the user presses `q` while inside a group versus at the top group level
- **THEN** pressing `q` inside a group exits to group level without quitting, and pressing `q` at the top group level starts the quit confirmation
