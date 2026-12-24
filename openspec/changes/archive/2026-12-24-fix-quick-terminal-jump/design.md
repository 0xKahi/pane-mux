# Design

## Context

See proposal.md for motivation. A dashboard jump runs on the agent poller thread and calls `RexCli::jump_to_block`: restore a minimized layer, `session.focus_block` on the server, then `session.select` on the app client.

Tested live on Mac 1.0.2-preview.1 with server 1.1.0-preview.2, reading the window titles after each step:

| Sequence | Main window |
|---|---|
| Select with the main window active | switches |
| Select with the Quick Terminal active | unchanged, exit 0 |
| Toggle Quick Terminal, then select (0, 0.4 and 1.5s apart) | switches |
| Same, to another tab of the current session | switches |
| Same, with Finder in front | switches, but Finder stays in front until `rex app` |

These commands were issued from a pane in the main window, not from the dashboard. Remote sessions were not tested.

Rex offers `client.quick_terminal.toggle` only. No explicit hide action or visibility query was found.

## Goals / Non-Goals

**Goals:**
- Keep the workaround confined to one branch so it is easy to delete once Rex fixes the bug.
- Never toggle unless the Quick Terminal is expected to be visible.

**Non-Goals:**
- `switch-session` run from the Quick Terminal. It uses a separate path (`RexCli::switch`) and exits afterwards.
- Selecting sessions on a host other than the dashboard's server.
- A setting to choose between hiding and staying visible.

## Decisions

**Detect the Quick Terminal by the dashboard's own session label.** `agent_snapshot` already locates the dashboard's block to record `last_current`. It will also record whether that session is labelled `quick-terminal`, and reset the flag when the block is not found. A jump only comes from a key press or click, so the Quick Terminal is visible at that moment. Alternative: macOS accessibility APIs could report visibility, but need a permission grant and do not work remotely.

**Order: resolve app, toggle, select, bring forward.**

```
unminimize + focus block
        |
in Quick Terminal and target in another session? --no--> select (as today)
        | yes
resolve app client --fail--> hint, no toggle
        |
toggle --fail--> hint, no select
        |
select --fail--> toggle back, hint
        |
rex app (best effort)
```

Resolving first avoids hiding the dashboard when the jump cannot work. If the toggle command fails, visibility is unknown, so pane-mux does not toggle again. The app client is resolved once and reused for every step.

**No delay between toggle and select.** The switch worked with none. Alternative: a fixed sleep adds latency without evidence that it helps.

**Drop queued jumps after a Quick Terminal jump.** Jumps queue on a channel, so a double Enter would run the sequence twice and the second toggle would show the Quick Terminal again. After a jump that toggled, the poller drains pending jumps while still honoring a queued shutdown. `jump_to_block` must therefore report that it toggled as well as any hint. Normal jumps keep their current queueing.

**Run `rex app` only when `REX_APP` names an existing path.** Rex sets `REX_APP` in its terminals, and `rex app` acts on the machine running the command, so the check skips hosts without the app. The value is read in `RexCli::new`, alongside `REX_CLIENT`, and stays unset in `with_runner` so tests are deterministic. A failure is ignored because the jump itself succeeded. Alternative: `client.visibility.toggle` could hide Rex instead of showing it.

## Risks / Trade-offs

- [The `quick-terminal` session is opened in a normal window, or another session is given that label] -> The toggle would show the Quick Terminal instead of hiding it. Accepted, since Rex exposes nothing to tell these apart.
- [The user renames the Quick Terminal session] -> Detection misses and the jump behaves as it does today.
- [The user hides the Quick Terminal between pressing Enter and the jump running] -> The toggle would show it. The window is short, usually at most one agent snapshot.
- [Rex fixes `session.select`] -> The workaround still works. Remove the branch then, if staying visible is preferred.
- [Rex reports success without switching for another reason] -> pane-mux cannot detect this. The status wording stays "requested".
