# Design

## Context

`pane-mux` is a Rust TUI binary (`ratatui 0.30`, `crossterm 0.29`, `#![forbid(unsafe_code)]`, synchronous event loop with no async runtime) that already includes a Rex backend (`src/rex/`) using `rex do -e <lua> --json` snapshots, `RexCli` client resolution, and `client.perform("session.select", ...)`. See `proposal.md` for motivation and scope, and `specs/` for behavioral contracts.

Key constraints shaping the architecture:
- **Zero external agent setup**: No Rex sidecar panes, no required agent skills/hooks.
- **Smooth multi-GIF TUI performance**: Must animate many `64x64` GIF sprites simultaneously alongside scrolling, expanding/collapsing, and mouse clicks without burning CPU or fighting Ratatui's cell diffing.
- **Synchronous Rust codebase**: Keep concurrency simple with bounded `std::thread` workers + `std::sync::mpsc` channels rather than pulling in `tokio`.
- **Single-binary portability**: Embed the 76 curated GIFs (~584 KB) cleanly.

## Goals / Non-Goals

**Goals:**
- Sub-10ms TUI input latency by keeping Rex polling, transcript parsing, and provider usage fetches off the UI thread.
- Zero per-frame pixel re-transmission for animated GIFs by leveraging Rex's native Kitty Graphics Protocol animation and Unicode placeholders (`U=1`).
- Clean modular separation under `src/dashboard/` so agent tracking, Kitty sprite management, TUI layout/hit-testing, and provider usage caching are each independently unit-testable with fixtures.
- Full compliance with `unsafe_code = "forbid"` and existing `pane-mux` exit-code/error conventions.

**Non-Goals:**
- tmux support for `agent-dashboard` (explicitly rejected at startup with exit code 2).
- Terminal mouse-motion hover tracking (replaced by unified click-to-focus / second-click-to-jump).
- Writing to or mutating agent transcripts, or spawning/killing agents from the dashboard.
- Custom user keymap/theme schema expansion in v1 (default keybinds and colors match the spec; config overrides can be layered later without breaking behavior).

## Architecture Overview

```text
+-------------------------------------------------------------------------+
|                    Main TUI Thread (Ratatui + Crossterm)                |
|  - Event loop: keyboard + mouse click + mpsc poll (~50ms tick)          |
|  - DashboardState: active tab, groups, expanded set, focus/cursor       |
|  - Layout + HitMap: records Rects for tabs, chevrons, cards, agent rows |
|  - KittySpriteBank: lazy GIF upload + Unicode placeholder cell emitter  |
+-------------------+-------------------------------+---------------------+
                    | mpsc commands / updates       | mpsc refresh / updates
                    v                               v
+-----------------------------------+   +---------------------------------+
|  Agent Poller Thread              |   |  Usage Worker Thread            |
|  - Rex Lua agent_snapshot.lua     |   |  - Shared file cache + lock     |
|    (sessions, tabs, blocks,       |   |  - agy: `agy usage --json`      |
|     process tree, program_status) |   |  - claude: OAuth HTTP GET       |
|  - Harness Adapters (pi, claude,  |   |  - codex: app-server stdio      |
|    codex, agy): incremental       |   |  - per-profile refresh limits   |
|    transcript + SQLite readers    |   +---------------------------------+
+-----------------------------------+
```

## Decisions

### 1. Animated GIF Rendering: Native Kitty Graphics Animation + Unicode Placeholders (`U=1`)
- **Decision**: Decode each `64x64` GIF lazily on first use with the `gif` crate, composite frames to RGBA, upload once to Rex using Kitty Graphics Protocol (`a=t` for frame 1, `a=f` for subsequent frames with per-frame delay `z=<ms>`, `a=a,s=3,v=1` for infinite loop), and create a virtual placement (`a=p,U=1,c=4,r=2`). Render sprites directly inside Ratatui cells using Kitty Unicode placeholder characters (`U+10EEEE` + row/col diacritics + image ID encoded in foreground RGB).
- **Rationale**: Rex supports full Kitty Graphics Protocol including native animation and Unicode placeholders (`mac/0.1.0-preview.19`, `server/1.0.0`). Because Rex drives the animation loop natively and Ratatui only writes standard Unicode cells, scrolling, clipping, expanding/collapsing, and rendering 20+ agents simultaneously costs nearly zero CPU and zero bytes per frame after initial upload.
- **Cleanup**: Issue Kitty delete-all (`a=d,d=a`) on TUI teardown (normal exit, panic hook, signal restore).
- **Alternatives considered**:
  - *Manual frame-by-frame Kitty re-placement on a 60ms timer*: High bandwidth, fights Ratatui diffing, flickers on scroll.
  - *Half-block Unicode (`▀`/`▄`) software rendering*: Low resolution (`4x4` pixels for `4x2` cells), destroys pixel art clarity.
  - *`ratatui-image`*: Does not support animated GIFs via Kitty native animation frames.

