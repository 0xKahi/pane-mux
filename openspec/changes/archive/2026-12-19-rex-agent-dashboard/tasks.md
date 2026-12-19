# Tasks

## 1. Setup, CLI Routing, and Sprite Assets

- [x] 1.1 Copy the 76 curated bot GIFs from `tmp/pmux-bot/` into tracked `assets/pmux-bot/` (preserving `<harness>/<state>/<file>.gif` layout) and update `Cargo.toml` `include` list so packaged builds include `assets/pmux-bot/**/*`; verify all 76 GIFs exist under `assets/pmux-bot/`.
- [x] 1.2 Add `gif`, `rusqlite` (bundled), and `ureq` (rustls) to `Cargo.toml` while preserving `#![forbid(unsafe_code)]`; verify `cargo check --all-targets` succeeds with no warnings.
- [x] 1.3 Add `Command::AgentDashboard` (`pane-mux agent-dashboard`) to `src/cli.rs`, `src/main.rs`, and `src/commands/agent_dashboard.rs` with a Rex-only backend guard mirroring `FLOAT_ONLY` (printing a descriptive stderr error and exiting with code 2 on the tmux backend without connecting to tmux); verify CLI parsing and backend-rejection unit tests pass.

## 2. Rex Agent Snapshot and Non-Closing Pane Jump

- [x] 2.1 Implement `src/rex/agent_snapshot.lua` and `RexCli::agent_snapshot()` to enumerate all Rex sessions, windows (tabs), and tiled/floating blocks (including minimized floats) while querying `com.superlogical.terminal.process` (foreground + ancestors) and `com.superlogical.terminal.program_status` (OSC 7501 records) with `pcall` resilience for vanished blocks; verify deserialization and vanished-block resilience with `FixtureRunner` unit tests.
- [x] 2.2 Implement `RexCli::jump_to_block()` to unminimize minimized floating layers (`session.set_layer_state`), focus the target block (`session.focus_block`), and invoke `client.perform("session.select", { session_id, window_id })` on the resolved Rex app client without exiting, returning non-fatal warning messages for Remote Control / ambiguous-client fallbacks; verify all branches with `FixtureRunner` unit tests.

## 3. Self-Contained Agent Tracking and Structured Log Box

