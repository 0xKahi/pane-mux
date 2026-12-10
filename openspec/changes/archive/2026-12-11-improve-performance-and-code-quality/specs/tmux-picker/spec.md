# Spec Delta

## ADDED Requirements

### Requirement: Preview errors do not abort startup
When capturing the first preview fails while the picker is starting, the picker SHALL still open, and the preview box SHALL show the capture error. The cause can be that the pane closed, the capture failed, or it timed out. Only failures to read the session tree SHALL prevent the picker from opening.

#### Scenario: Previewed pane closes during startup
- **WHEN** the pane the picker would first preview closes between reading the tree and capturing its contents
- **THEN** the picker opens with all three columns shown
- **AND** the preview box shows the capture error instead of pane contents

#### Scenario: Preview recovers
- **WHEN** the picker opened with a preview error and the user moves to another pane
- **THEN** the preview shows that pane's contents

### Requirement: Terminal restored on termination signals
When pane-mux receives SIGTERM or SIGHUP while the picker is open, it SHALL leave the alternate screen, disable raw mode and show the cursor before exiting. It SHALL print nothing to stdout, and it SHALL exit with a non-zero code.

#### Scenario: Popup killed
- **WHEN** the tmux popup running the picker is closed externally and pane-mux receives SIGHUP
- **THEN** the terminal is back in normal mode with the cursor visible, and nothing was printed to stdout

#### Scenario: Process terminated
- **WHEN** another process sends SIGTERM to pane-mux while the picker is open
- **THEN** the terminal is restored and pane-mux exits with a non-zero code

### Requirement: Current markers follow refresh
On each live refresh, the picker SHALL recompute the current session, window and pane from the backend, and update the current-item markers. The current-item safety checks applied when deleting or submitting SHALL use the refreshed values.

#### Scenario: Current window changes while open
- **WHEN** the picker is open in a popup and the client's current window changes from `work:1` to `work:2` through another client
- **THEN** after the next refresh the current-window marker is on `work:2`

### Requirement: tmux command timeouts
On the tmux backend, every `tmux` invocation SHALL be bounded by a timeout. When tmux does not answer within it, the command SHALL fail with an error naming the timeout instead of waiting indefinitely. Inside the picker the error SHALL be shown and the picker SHALL stay open. Outside the picker it SHALL be printed to stderr with exit code 2.

#### Scenario: tmux server hangs during refresh
- **WHEN** the tmux server stops answering while the picker is open
- **THEN** within the timeout the picker shows an error naming the timeout and still responds to `q`

### Requirement: Pane output with invalid UTF-8 previews
The preview SHALL render pane output that contains bytes which are not valid UTF-8. It SHALL substitute replacement characters for those bytes instead of failing the capture.

#### Scenario: Binary output on screen
- **WHEN** the previewed tmux pane shows output containing invalid UTF-8 bytes
- **THEN** the preview shows the pane's contents with replacement characters where the invalid bytes were
- **AND** no capture error is shown
