# Proposal

## Why

Managing multiple coding agents (`pi`, `claude`, `codex`, `antigravity`) across Rex sessions and tabs currently requires either manually hunting through panes or setting up external Rex extensions, sidecars, and agent-specific hooks/skills. Adding a persistent, self-contained `pane-mux agent-dashboard` TUI gives Rex users an at-a-glance, gamified command center to monitor live agent states, inspect context/thinking/activity logs, jump directly to any agent pane, and check provider subscription usage—all inside `pane-mux` with zero external setup.

## What Changes

- Add a new Rex-only CLI subcommand: `pane-mux agent-dashboard` (refuses to run on the tmux backend with a clear error and exit code 2).
- Add self-contained agent tracking for `pi`, `claude`, `codex`, and `antigravity` (`agy`) across all Rex sessions on the connected host, combining Rex's `program_status` (OSC 7501) and `process` inspection with local session/transcript readers for model, thinking/effort level, context usage, and a structured activity Log Box.
- Add a persistent, two-tab Ratatui TUI (`Tab` / `Shift+Tab`):
  - **Agents tab**: Groups agents by `(session, tab)` in rounded cards, rendering embedded `64x64` animated GIF sprites (`4x2` cells) via Rex's native Kitty Graphics Protocol animation and Unicode placeholders (`U=1`). Expanding a group reveals a vertical agent list with an inline inspector and activity timeline (side-by-side on wide terminals, stacked on narrow terminals). Supports Vim-style keyboard navigation (`j`/`k`, `Ctrl+u`/`Ctrl+d`, `e`/`c`, `Enter`, `Esc`/`q`) and unified click-to-focus / second-click-to-jump mouse controls. Jumping focuses the target Rex pane and switches the Rex app's view without closing the dashboard.
  - **Usage tab**: Displays subscription usage for `claude`, `codex`, and `agy` in provider-colored rounded cards with branded titles and adaptive severity-colored usage bars, reset countdowns, manual `r` refresh, hybrid fetching (Antigravity CLI, Codex app-server, and Claude Code OAuth HTTP), and cross-process file+lock caching to prevent rate limiting.
- Move the 76 curated `64x64` bot GIFs from `tmp/pmux-bot/` into tracked `assets/pmux-bot/` and embed them into the binary (`include_bytes!`).

## Capabilities

### New Capabilities
- `agent-tracking`: Self-contained Rex host-wide agent discovery, OSC 7501 status resolution with transcript fallback, model/thinking/context telemetry, and structured incremental activity log parsing for `pi`, `claude`, `codex`, and `antigravity`.
- `agent-dashboard`: Persistent Rex-only TUI (`pane-mux agent-dashboard`) with `(session, tab)` grouped cards, responsive expanded inline Agent Details + Log Box, embedded Kitty-animated `4x2` sprites, keyboard and click-to-focus/jump mouse interaction, and non-closing Rex pane switching.
- `provider-usage`: Subscription usage tab in `agent-dashboard` with styled provider boxes (`claude`, `codex`, `agy`), severity-colored usage bars and reset countdowns, hybrid CLI/OAuth fetching, and cross-process rate-limit-safe caching.

### Modified Capabilities
- `backend-selection`: Enforce that `pane-mux agent-dashboard` is Rex-only and exits with code 2 and a descriptive stderr error when invoked on the tmux backend.

## Impact

- **CLI & Routing**: `src/cli.rs`, `src/main.rs`, `src/commands/mod.rs`, new `src/commands/agent_dashboard.rs`.
- **Rex Integration**: New Rex Lua snapshot script (`src/rex/agent_snapshot.lua` or extended `RexCli` methods) querying `com.superlogical.terminal.process` (foreground + ancestors) and `com.superlogical.terminal.program_status` (OSC 7501), plus non-closing pane focus + `session.select` switching.
- **New Modules**: `src/dashboard/` (state, UI, Kitty graphics animation/placeholder manager, mouse hit-testing, agents tracker & transcript parsers, provider usage fetcher & file cache).
- **Assets**: Tracked `assets/pmux-bot/` (76 GIFs, ~584 KB) embedded into the binary via `include_bytes!` (replacing untracked `tmp/pmux-bot/`).
- **Dependencies**: Rust crates for GIF decoding (e.g. `gif`), SQLite read-only access for Codex `state_*.sqlite` (e.g. `rusqlite` with `bundled` or lightweight reader), and synchronous HTTP client for Claude OAuth usage (e.g. `ureq`), all respecting `unsafe_code = "forbid"` in `pane-mux`'s own code.
