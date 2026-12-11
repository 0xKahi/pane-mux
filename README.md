# pane-mux

<p align="center">
  <a href="#installation">Install</a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="#configuration">Configuration</a> ·
  <a href="#commands">Commands</a> ·
  <a href="CHANGELOG.md">Changelog</a>
</p>

---

A yazi-style terminal picker for tmux and Rex, written in Rust. It provides a three-column tree, a pane preview, configurable key bindings, and themes. Picked targets can be used in shell scripts.

![pane-mux demo](assets/pmux-demo.gif)

## Installation

Install from crates.io:

```sh
cargo install pane-mux --locked
```

Or build from a source checkout:

```sh
cargo install --path . --locked
```

## Quick start

Add this binding to `~/.tmux.conf` to open the session switcher in a popup:

```tmux
bind o popup -w 75% -h 75% -x C -y C -E 'pane-mux switch-session'
```

Reload tmux (`tmux source-file ~/.tmux.conf`), then press `<prefix> o`.

See [docs/usage-examples.md](docs/usage-examples.md) for more examples.

## Backend selection

Set `PANE_MUX_BACKEND=tmux` or `PANE_MUX_BACKEND=rex` to force a backend.
Unset it or leave it empty for automatic detection:

1. If `TMUX` is set, use tmux, even inside a Rex block.
2. Otherwise, if `REX_BLOCK` is non-blank, use Rex.
3. Otherwise, use tmux.

Other override values are errors. The Rex backend requires `rex` on `PATH`
and a running server with API revision 18 or newer. It honors `REX_SERVER`
when set and never starts a server. The `float` commands are tmux-only; in
Rex, use the built-in minimize instead.

## Rex

