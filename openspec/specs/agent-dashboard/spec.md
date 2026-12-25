# agent-dashboard Specification

## Purpose

Defines the persistent `pane-mux agent-dashboard` Rex TUI, including its two-tab navigation, `(session, tab)` grouped cards, responsive expanded inline agent details and log box, animated bot sprites, keyboard and click-based mouse navigation, and non-closing Rex pane jumping.

## Requirements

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

### Requirement: Session and tab grouping in rounded cards
On the Agents tab, pane-mux SHALL group all discovered agents by `(session, tab)` and render each group in a rounded card titled `<session-name> · <tab-name>`. Groups SHALL be ordered by highest urgency among their agents (`blocked` > `error` > `working` > `done` > `idle`), breaking ties by Rex session and tab order.

#### Scenario: Collapsed group card display
- **WHEN** a `(session, tab)` group is collapsed
- **THEN** its rounded card displays the agents' animated sprites in a horizontal row with labels when space permits, a right-aligned chevron indicator, and a status count summary line (such as `1 blocked • 2 working • 1 done`)

#### Scenario: Empty dashboard state
- **WHEN** no supported agents are running on the connected Rex host
- **THEN** the Agents tab displays an empty-state placeholder and continues polling for new agents

### Requirement: Responsive expanded group with inline agent details
When a group is expanded, its rounded card SHALL display a vertical list of its agents alongside an inline inspector separated by one rule contained within the same group card. On wide terminals (`>= 80` columns) the agent list and inspector SHALL appear side-by-side; on narrow terminals (`< 80` columns) the inspector SHALL stack below the agent list.

#### Scenario: Wide terminal expanded group
- **WHEN** a group is expanded in a terminal at least 80 columns wide
- **THEN** the group card shows the vertical agent list on the left and the inspector on the right inside the group border

#### Scenario: Narrow terminal expanded group
- **WHEN** a group is expanded in a terminal narrower than 80 columns
- **THEN** the group card shows the vertical agent list at the top and the inspector directly below it inside the group border

### Requirement: Agent details telemetry and log box
The inline inspector for the focused agent SHALL display the pane name, the model name with a 6-segment thinking level meter (`▮`/`▯`, levels `off` through `max` with cool-to-warm severity colors), an 8-segment context bar (`▰`/`▱`, green at `<= 20%`, yellow at `> 20%`, red at `> 50%`, dim empty segments) with percentage, and the agent's structured Log Box.

#### Scenario: Context bar color thresholds
- **WHEN** the focused agent has context utilization of 14%, 35%, and 65%
- **THEN** the filled `▰` segments render in green, yellow, and red respectively while empty `▱` segments render dim

#### Scenario: Thinking level meter formatting
- **WHEN** the focused agent has thinking level `medium`
- **THEN** the inspector renders 3 filled `▮` segments in the `medium` color and 3 dim `▯` segments followed by `medium`

### Requirement: Animated agent character sprites
Each agent SHALL be rendered as a `4x2` cell animated character sprite corresponding to its harness (`pi`, `claude`, `codex`, `antigravity`) and resolved state (`idle`, `working`, `blocked`, `error`, `done`), using embedded GIF assets rendered via Kitty Graphics Protocol animation and Unicode placeholders. Each harness/state entry SHALL draw a random GIF, stable until the eligible pool changes.

#### Scenario: Semantic preferences change
- **WHEN** the blocked reason changes or idle time reaches five minutes
- **THEN** prefer matching blocked sprites or sleep/lying-down sprites respectively, when available

#### Scenario: Returning to a previous state
- **WHEN** an agent moves from working to idle and back to working
- **THEN** the dashboard draws a fresh working variant for its harness, which may repeat the previous choice

#### Scenario: Sprite changes when agent state changes
- **WHEN** a `pi` agent transitions from `working` to `done`
- **THEN** its rendered sprite updates from a `pi/working` animation to a `pi/done` animation without flickering between refreshes while in the same state

### Requirement: Keyboard navigation and group focus
On the Agents tab, pane-mux SHALL support `j`/`k` to move between groups (or between agents when inside a group), `Ctrl+u`/`Ctrl+d` for half-page scrolling, `e` to expand and `c` to collapse the focused group, `Enter` on a group to expand (if collapsed) and enter it, `Esc`/`q` inside a group to leave back to group level without auto-collapsing, and `Enter` on an agent inside a group to jump to its Rex pane.

#### Scenario: Entering and leaving a group preserves expansion
- **WHEN** the user presses `Enter` on a collapsed group and then presses `Esc`
- **THEN** the group expands when entered, focus returns to the group level on `Esc`, and the group remains expanded

#### Scenario: Quitting from top level vs inside a group
- **WHEN** the user presses `q` while inside a group versus at the top group level
- **THEN** pressing `q` inside a group exits to group level without quitting, and pressing `q` at the top group level starts the quit confirmation

