# Design

## Context

`src/picker/app.rs` is a single-threaded loop. Each iteration does three things:
1. Draws if the state is dirty.
2. Calls `event::poll` with a timeout until the next `REFRESH_TICK` (300 ms) and reads **one** event.
3. Calls `State::refresh` once the tick elapses. That call fetches `tree()` and `current()` and may capture the preview.

`State::handle_key` calls `preview_or_message` -> `update_preview` inline (`state.rs:~701`), so every navigation or Find key pays a full `capture()`. That is ~19-20 ms on local Rex and ~6-7 ms on tmux, and can be hundreds of ms on remote Rex. `Mux::preview_interval()` already throttles *tick* captures on Rex to 1 s, but not key-driven ones.

The original `async-picker-and-event-driven-rex` plan solved this with a worker thread, a `Send + Sync` `Mux`, generation IDs, and a `rex events` stream. Review found the following:
- Local latencies are near one key-repeat interval, so the stall comes from **capturing per key**, not from capturing on the UI thread.
- Swapping `RefCell` for `Mutex` would not make `RexCli` safe to share. `tree()` updates four caches separately, which allows torn reads against UI-thread mutations.

This design keeps everything on one thread.

## Goals / Non-Goals

**Goals:**
- At most one preview capture per input burst.
- No intermediate frames or captures while keys are queued.
- First frame drawn without waiting for a capture.
- Rex tree refresh cadence that is cheap locally and safe against slow remote servers.

**Non-Goals:**
- Background worker threads, and `Send + Sync` on `Mux` / `RexCli`.
- A persistent `rex events` subscription.
- Skipping `com.superlogical.terminal.process` lookups in `snapshot.lua` on remote servers. That could be a follow-up if a remote trace shows snapshots dominate.
- Making a single slow capture interruptible. After the user pauses, one capture may still block for its duration. Keys typed meanwhile are buffered by the tty and applied on the next iteration, never lost.

Revisit threads or events only with a **measured remote-Rex trace** showing that this change is insufficient. If threads are added later, the worker must own its own backend client rather than share `&dyn Mux`.

## Decisions

### D1: Mark preview pending; capture from the loop

- `State` gains a `preview_due: Option<Instant>`. Navigation, Find, and focus paths that change `selected_pane()` call a new `mark_preview_pending(now)` instead of `update_preview`. It resets `preview.pane_id`, `scroll`, and `content` the same way `update_preview_at` does today, shows a pending state, and sets `preview_due = now + PREVIEW_DEBOUNCE` (35 ms). Each later key in the burst pushes the deadline forward.
- The loop runs `state.capture_due(tmux, now)` when `preview_due <= now` and no input is pending. That call performs the existing capture branch of `update_preview_at`, preserves the error-to-message behavior, and clears `preview_due`.
- Synchronous mutations (create, rename, delete, paste) keep calling `state.refresh` directly. They are explicit, rare actions and already capture as today.
- **Alternative considered:** a worker thread with generation IDs. Rejected because single-threaded scheduling removes the same per-key cost without shared-state hazards (see Context).

### D2: Drain input before drawing

After `event::poll` reports ready, read events in a loop while `event::poll(Duration::ZERO)` is true. Apply each `Press` key through `handle_key`, returning immediately on `Exit`. Treat `Resize` as dirty. Draw only once the queue is empty. This alone stops the cursor from overshooting under key repeat, because frames no longer lag behind input.

### D3: Loop timeout and refresh scheduling

- The poll timeout is the time until the earliest of `preview_due` and `next_refresh`, capped to stay responsive.
- A periodic refresh runs only when it is due, no input is pending, and `preview_due` is `None`. A refresh that is due while a capture is pending waits for that capture first. This satisfies `Refresh deferred while typing`.
- `State::refresh` keeps its current tick-capture throttling (`preview_interval`).

### D4: Backend-defined refresh cadence

- Add `fn refresh_interval(&self) -> Duration` to `Mux`, defaulting to `REFRESH_TICK` (300 ms). tmux keeps the default.
- `RexCli` records the wall time of its last `tree()` snapshot.
  - **Local** endpoints (`unix://`, from the startup `whoami` endpoint or `-S`/`REX_SERVER`): return 1 s.
  - **Remote** endpoints: return `max(2 s, 4 x last_snapshot)`.
  - The loop measures the next due time from when the previous refresh **finished**, so slow servers are never queried back-to-back.
- **Alternative considered:** a `rex events` stream (dropped). It needs a no-timeout spawn path, reconnect and backoff, orphan-child cleanup, and event names that are not yet verified. It saves only ~22 ms per tick in a short-lived popup.

## Risks / Trade-offs

- **[Risk] Existing state tests assume `handle_key` captures inline.** -> Add a test helper that advances past the debounce and runs `capture_due`, and update the affected assertions. Keep the `refresh_at(now)` style of clock injection for determinism.
- **[Risk] The pending preview flickers empty during fast navigation.** -> Show a dim "..." placeholder (or keep the previous content dimmed) rather than an empty pane. Decide during implementation. Either choice satisfies the spec.
- **[Trade-off] Local Rex shows external changes after up to ~1 s instead of ~0.3 s.** This is within the existing `Live refresh` expectation of "about one second".
- **[Trade-off] One blocking capture after a pause on very slow remote servers.** This is accepted (see Non-Goals) until a measured trace says otherwise.
