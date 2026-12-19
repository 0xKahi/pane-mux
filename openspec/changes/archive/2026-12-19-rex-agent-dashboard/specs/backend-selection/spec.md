# Spec Delta

## ADDED Requirements

### Requirement: Agent dashboard is Rex-only
`pane-mux agent-dashboard` SHALL run only on the Rex backend. On the tmux backend it SHALL print an error to stderr explaining that `agent-dashboard` requires Rex, and exit with code 2 without connecting to tmux or opening the TUI.

#### Scenario: Agent dashboard under tmux
- **WHEN** the user runs `pane-mux agent-dashboard` and the tmux backend is active
- **THEN** stderr explains that `agent-dashboard` is Rex-only, no TUI opens, and the exit code is 2

#### Scenario: Agent dashboard under Rex
- **WHEN** the user runs `pane-mux agent-dashboard` and the Rex backend is active
- **THEN** pane-mux connects to the Rex server and opens the agent dashboard TUI