### Requirement: Click-to-focus and second-click-to-jump mouse controls
The dashboard SHALL enable mouse click handling without hover-triggered selection changes. Clicking a group chevron SHALL toggle expand/collapse; clicking an unfocused group or agent SHALL move the cursor to it (and clicking a sprite inside a collapsed group SHALL expand the group and focus that agent); clicking an already-focused agent SHALL jump to its Rex pane.

#### Scenario: Two-click agent jump
- **WHEN** the user clicks an unfocused agent row in an expanded group and then clicks the same agent row again
- **THEN** the first click moves the cursor to that agent and displays its details, and the second click jumps to that agent's Rex pane

#### Scenario: Mouse movement does not change selection
- **WHEN** the user moves the mouse pointer across agents without clicking
- **THEN** the focused agent and Agent Details box do not change

### Requirement: Non-closing Rex pane jump
Jumping to an agent SHALL unminimize its layer if minimized, focus the target block in Rex, and instruct the resolved Rex app client to select the target session and window via `session.select` without closing the dashboard. If Remote Control is unavailable or app selection is ambiguous, pane-mux SHALL still focus the block and show a non-fatal inline status notification.

#### Scenario: Jump to agent in minimized floating pane
- **WHEN** the user jumps to an agent running in a minimized floating block in another session
- **THEN** pane-mux restores the floating layer, focuses the block, switches the Rex app to that session and tab, and keeps the dashboard open

#### Scenario: Jump from Rex Quick Terminal
- **WHEN** the dashboard runs inside Rex's Quick Terminal and the user jumps to an agent in another session or tab
- **THEN** the Quick Terminal hides, the main Rex window shows the target session and tab with the agent's pane focused, and the dashboard process keeps running

#### Scenario: Remote Control unavailable or ambiguous app
- **WHEN** Rex refuses `session.select` because Remote Control is off or multiple Rex apps are ambiguous
- **THEN** pane-mux still focuses the target block in its session, displays a non-fatal hint in the dashboard footer, and keeps the dashboard open

### Requirement: Quick Terminal hides for a jump
When the dashboard's own block is in Rex's Quick Terminal session and the target is in another session, pane-mux SHALL hide the Quick Terminal before switching the main window and SHALL leave it hidden after a successful switch. Jumps from any other session SHALL NOT change the Quick Terminal's visibility.

#### Scenario: Reopening the dashboard after a jump
- **WHEN** the user opens the Quick Terminal again after a successful jump
- **THEN** the same dashboard is still running with its group expansion and focus preserved

#### Scenario: Jump from a normal pane
- **WHEN** the dashboard runs in a tab or floating pane of any other session and the user jumps to an agent
- **THEN** the main window switches as before and the Quick Terminal is neither shown nor hidden

#### Scenario: Target is in the Quick Terminal session
- **WHEN** the user jumps from the Quick Terminal to an agent in that same session
- **THEN** pane-mux focuses the agent's pane without hiding the Quick Terminal

#### Scenario: Repeated activation
- **WHEN** the user presses `Enter` or clicks an agent several times before the Quick Terminal has hidden
- **THEN** one jump is performed and the Quick Terminal stays hidden

### Requirement: Quick Terminal jump failures stay visible
A failed Quick Terminal jump SHALL leave its error readable in the dashboard. pane-mux SHALL NOT hide the Quick Terminal when no single Rex app can be resolved, and SHALL show it again if the switch fails after hiding.

#### Scenario: Ambiguous app
- **WHEN** the user jumps from the Quick Terminal and pane-mux cannot resolve a single Rex app
- **THEN** the Quick Terminal stays visible and the footer shows the existing non-fatal hint

#### Scenario: Hiding is refused
- **WHEN** Rex refuses to hide the Quick Terminal
- **THEN** pane-mux does not attempt the switch and the footer explains that the pane was focused but the main window was not switched

#### Scenario: Switch fails after hiding
- **WHEN** the Quick Terminal has hidden and Rex then refuses the switch
- **THEN** the Quick Terminal is shown again and the footer shows the failure

### Requirement: Rex comes forward after a Quick Terminal jump
After a successful Quick Terminal jump, pane-mux SHALL bring the Rex app to the front when that app is installed on the machine running the dashboard. Failure to do so SHALL NOT undo the jump or show the Quick Terminal again.

#### Scenario: Quick Terminal opened over another app
- **WHEN** the user opens the Quick Terminal over another app and jumps to an agent
- **THEN** Rex becomes the front app with its main window on the target session and tab

#### Scenario: Dashboard runs on a remote host
- **WHEN** the Quick Terminal's session is on a remote host where the Rex app is not installed
- **THEN** pane-mux switches the main window without trying to open an app on the remote host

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