- [x] 3.1 Implement `src/dashboard/agents/discovery.rs` to identify `pi`, `claude`, `codex`, and `antigravity` agents from Rex snapshot records (preferring `program_status.records[].effective_app`/`app` for `node`-hosted harnesses like `pi`, falling back to `foreground` and `ancestors` process matching) and resolve 5-state status (`blocked` > `error` > `working` > `done` > `idle`) with transcript/process fallback; verify with unit tests covering all 4 harnesses and state priorities.
- [x] 3.2 Implement read-only local session/transcript adapters for `pi`, `claude`, `codex` (read-only SQLite `state_*.sqlite` + rollout JSONL), and `antigravity` (`presence/` + `transcript_full.jsonl`) in `src/dashboard/agents/adapters/` to extract model, thinking/effort level, and context utilization percentage (using each harness's token numerator/window formula and 1,048,576 default for Gemini); verify each adapter against fixture files and missing/malformed file cases with unit tests.
- [x] 3.3 Implement incremental structured Log Box parsing in `src/dashboard/agents/log_feed.rs` (byte-offset tracking with truncation/replacement reset, 300-entry FIFO buffer, `HH:MM` minute headers, folded consecutive read/grep/glob bursts, collapsed `×N` duplicates while preserving prompts, and path/command shortening); verify incremental appends, truncation resets, folding, and collapsing with unit tests.

## 4. Kitty Graphics Native Animation and Sprite Bank

- [x] 4.1 Implement `src/dashboard/sprites/catalog.rs` embedding all 76 GIFs from `assets/pmux-bot/` via `include_bytes!`; verify catalog completeness (all 4 harnesses x 5 states non-empty) with unit tests.
- [x] 4.3 Randomize each agent's sprite on entry and re-entry, preserve blocked and long-idle preferences, and test refresh stability, transitions and cleanup.
- [x] 4.2 Implement `src/dashboard/sprites/kitty.rs` for lazy GIF RGBA frame compositing, Kitty Graphics Protocol animation upload (`a=t`, `a=f` with frame delay `z`, `a=a,s=3,v=1`), virtual placement (`a=p,U=1,c=4,r=2`), `U+10EEEE` Unicode placeholder cell generation, and delete-all teardown (`a=d,d=a`); verify emitted Kitty escape sequences and placeholder cells with unit tests.

## 5. Provider Usage Hybrid Fetcher and Cross-Process Cache

- [x] 5.1 Implement and test atomic profile-specific caching, 45s stale locks, last-success retention, Claude 300/60s and other 60/15s auto/manual floors and persistent 429 Retry-After or exponential backoff.
- [x] 5.2 Implement and test Claude Keychain-first profile-aware OAuth, bounded Codex app-server rate limits, and Antigravity grouped fractions and resets. Verify no Pi or direct Codex auth reads and sanitized failures.

## 6. Dashboard State, Responsive UI, and Mouse/Keyboard Input

- [x] 6.1 Implement `src/dashboard/state.rs` managing active tab (`Agents`/`Usage`), `(session, tab)` grouping and urgency ordering (`blocked` > `error` > `working` > `done` > `idle`), group expansion set, group vs inner-agent focus, `j`/`k`/`Ctrl+u`/`Ctrl+d`/`e`/`c`/`Enter`/`Esc`/`q`/`Tab`/`Shift+Tab`/`r` transitions, and unified click-to-focus / second-click-to-jump dispatch; verify all state transitions and click flows with unit tests.
- [x] 6.2 Implement `src/dashboard/ui/agents.rs` rendering rounded collapsed group cards (`4x2` sprite row, right chevron, status summary) and responsive expanded group cards (vertical agent list + inline rounded Agent Details box inside the group container, side-by-side at `>= 80` cols and stacked at `< 80` cols) with `pi-arsenal` 6-segment thinking meter, 8-segment context bar (`<=20%` green, `>20%` yellow, `>50%` red), structured Log Box, and `HitMap` recording; verify wide, narrow, collapsed, expanded, and empty layouts with Ratatui `insta` snapshot tests.
- [x] 6.3 Implement `src/dashboard/ui/usage.rs` rendering per-provider rounded boxes (`claude` `#D97706`, `codex` `#10B981`, `agy` 4-stop perimeter gradient `#4285F4` -> `#EA4335` -> `#FBBC05` -> `#34A853`), `pi-qol` 8-segment severity usage bars (`<=60%` green, `>60%` yellow, `>80%` red), reset countdowns, stale/error indicators, and `r: refresh` click target; verify rendering and gradient interpolation with unit and `insta` snapshot tests.
- [x] 6.4 Extend terminal setup/teardown (or add a shared helper in `src/dashboard/terminal.rs`) to enable/disable `EnableMouseCapture` and emit Kitty graphics cleanup (`a=d,d=a`) reliably on normal exit, panic, and `SIGTERM`/`SIGHUP`; verify restore-guard behavior with unit tests.

## 7. Integration Wiring and End-to-End Verification

- [x] 7.1 Wire `src/commands/agent_dashboard.rs` to run the Ratatui + Crossterm event loop with background Agent Poller (2s local / adaptive remote cadence) and Usage Worker threads communicating over `std::sync::mpsc`, handling non-closing Rex pane jumps and inline status notifications; verify clean build and end-to-end command tests.
- [x] 7.2 Run `cargo test` and `cargo clippy --all-targets -- -D warnings` across the full workspace and verify zero failures or warnings, then run a live smoke check of `pane-mux agent-dashboard` inside Rex to verify animated Kitty sprite rendering.
- [ ] 7.3 From Quick Terminal, jump to an agent on a different tab and verify the main Rex window visibly switches to that tab and focuses the pane while the dashboard stays open. Repeat with local and remote connections. Acknowledgment alone is not verification.

  Blocked on live verification: Rex macOS 1.0.1 can report `SessionNotFoundOnServerError` for a listed session or acknowledge `session.select` without changing the view. Retest after a Rex update. Related reports: [session lookup](https://discord.com/channels/1546797889009881158/1581773106199138305), [unchanged view](https://discord.com/channels/1546797889009881158/1583000971947155526).

## 8. Dashboard redesign

- [x] 8.1 Add shared palette, responsive tabs, totals and contextual actions.
- [x] 8.2 Redesign agent cards, inspector, activity and empty state; verify focus and clicks.
- [x] 8.3 Restyle provider cards with branded borders, adaptive meters, freshness and errors; verify snapshots.