Run pane-mux from a Rex block, or add the [Rex key bindings](docs/usage-examples.md#open-pane-mux-in-a-rex-floating-block)
to launch `switch-session` (`Ctrl-b`, then `o`) or `move-pane` (`Ctrl-b`, then
`m`) in a floating block. The panes column leaves out the picker's own floating
block, so pane numbering has no gap. If you run pane-mux in a tiled block (for
example, by typing it into an ordinary shell block), that block stays listed
and shows a placeholder when previewed. Like tmux, the preview shows the
block's visible screen, not its scrollback.

While the picker is idle, Rex refreshes the tree about once per second on
local (`unix://`) servers. Remote servers wait at least 2 seconds or four
times the last snapshot's duration, whichever is longer, after each refresh
finishes.

To let `switch-session` change the app view, enable **Remote Control** in
**Settings > General > Client Info**. If Remote Control is off or no app
client is connected, pane-mux still focuses the target on the server, prints
an enablement hint naming the target session to stderr, and exits 0.

When several Rex apps are connected to the same server, `switch-session`
switches the app that opened the picker block (the app that owns the block
pane-mux runs in). If pane-mux can't tell which app to switch, for example if
several apps are connected and the block has no app owner, it still focuses the
picked window or block in its session, leaves every app's view unchanged, and
prints a hint. Set `REX_CLIENT` to an app's label (for example, `jojo-mac`) or
client ID to choose that app.

`picker` prints a full Rex ID (`session:<uuid>`, `window:<uuid>`, or
`block:<uuid>`), which Rex commands accept directly. On Rex API revision 37+
(Rex 1.0.2-preview.2+), panes can be pasted into a new session, a new window
of another session, or floated into another session's window. Programs keep
running, the app's displayed session stays unchanged, and emptied source
windows close (an empty source session is left intact). Older servers refuse
cross-session paste with `rex does not allow moving panes to different session`
and keep the picker open. For floating blocks, use Rex's built-in minimize
rather than `pane-mux float`.

## Configuration

The configuration directory is the first available of:

1. `$PANE_MUX_CONFIG_HOME`, if absolute.
2. `$XDG_CONFIG_HOME/pane-mux`, if `XDG_CONFIG_HOME` is absolute.
3. `$HOME/.config/pane-mux` (also on macOS).

Relative overrides are ignored. If no directory can be resolved, built-in defaults are used.

The directory may contain `config.toml`, `keymap.toml`, and `theme.toml`. Each file is optional; a missing directory is fine. Unknown keys and sections are ignored. Invalid TOML, wrong types, invalid values, unknown key names in `on`, and unknown commands in `run` are errors naming the file; pane-mux then exits with code 2.

For editor validation with Tombi or taplo, put the matching line at the top of each file:

<!-- config.toml -->
```toml
#:schema https://raw.githubusercontent.com/0xKahi/pane-mux/main/schemas/config.json
```

<!-- keymap.toml -->
```toml
#:schema https://raw.githubusercontent.com/0xKahi/pane-mux/main/schemas/keymap.json
```

<!-- theme.toml -->
```toml
#:schema https://raw.githubusercontent.com/0xKahi/pane-mux/main/schemas/theme.json
```

The schemas flag unknown keys and sections even though pane-mux ignores them. For contributors, `just schemas` regenerates `schemas/`; a test fails when the committed schemas are stale.

See [docs/configuration.md](docs/configuration.md) for picker settings, key bindings, find, theme, and the full defaults.

## Commands

- [`picker`](#pane-mux-picker---session--window--pane) - Pick a target and print it to stdout
- [`switch-session`](#pane-mux-switch-session) - Pick a target and switch the app or client to it
- [`move-pane`](#pane-mux-move-pane-target) - Move a pane to a picked destination
- [`float`](#pane-mux-float-stashunstashtoggle-target) - Stash or restore a window's floating panes

For command help, run `pane-mux --help` or `pane-mux picker --help`.

### `pane-mux picker [--session|--window|--pane]`

Prints exactly one target after closing the UI. In tmux, that's a session name,
`session:window_index`, or `session:window_index.pane_index`; in Rex, it's a
full ID. Without a level flag, the focused column determines the output. The UI uses stderr (or
`/dev/tty` when stderr is redirected), leaving stdout available for scripts.

Queued keys are applied before redrawing. Pane previews settle after about 35 ms
without input, showing a dim `...` while pending; the tree is drawn before the
first capture. Periodic refresh waits for idle input and uses the backend's
cadence: 300 ms for tmux, about 1 s for local Rex, and at least 2 s with adaptive
backoff for remote Rex.

Sessions are listed by name. Level flags are mutually exclusive:
`pane-mux picker --session --pane` prints a usage error without opening the UI.

With the panes column focused, `x` cuts the hovered pane; `x` again clears it, or cuts a different pane instead. Press `p` to paste:

- Sessions column: prompt for a new session name, then its window name.
- Windows column: prompt for a new window name in the hovered session.
- Panes column: float the pane in the hovered window using `[floating-pane]` (requires tmux 3.8).

The [Rex move limits](#rex) apply on the Rex backend. Moves do not switch
sessions. After a successful paste, the picker stays open, clears the cut buffer and selects the result. See [picker actions](docs/picker-actions.md#cut-and-paste) for restrictions and the last-pane edge case.

#### Options

- `--session`: Print the picked session (tmux name or Rex session ID).
- `--window`: Print the picked window (tmux `session:window_index` or Rex window ID).
- `--pane`: Print the picked pane (tmux `session:window_index.pane_index` or Rex block ID).

#### Examples

```sh
# Capture a session and switch to it from a shell inside tmux
selected=$(pane-mux picker --session) && tmux switch-client -t "$selected"
```

### `pane-mux switch-session`

Runs inside tmux or Rex and switches to the picked target, including its
window and pane when selected. It prints no target. In Rex, sessions are
listed current first, then by pane-mux's switch history, then in Rex order.

In tmux, sessions are listed current first, then most recently attached on the tmux
server. Ties are ordered by name; never-attached sessions come last, also by
name. The cursor opens on the session below the current one (the most recently
used other session), so `<Enter>` right away switches back to it; with no other
session it opens on the current one. The cursor stays on its session when the
list refreshes. Windows and panes keep their existing order.

#### Examples

```tmux
# ~/.tmux.conf
bind o popup -w 75% -h 75% -x C -y C -E 'pane-mux switch-session'
```

### `pane-mux move-pane [TARGET]`

Opens the picker with `[Move]` and the specified pane already cut and locked. `TARGET` accepts tmux pane targets such as `work:1.2` or `%17`, or Rex block IDs and ID suffixes on Rex. Omitting it uses the current pane and requires running inside tmux or Rex. An unknown target or no target outside either is an error (exit 2).

Use `p` with the same destinations as picker cut/paste above, subject to the [Rex move limits](#rex). A successful paste closes the picker and exits 0 without printing a target; `q` without pasting exits 130. Cancelled prompts, same-window paste and failed moves keep the picker open.

#### Examples

Prefer a popup so the pane running the picker is not itself moved:

```tmux
# ~/.tmux.conf
bind-key M display-popup -E "pane-mux move-pane"
```

Reload tmux (`tmux source-file ~/.tmux.conf`), then press `<prefix> M`.

```sh
pane-mux move-pane work:1.2
```

In tmux, moves are detached, not followed by a client switch. Empty source windows and sessions close normally: moving the last pane of the attached session destroys it, and with `detach-on-destroy on` the client detaches and the popup closes. Floating paste requires tmux 3.8; other paste destinations do not.

### `pane-mux float stash|unstash|toggle [TARGET]`

Requires tmux 3.8. Each action affects the window containing `TARGET` (for example `work:1.2` or `%17`), or the current client's window when omitted. Omitting the target outside tmux, an unknown target, or targeting a stash window is an error (exit 2).

- `stash`: Move all floating panes into the stash, keeping them floating at their original size and position. Tiled panes stay in place; new floats merge into an existing stash.
- `unstash`: Restore all stashed floats with their saved size, position and stacking order, keeping any already-visible floats. If the source window changed size, geometry scales proportionally to fit.
- `toggle`: Stash when any float exists (including floats hidden by zoom) in the window; otherwise unstash.

Stashing an active float focuses the last-active tiled pane; unstashing refocuses the float that was active when stashed. Stash preserves zoom; unstash unzooms first. With nothing to stash or unstash, tmux displays a message and the command exits 0.

#### Examples

```tmux
# ~/.tmux.conf
bind f run-shell 'pane-mux float toggle'
```

```sh
pane-mux float stash work:1.2
pane-mux float unstash work:1.2
```

#### The stash session

The first stash creates `pmux`, an ordinary tmux session tagged with `@pmux_stash=1`. It has one stash window per source window, named after the source `session:window`, with a tiled placeholder pane explaining how to restore. Source renaming or renumbering does not lose the stash. An existing, untagged `pmux` session is never reused: stash fails instead.

`pmux` appears in the picker and `switch-session`. To list it last instead of ranking it by recency, add this to `config.toml` (it does not hide the session):

```toml
[switch-session]
exclude_from_recency = ["pmux"]
```

Unstash removes the emptied stash window; restoring the last stash also removes `pmux`. If a source window is closed, its orphaned stash stays until you clean it up. Open the picker to kill the orphaned window or cut its panes with `x` and paste them elsewhere with `p`; see [picker actions](docs/picker-actions.md).

### Exit codes

| Exit code | Meaning |
| --- | --- |
| 0 | Picked successfully (including the Rex `switch-session` fallback), moved with `move-pane`, or completed a `float` action (including nothing to stash/unstash) |
| 130 | Cancelled without picking or pasting in `move-pane` |
| 2 | Error or invalid command-line usage |


## Releasing

Releases are automated with [release-plz](https://release-plz.dev):

1. Squash-merge pull requests into `main` with a
   [conventional commit](https://www.conventionalcommits.org) title such as
   `feat: add pane filter` or `fix(picker): keep cursor on refresh`. The PR
   title check enforces this; use `!` (for example `feat!:`) for breaking changes.
2. On each push to `main`, release-plz opens or updates a release PR that bumps
   the version in `Cargo.toml`/`Cargo.lock` and updates `CHANGELOG.md`.
3. Merging the release PR publishes the new version to crates.io, tags it
   `vX.Y.Z`, and creates a GitHub Release.
