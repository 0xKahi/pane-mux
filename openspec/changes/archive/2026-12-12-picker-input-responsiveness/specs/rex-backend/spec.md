# Spec Delta

## ADDED Requirements

### Requirement: Rex refresh cadence bounded
While the picker is open on Rex, pane-mux SHALL refresh the tree about once per second on a local (`unix://`) server. On a remote server it SHALL wait at least the larger of 2 seconds and 4 times the last snapshot's duration between refreshes. External changes SHALL still appear without user input.

#### Scenario: Local server refresh rate
- **WHEN** the picker stays open for 5 seconds with no input on a local Rex server
- **THEN** pane-mux fetches the tree about 5 times, not about 16 times

#### Scenario: External change on a local server
- **WHEN** another Rex client creates a window while the picker is open on a local server
- **THEN** the new window appears in the windows column within about 1.5 seconds

#### Scenario: Remote server minimum interval
- **WHEN** the picker is open with no input against a remote Rex server whose tree snapshot takes 100 ms
- **THEN** consecutive tree fetches are at least 2 seconds apart

#### Scenario: Slow remote server backs off
- **WHEN** the picker is open with no input against a remote Rex server whose last tree snapshot took 900 ms
- **THEN** the next tree fetch starts at least 3.6 seconds after the previous one finished
