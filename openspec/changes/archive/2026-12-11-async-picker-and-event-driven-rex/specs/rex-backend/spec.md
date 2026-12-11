# Spec Delta

## ADDED Requirements

### Requirement: Rex cross-session pane moves
When the connected Rex server supports `session.transfer_window`, pane-mux SHALL support cross-session paste into a new session, into a new window of another session, and as a floating block in an existing window of another session. The moved block's program SHALL keep running, the app's displayed session SHALL NOT change, emptied source windows SHALL close, and partial failures SHALL clean up temporary placeholder windows and blocks.

#### Scenario: Paste into a new session on Rex
- **WHEN** a block running `htop` in session `home` is cut and pasted with the sessions column focused on a Rex server supporting `session.transfer_window`, with session name `ops` and window name `mon`
- **THEN** a new session `ops` is created containing window `mon` with that block still running `htop`, no placeholder block or placeholder window remains, and if `home`'s source window became empty it is closed

#### Scenario: Paste into a new window of another session on Rex
- **WHEN** a block in session `home` is cut and pasted with the windows column focused on session `sidecar`, named `logs`
- **THEN** session `sidecar` gains window `logs` containing that block still running, and the Rex app's displayed session does not change

#### Scenario: Cross-session floating paste on Rex
- **WHEN** a block in session `home` is cut and pasted with the panes column focused on window `config` of session `sidecar`
- **THEN** the block moves into `config` as a floating block sized and positioned by `[floating-pane]`, no temporary transfer window remains in `sidecar` or `home`, and the Rex app's displayed session does not change

#### Scenario: Partial failure cleans up temporary artifacts
- **WHEN** `session.transfer_window` or a subsequent move step fails mid-operation during a cross-session paste
- **THEN** pane-mux cleans up any temporary placeholder window or block it created, preserves the moved block if it still exists, shows the error in the picker status bar, and keeps the picker open

## MODIFIED Requirements

### Requirement: Rex cross-session moves are refused
On a Rex server whose API revision does not support `session.transfer_window`, any paste that would move a block into a different session SHALL show the message `rex does not allow moving panes to different session` and change nothing. This SHALL include every paste with the sessions column focused, and pastes into windows of other sessions. The picker SHALL stay open with the cut buffer kept, and no prompt SHALL open.

#### Scenario: Paste into a new session
- **WHEN** a block is cut and the user presses `paste` with the sessions column focused on a Rex server without `session.transfer_window`
- **THEN** the message `rex does not allow moving panes to different session` is shown, no prompt opens, and nothing moves

#### Scenario: Paste into another session's window
- **WHEN** a block from session `home` is cut and the user pastes into a window of session `sidecar` on a Rex server without `session.transfer_window`
- **THEN** the same message is shown and nothing moves

#### Scenario: Under move-pane
- **WHEN** the user runs `pane-mux move-pane` on a Rex server without `session.transfer_window` and pastes into another session
- **THEN** the message is shown, the picker stays open, and the command has not exited
