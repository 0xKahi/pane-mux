## Performance measurements (task 8.2)

Release-build comparison on macOS 27.2.1 arm64, Rust 1.100.1, tmux 3.8, Rex 1.0.2-preview.2 (API revision 37):

- **Before:** `pc-baseline`, commit `301aae12eacf9176152382a6d06da1c3efc9ef10`.
- **After:** `performance-code-quality-improvemennts-t-pt1`, HEAD `b2daf6f88f25b89d6c387623aaccb47662ebb4ab`.
- Both built successfully with `cargo build --release`, using separate per-tree `target` directories. Only the existing redundant-homepage manifest warning was emitted.

All times below are median wall-clock milliseconds over **10 measured runs**, including process launch and stdout collection.

| Measurement | Before | After | Reduction |
|---|---:|---:|---:|
| tmux `float toggle`: stash, tmux spawns | 37 | 17 | 54.1% |
| tmux `float toggle`: stash, wall time | 221.81 ms | 105.38 ms | 52.5% |
| tmux `float toggle`: unstash, tmux spawns | 34 | 12 | 64.7% |
| tmux `float toggle`: unstash, wall time | 203.49 ms | 73.36 ms | 63.9% |
| Rex startup snapshot/tree fetch (CLI/Lua proxy) | 23.33 ms | 21.95 ms | 5.9% |
| Rex large-scrollback capture (CLI/Lua proxy) | 37.42 ms | 18.78 ms | 49.8% |
| Rex capture stdout bytes (JSON, including framing) | 163,893 B | 279 B | 99.8% |
| Rex capture content bytes (decoded, before Rust row trimming) | 131,072 B | 182 B | 99.9% |
| Rex refresh tick: sequential tree + capture (CLI/Lua proxy) | 61.85 ms | 40.68 ms | 34.2% |

### Method and scope

**tmux:** Used only the private `tmux -L pc-measure` server. For each binary, each of ten fresh sessions had a 160×50 window with one tiled anchor and **two floating panes** (60×20 and 50×15). Ran `pane-mux float toggle <anchor-pane-id>` twice: first stash, then unstash. Set `PANE_MUX_BACKEND=tmux`, `TMUX` to the private socket context, and `TMUX_PANE` to the anchor. A shell wrapper first on `PATH` logged one line per invocation and executed `/opt/homebrew/bin/tmux -L pc-measure "$@"`. Counts exclude fixture setup/cleanup and include every tmux child launched by pane-mux. Spawn counts were identical across all ten trials. Wall times include wrapper/logging overhead. Before trials preceded after trials; these are local measurements, not controlled statistical benchmarks.

**Rex:** Used a temporary Python harness outside both source trees to execute the **exact `src/rex/snapshot.lua` and `src/rex/capture.lua` scripts from each checkout**, with the same client flags and capture arguments as `RexCli`:

```text
rex --autostart=false --timeout 5s -S "$REX_SERVER" do -e <snapshot.lua contents> --json
rex --autostart=false --timeout 5s -S "$REX_SERVER" do -e <capture.lua contents> --json --args '{"session_id":"<scratch>","block_id":"<scratch-block>","budget":131072}'
```

Removed `REX_SESSION`, `REX_BLOCK`, and `REX_CLIENT` from subprocess environments. Created one uniquely labeled scratch session using `session.create`, then a dedicated block using `rex split --shell=none --focus=false ... -- sh -c 'seq 1 200000; exec sleep 300'`. Waited four seconds for output, then warmed both scripts once per version before measurements. The detached terminal had 24 rows. Ran ten trials, alternating which version went first. Each refresh-tick sample independently timed a sequential snapshot invocation followed by capture, rather than summing the separately measured medians.

The snapshot scripts enumerate the live server's sessions (five existing sessions plus the scratch session, six total) and perform their normal read-only attach/bootstrap/process queries; no existing session was renamed, closed, selected, or otherwise mutated. Snapshot stdout medians were 17,207 B before and 18,719 B after; script output schemas differ, and other live sessions can change during timing.

The before capture used the bounded-tail fallback (`partial=true`, 24 rows), returning 128 KiB of decoded content. The after capture used the visible-screen fast path (`partial=false`, `rows=0`, meaning no further row trimming needed). The small after payload reflects this numeric, mostly unstyled screen; it is not a universal 182-byte preview bound.

These Rex numbers measure backend CLI/Lua hot paths, **not complete interactive picker startup or rendering**: they exclude Rust JSON parsing/tree construction, history ranking, ANSI parsing, and terminal drawing. No interactive terminal was needed for the requested snapshot/tree-fetch and tree-plus-capture proxies. Byte counts describe the returned CLI JSON and decoded capture content, not internal server blob traffic or final row-trimmed Rust preview bytes.

### Comparison with proposal and cleanup

The proposal originally reported roughly **35–45 tmux processes per toggle**, and Rex full-scrollback formatting up to **~110 ms / 128 KiB**, versus visible-screen capture **~20 ms / 8 KiB**. This run reproduces a 37-process stash baseline and a 128-KiB baseline capture payload, but the measured baseline capture is faster (~37 ms); the visible-screen result is ~19 ms with substantially smaller output for this particular screen. The original worst-case timing and 8-KiB screen size should not be treated as this run's baseline or guaranteed output sizes.

The private tmux server was stopped (confirmed no server on `pc-measure`). The scratch Rex session was destroyed with `session.destroy`; subsequent `session.list` confirmed only the original five sessions remained. No source files in either checkout were edited, and no commit was made. Temporary harness, raw timings, and spawn logs remain outside the trees at `/tmp/pc-measure.py` and `/tmp/pc-measure-data/`.
