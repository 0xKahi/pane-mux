# Spec Delta

## MODIFIED Requirements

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

## ADDED Requirements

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