### 2. Asset Embedding: `include_bytes!` for 76 GIFs (`assets/pmux-bot/`)
- **Decision**: Move `tmp/pmux-bot/` into tracked `assets/pmux-bot/` and embed all 76 GIFs (~584 KB total) into the binary via a compile-time lookup table (`include_bytes!`). Upload lazily per `(harness, state, variant)`.
- **Rationale**: Eliminates runtime asset discovery bugs across `cargo install`, Homebrew, and worktrees while keeping startup instant (only visible sprites are decoded/uploaded).
- **Variation selection**: Randomly choose an eligible GIF per block on first observation and each harness, state or effective preference change. Preserve the choice across polls and redraws; forget absent blocks. Prefer matching blocked reasons and, after five minutes idle, sleep or lying-down. Independent draws may repeat.
- **Alternatives considered**: Loading from XDG/runtime directory — fragile for distribution and unnecessary for 584 KB.

### 3. Self-Contained Rex Agent Discovery & 5-State Resolution
- **Decision**: Add a dedicated `src/rex/agent_snapshot.lua` executed via `rex do -e ... --json` (reusing `RexCli`'s runner, timeout, and `session.bootstrap`/`session.attach` fallback). For each terminal block across all sessions, query:
  1. `com.superlogical.terminal.program_status` (OSC 7501 records: `state`, `app`, `effective_app`, `kind`, `msg`, `updated_at`, `owner.pid`).
  2. `com.superlogical.terminal.process` (`foreground` + `ancestors`: `name`, `argv0`, `path`, `pid`, `cwd`).
- **Harness identification**: Match `program_status.records[].effective_app` / `app` first (handles `node`-hosted harnesses like `pi` where `foreground.name == "node"`), then fall back to matching `foreground` and `ancestors` (`name`/`argv0`/`path`) against `pi`, `claude`, `codex`, `agy`/`antigravity`.
- **State resolution**: Priority across OSC 7501 records is `blocked` > `error` > `working` > `done` > `idle` (tie-breaking on root record / newest `updated_at`). If no OSC 7501 record exists, fall back to transcript/process heuristics.
- **Polling cadence**: 2 seconds on local `unix://` servers (bounded by `4 * last_duration` on remote servers, mirroring `rex-backend`).

### 4. Local Session & Transcript Readers (Telemetry + Structured Log Box)
- **Decision**: Implement four lightweight, read-only harness adapters in `src/dashboard/agents/`:
  - **Pi**: Resolve session JSONL from `~/.pi/agent/state/rex/<pid>.json` or newest matching `~/.pi/agent/sessions/--<encoded-cwd>--/*.jsonl`. Context % = `(input + cacheRead + cacheWrite) / contextWindow`.
  - **Claude**: Resolve `~/.claude/sessions/<pid>.json` -> `~/.claude/projects/<project>/<session>.jsonl` (plus optional `~/.claude/state/statusline/<session_id>.json` if present). Context % = `(input_tokens + cache_read_input_tokens + cache_creation_input_tokens) / contextWindow`.
  - **Codex**: Read `~/.codex/state_<n>.sqlite` (`threads` table -> `rollout_path`, `model`, `reasoning_effort`) using read-only SQLite (`rusqlite` with `SQLITE_OPEN_READ_ONLY` + `SQLITE_OPEN_NO_MUTEX` or immutable/busy-timeout handling). Context % = `last_token_usage.input_tokens / model_context_window`.
  - **Antigravity (`agy`)**: Locate active conversation via `~/.gemini/antigravity-cli/presence/` (falling back to latest matching conversation) -> `brain/<id>/.system_generated/logs/transcript_full.jsonl`. Parse effort from model suffix; default window `1_048_576`.
- **Incremental Log Box parser**: Track `(path, byte_offset, file_len, inode)` per agent so each poll only reads newly appended bytes (resetting on truncation/replacement). Retain a 300-entry ring buffer, fold consecutive read/grep/glob entries (`▸ read N files`), collapse consecutive identical entries (`×N`, never collapsing user prompts), format `HH:MM` minute headers, and render newest fitting lines in chronological order.

### 5. Responsive Card Layout & Hit-Testing
- **Decision**: On each render pass, compute the vertical list of group cards and simultaneously populate a `HitMap` (`Vec<(Rect, HitTarget)>`) for mouse clicks:
  - `HitTarget::Tab(Tab)`
  - `HitTarget::GroupChevron(group_idx)`
  - `HitTarget::GroupCard(group_idx)`
  - `HitTarget::CollapsedSprite(group_idx, agent_idx)`
  - `HitTarget::AgentRow(group_idx, agent_idx)`
  - `HitTarget::UsageRefresh`
- **Responsive layout**: Use a shared lavender focus accent, muted borders, semantic status dots and native background. Branded tabs, global counts and contextual shortcuts adapt to available space. Keep native 4×2 placements, adding labels and breathing room in the overview. Separate the inspector and timestamped activity from the list with one vertical rule at >=80 columns or horizontal rule below 80.
- **Terminal mouse mode**: Enable `EnableMouseCapture` on setup (and always pair with `DisableMouseCapture` in `RestoreGuard` / panic hook / signal handler), handling only `MouseEventKind::Down(MouseButton::Left)` and scroll wheel (`ScrollUp`/`ScrollDown`), ignoring `MouseEventKind::Moved`.

### 6. Non-Closing Rex Pane Jump
- **Decision**: Add `RexCli::jump_to_block(session_id, window_id, block_id, is_minimized)` reusing `RexCli`'s existing app-client resolution (`REX_CLIENT` -> client owning `REX_BLOCK` -> single attached app client). Steps:
  1. If minimized, call `session.set_layer_state` (`state = "normal", focus = true`).
  2. Call `session.focus_block` (`session_id`, `block_id`).
  3. Call `client.perform` with `action = "session.select"`, `args = { session_id, window_id }`.
  4. Never exit the dashboard; surface Remote Control / ambiguous-app hints as a transient status banner in the footer.

### 7. Provider Usage Hybrid Fetcher & Cross-Process Cache
- **Decision**: Implement `src/dashboard/usage/` modeled on `pi-qol`'s proven rate-limit protection:
  - **Cache directory**: Keep atomic writes and exclusive locks under `${XDG_CACHE_HOME:-~/.cache}/pane-mux/usage-cache/`, keyed by provider and profile (Claude config directory, Codex home, or default Antigravity home). Ignore legacy provider-only entries. Recover stale locks after 45s, longer than the bounded fetch.
  - **TTL rules**: Persist attempts before fetching. Auto/manual floors: Claude 300/60s, others 60/15s, inclusive. Persist HTTP 429 Retry-After or exponential backoff across processes, gating both modes and retaining prior success on transient errors.
  - **Fetchers**:
    - `agy`: Run `agy usage --json` (10s timeout); label command.data.groups[].buckets[] by group and window, convert remaining_fraction to percent used, and parse optional reset_time.
    - `claude`: GET https://api.anthropic.com/api/oauth/usage with Bearer and anthropic-beta: oauth-2025-04-20 (10s). Prefer macOS Claude Code-credentials Keychain for the default profile, then its .credentials.json. For a custom CLAUDE_CONFIG_DIR use only its file unless the profile-specific service can be identified reliably.
    - `codex`: Run `codex app-server --stdio` inheriting CODEX_HOME. Bound startup and JSON-RPC initialize, initialized and account/rateLimits/read to 10s; parse primary/secondary windows and reap the child. No direct Codex HTTP or auth file reads. Never use Pi credentials for any provider.
  - **Usage presentation**: Provider-colored rounded borders (amber for Claude, green for Codex, a continuous four-color perimeter gradient for Antigravity), provider-colored titles, aligned adaptive bars, freshness and actionable errors.

## Risks / Trade-offs

- **[Quick Terminal `session.select` target]** -> Rex's server has no concept of a Quick Terminal; `session.select` targets the macOS app client. *Mitigation*: Verify live in Rex Quick Terminal during implementation; if `REX_CLIENT` or client filtering is needed when multiple Rex apps are connected (e.g. Tailscale remote Mac), reuse `RexCli`'s existing `REX_CLIENT` / self-owner resolution and display an inline hint when ambiguous.
- **[Provider schema changes]** -> Claude HTTP, experimental Codex RPC or Antigravity CLI can change. Use bounded calls, sanitized errors, profile-specific cooldowns and cached last success on transient failures.
- **[SQLite contention on Codex `state_*.sqlite`]** -> Codex actively writes to its SQLite DB. *Mitigation*: Open read-only with short busy timeout and skip gracefully on lock errors without failing the poll cycle.
- **[Kitty graphics state on terminal crash/resize]** -> Orphaned Kitty images if the process terminates abruptly. *Mitigation*: Clear all Kitty images (`a=d,d=a`) in `RestoreGuard::drop`, panic hook, and signal handler alongside `DisableMouseCapture` and `LeaveAlternateScreen`.
- **[Binary size & dependency weight]** -> Adding `gif`, `ureq`, and `rusqlite` increases compile time and binary size. *Mitigation*: Keep `ureq` with minimal TLS features (`rustls`), `rusqlite` with `bundled` only for read-only queries, and embed the 584 KB GIFs directly with zero extra image-processing crates.
