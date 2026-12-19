# provider-usage Specification

## Purpose

Defines the Provider Usage tab inside `pane-mux agent-dashboard`, including per-provider rounded card rendering, severity-colored usage bars and reset countdowns, hybrid CLI and OAuth usage retrieval, and cross-process rate-limit-safe caching.

## Requirements

### Requirement: Provider usage cards and border styling
The Usage tab SHALL display one rounded box per supported provider: `claude`, `codex`, and `agy`. Titles SHALL use provider colors. Borders SHALL use `#D97706` for Claude, `#10B981` for Codex, and a smooth perimeter gradient through `#4285F4`, `#EA4335`, `#FBBC05`, and `#34A853` for Antigravity.

#### Scenario: Viewing the Usage tab
- **WHEN** the user switches to the Usage tab
- **THEN** separate rounded boxes for `claude`, `codex`, and `agy` are rendered with branded borders and titles and a clickable refresh action

### Requirement: Usage window bars and reset countdowns
Each provider box SHALL list its rate-limit windows (such as `5hr` and `1week`) with a width-adaptive bar (`━`/`─`), rounded integer percentage, and floored reset countdown (`0m`, `27m`, `3h25m`, `2d5h`, or `now` when expired). Filled segments SHALL be colored green at `<= 60%`, yellow at `> 60%` and `<= 80%`, and red at `> 80%` using the unrounded percentage; empty segments SHALL render dim.

#### Scenario: Usage bar severity thresholds
- **WHEN** a provider reports windows at 45%, 72%, and 91% usage
- **THEN** the filled segments render in green, yellow, and red respectively, and missing reset timestamps are omitted without error

### Requirement: Hybrid CLI and OAuth usage fetching
pane-mux SHALL use `agy usage --json` for Antigravity, Codex app-server account/rateLimits/read with inherited CODEX_HOME for Codex, and Claude Code OAuth for Claude (macOS Keychain preferred, then profile credentials file). It SHALL NOT read Pi or Codex auth files, use another profile’s credentials, or expose secrets. Missing CLI, missing credentials or expired sessions SHALL affect only the relevant provider.

#### Scenario: Antigravity reports grouped quotas
- **WHEN** a group bucket reports remaining_fraction 0.75
- **THEN** the dashboard shows 25% used with group and window identification and a countdown only if reset_time is present

#### Scenario: Codex handles authentication
- **WHEN** Codex returns a rate-limit snapshot
- **THEN** the dashboard displays available primary and secondary windows without reading tokens

#### Scenario: Only Pi is signed in
- **WHEN** Pi has OAuth credentials but Claude Code and Codex do not
- **THEN** both cards report `no-auth` without sending usage requests

#### Scenario: One provider unauthenticated
- **WHEN** `agy usage --json` succeeds while `claude` has no local OAuth credentials
- **THEN** the `agy` box displays live usage windows and the `claude` box displays a `no-auth` status without crashing or blocking refresh of other providers

### Requirement: Cross-process rate-limit-safe caching
pane-mux SHALL persist atomic cache entries and exclusive locks per provider and profile, ignoring legacy provider-only entries and recovering stale locks after 45s. Minimum intervals since the last attempt SHALL be 300s automatic and 60s manual for Claude, 60s automatic and 15s manual for others. HTTP 429 SHALL block both modes across processes until Retry-After or an exponential fallback expires.

#### Scenario: Rate-limited account
- **WHEN** another dashboard refreshes the same profile during backoff
- **THEN** it keeps the last successful windows without a new request

#### Scenario: Manual refresh within cooldown
- **WHEN** the user presses `r` fewer than 15 seconds after the previous fetch attempt
- **THEN** pane-mux skips issuing a new network or CLI request and retains the cached display

#### Scenario: Stale data retained on transient failure
- **WHEN** a refresh attempt fails due to network timeout or HTTP error after an earlier successful fetch
- **THEN** the provider box retains the last successful usage windows alongside the error status and freshness indicator
