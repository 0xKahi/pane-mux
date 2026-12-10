# Spec Delta

## MODIFIED Requirements

### Requirement: Rex preview capture cost bounded
On the Rex backend, capturing a preview SHALL use a single `rex` invocation and SHALL transfer at most a fixed amount of block content to pane-mux. That amount SHALL NOT depend on the size of the block's scrollback, so a block with a long history previews about as quickly as one without. When the Rex server supports capturing only the block's visible screen, pane-mux SHALL request only that screen, so the server does no work for the block's scrollback.

#### Scenario: Large scrollback
- **WHEN** the previewed block holds 10 MB of scrollback
- **THEN** pane-mux runs one `rex` command to capture the preview
- **AND** that command's output to pane-mux is no larger than for a block whose history fits within that fixed amount

#### Scenario: Small block
- **WHEN** the previewed block holds 700 bytes of output
- **THEN** pane-mux runs one `rex` command to capture the preview and shows all of it

#### Scenario: Server supports visible-screen capture
- **GIVEN** the Rex server can format only a block's visible screen
- **WHEN** the previewed block is 40 rows tall and has 2,000 lines of scrollback
- **THEN** the capture output contains only the 40 visible rows and none of the scrollback

#### Scenario: Older server ignores the visible-screen request
- **GIVEN** the Rex server ignores the visible-screen request and formats the whole history
- **WHEN** the previewed block has a long scrollback
- **THEN** the preview still shows only the visible screen, and the capture output stays within the fixed amount

## ADDED Requirements

### Requirement: Rex snapshot robustness
On the Rex backend, a session or block that disappears while pane-mux is reading the session tree SHALL be left out of that snapshot. It SHALL NOT make the snapshot fail. The rest of the tree SHALL still be shown.

#### Scenario: Session closed mid-snapshot
- **WHEN** session `scratch` is destroyed after Rex has listed it but before pane-mux has read its windows
- **THEN** the picker refreshes without an error and lists every other session
- **AND** `scratch` is not listed

#### Scenario: Block closes mid-snapshot
- **WHEN** a block closes while its process name is being read
- **THEN** the snapshot succeeds and that block is shown without a process name, or omitted

### Requirement: Rex command timeouts
On the Rex backend, every `rex` invocation pane-mux makes SHALL be bounded by a timeout. When a Rex server does not answer within it, the command SHALL fail with an error naming the timeout instead of waiting indefinitely. Inside the picker the error SHALL be shown and the picker SHALL stay open. Outside the picker it SHALL be printed to stderr with exit code 2.

#### Scenario: Server stops answering while the picker is open
- **WHEN** the Rex server stops answering requests while the picker is open
- **THEN** within the timeout the picker shows an error naming the timeout and stays responsive to `q`

#### Scenario: Server hangs before the picker opens
- **WHEN** the user runs `pane-mux switch-session` under Rex and the server accepts connections but never answers
- **THEN** pane-mux prints an error naming the timeout to stderr and exits with code 2 within the timeout

### Requirement: Rex non-terminal block preview
On the Rex backend, when the previewed block is not a terminal block (for example a tunnel block), the preview SHALL show a placeholder saying the block has no terminal preview. It SHALL NOT show an error message, and it SHALL NOT attempt a terminal capture of that block.

#### Scenario: Tunnel block hovered
- **WHEN** the panes column is focused and the hovered block is a tunnel block
- **THEN** the preview shows the no-terminal-preview placeholder
- **AND** no error message is shown
