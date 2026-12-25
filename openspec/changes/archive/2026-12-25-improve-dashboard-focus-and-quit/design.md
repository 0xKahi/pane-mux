# Design

## Context

See proposal.md for motivation. Current state that shapes the approach:

- `Focus` already separates `Group(g)` from `Agent { group, agent }`, but `ui/agents.rs` reduces both to a group index before choosing card colors.
- `focused_agent` falls back to a group's first agent, so an expanded group shows details before it is entered.
- Footer messages use one `status_banner` slot with a 6-second lifetime, which any background event can overwrite. The UI loop redraws only when `dirty`, with a special case for that banner expiring.
- Sprite cells encode the Kitty image id in their foreground color, so styling must not change it.

## Goals / Non-Goals

**Goals:**
- Make focus readable from both the card title and the agent row, so it survives clipping.
- Keep the quit decision testable without real delays.

**Non-Goals:**
- Changing focus or jump behavior, configurable timeouts, new theme colors, or Usage tab layout.

## Decisions

### Quit confirmation is separate state
`DashboardState` gets an optional time at which `q` was armed, checked against a 2-second window both when handling `q` and when rendering. `handle_key` clears it for every other non-release key, and `handle_mouse` clears it for button presses. Scrolling and pointer movement leave it alone; it expires soon anyway. Both `q` exit paths use one helper that either arms or returns `Quit`. Tests backdate the stored time, as the banner test already does.

*Alternative:* reuse `status_banner`. Rejected because a poll error could replace the warning while `q` was still armed, and its lifetime is too long.

### The loop redraws on expiry
`run_ui_loop` tracks whether the warning was showing, as it does for the banner, and marks the frame dirty when it ends. The existing 50 ms event poll is precise enough.

### One cursor moves from title to row

| State | Border | Title | Row | Inspector |
|---|---|---|---|---|
| Not focused | `BORDER` | `TEXT` | unmarked | `Preview · <pane>` |
| Hovered | `ACCENT` | `› ` + bold `ACCENT` on `SELECTED` | unmarked | `Preview · <pane>` |
| Entered | `ACCENT` | ` AGENT ` chip (`SELECTED` on `ACCENT`), then bold `ACCENT` title | `›`, both lines on `SELECTED` | `<pane>` |

```
╭ › work · dev ──────────────── 2 agents  ▾ ╮
│  [pi] Pi    ● blocked │ Preview · pi-pane │

╭  AGENT  work · dev ────────── 2 agents  ▾ ╮
│ ›[pi] Pi    ● blocked │ pi-pane           │
```

The chevron uses `SECONDARY` in every state and only shows expansion. `Preview` is a prefix on the existing pane-name line, so card heights do not change. Row tint is painted before the sprite, as today.

*Alternatives:* double or thick borders conflict with the rounded-card requirement. Dimming other cards would hide urgent agents and risks altering sprite cells.

### Narrow titles keep the focus cue first
When width is short, drop the agent count, then shorten the chip to ` A `, then truncate the title text. The cue and the chevron stay. Measure the right-hand title in display columns; it currently uses UTF-8 byte length, which cuts titles two columns early.

### Footer
The warning takes priority over the banner and hints, and does not use the `!` prefix that marks messages. `q` is bold `AMBER` on `SELECTED` and the rest is `TEXT`. The renderer picks the longest of `Press q again to exit`, `q again to exit` and `q again` that fits. Hints become `↵ Enter`, `j/k Groups` and `q Quit` first at group level, and `↵ Jump`, `Esc Back` and `j/k Agents` first inside a group.

## Risks / Trade-offs

- [Holding `q` still quits, because the terminal reports key repeats as presses] → Accepted. The change targets stray taps, and enabling enhanced keyboard reporting would widen the scope.
- [The chip uses title space] → The narrow-title order above, tested at small widths.
- [Text snapshots do not capture color] → Assert cell styles directly for the chip, title and row tint.
