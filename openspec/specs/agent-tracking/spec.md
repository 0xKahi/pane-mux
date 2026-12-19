# agent-tracking Specification

## Purpose

Defines how pane-mux discovers running coding agents across all Rex sessions on a host, determines their live operational state, and extracts model, thinking level, context usage, and structured activity logs without requiring external skills or sidecar panes.

## Requirements

### Requirement: Host-wide Rex agent discovery
pane-mux SHALL discover running `pi`, `claude`, `codex`, and `antigravity` agents across every Rex session, window (tab), and tiled or floating block (including minimized floating blocks) on the connected Rex host, without requiring external agent skills or sidecar panes.

#### Scenario: Agents across multiple sessions and tabs
- **WHEN** `pi`, `claude`, `codex`, and `antigravity` are running in different Rex sessions and tabs, including a minimized floating block
- **THEN** all four agents are discovered and associated with their Rex session, window, and block identifiers

#### Scenario: Agent running a shell subprocess
- **WHEN** a discovered agent is currently executing a child command (such as a test runner or shell command) so the child is the terminal's foreground process
- **THEN** the agent remains discovered via its process ancestry or Rex program-status record

#### Scenario: Node-hosted agent discovery
- **WHEN** an agent such as `pi` runs under a runtime process whose foreground process name is `node`
- **THEN** pane-mux identifies it as `pi` via Rex's program-status `effective_app`/`app` or process command metadata

### Requirement: Five-state status resolution
pane-mux SHALL classify each discovered agent into one of five states: `blocked`, `error`, `working`, `done`, or `idle`. It SHALL use Rex's OSC 7501 `program_status` records as the primary source with priority `blocked` > `error` > `working` > `done` > `idle`, and fall back to local transcript and process heuristics when no `program_status` record is present.

#### Scenario: OSC 7501 status takes precedence
- **WHEN** a block has both a `working` record and a `blocked` record in Rex `program_status`
- **THEN** the agent's resolved state is `blocked` and its status message is preserved

#### Scenario: Fallback without OSC 7501 records
- **WHEN** a discovered agent block has no Rex `program_status` records
- **THEN** pane-mux infers its state from local session/transcript activity rather than hiding the agent or crashing

### Requirement: Model, thinking level, and context telemetry
For each discovered agent, pane-mux SHALL extract the active model identifier, thinking/effort level (when present), and context window utilization percentage from the harness's local session or transcript files. Missing or unreadable files SHALL omit unavailable fields without failing tracking.

#### Scenario: Context percentage computed from transcript tokens
- **WHEN** an agent's local transcript records token usage and context window size (including default known windows such as 1,048,576 tokens for Gemini/Antigravity)
- **THEN** pane-mux reports the rounded context utilization percentage for display

#### Scenario: Transcript unavailable
- **WHEN** an agent has no local session or transcript file on disk yet
- **THEN** the agent is still listed with its discovered harness and state, and unavailable telemetry fields are omitted or shown as unknown

### Requirement: Structured activity log extraction
For each discovered agent with a readable local transcript, pane-mux SHALL parse an incremental, structured activity feed (user prompts, file creates/edits/deletes, shell commands, test pass/fail, folded read/explore bursts, and collapsed consecutive duplicates) with `HH:MM` minute timestamps and newest fitting entries ordered chronologically.

#### Scenario: Consecutive read operations folded
- **WHEN** an agent's transcript contains several consecutive file read, grep, or glob operations
- **THEN** the activity feed folds them into a compact summary entry (such as read count) instead of flooding the log box

#### Scenario: Incremental updates without re-reading entire transcript
- **WHEN** new lines are appended to an agent's transcript between refresh cycles
- **THEN** pane-mux reads only newly appended data unless the file was truncated or replaced, in which case it resets cleanly

### Requirement: Resilient polling on transient failures
A Rex session or block that vanishes during polling, or a malformed/locked local transcript file, SHALL be skipped cleanly without aborting the dashboard or dropping other discovered agents.

#### Scenario: Block closed mid-snapshot
- **WHEN** a Rex block closes while pane-mux is inspecting blocks across sessions
- **THEN** that block is omitted from the snapshot and all remaining agents continue to display normally
