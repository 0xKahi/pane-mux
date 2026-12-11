# tmux-picker Specification

## Purpose

Lets users browse, preview and manage their tmux sessions, windows and panes from a keyboard-driven TUI, and pick one as a tmux target that is printed to stdout for use in shell scripts and other pane-mux commands.

## Requirements

### Requirement: Three-column tmux tree
The picker SHALL display three always-visible columns: sessions, windows of the hovered session, and panes of the hovered window. Each row SHALL be prefixed with its level icon (session `` (U+F489), window `󱂬` (U+F10AC), pane `` (U+EBC8); Nerd Font glyphs) unless the theme overrides it. On open, the sessions column SHALL be focused.

#### Scenario: Initial view
- **WHEN** the user runs `pane-mux picker` with tmux sessions `work` and `dotfiles`
- **THEN** the sessions column lists `work` and `dotfiles` and is focused
- **AND** the windows column lists the windows of the hovered session
- **AND** the panes column lists the panes of that session's active window

#### Scenario: Hover changes child columns
- **WHEN** the user moves the cursor from session `work` to session `dotfiles`
- **THEN** the windows and panes columns update to show `dotfiles`' windows and its active window's panes

### Requirement: Column navigation
The picker SHALL let the user move the cursor within the focused column (next, previous, page, top, bottom) and move focus to the previous or next column. Focus SHALL NOT move past the sessions or panes columns.

#### Scenario: Move focus right
- **WHEN** the sessions column is focused and the user presses `l`
- **THEN** the windows column becomes focused with the cursor on the session's active window

#### Scenario: Boundary
- **WHEN** the panes column is focused and the user presses `l`
- **THEN** focus remains on the panes column

### Requirement: Persistent pane preview
The picker SHALL show a rounded-border preview box containing the visible contents (with colours) of one pane, chosen as follows: sessions column focused → hovered session's active window's active pane; windows column focused → hovered window's active pane; panes column focused → hovered pane.

#### Scenario: Preview follows session hover
- **WHEN** the sessions column is focused and session `work` is hovered, whose active window is `1` with active pane `0`
- **THEN** the preview shows the contents of `work:1.0`

#### Scenario: Preview follows pane hover
- **WHEN** the panes column is focused and pane `work:1.2` is hovered
- **THEN** the preview shows the contents of `work:1.2`

### Requirement: Preview layout configuration
The preview box SHALL span the full width of the screen and be placed below the columns by default, or above them when `preview_position = "top"`. Its height SHALL be `preview_ratio` percent of the available area, defaulting to 50.

#### Scenario: Defaults
- **WHEN** no user config sets preview options
- **THEN** the preview occupies the bottom 50% of the picker area

#### Scenario: Top preview
- **WHEN** config sets `preview_position = "top"` and `preview_ratio = 75`
- **THEN** the preview occupies the top 75% and the columns the remaining area below it

### Requirement: Preview scrolling
The user SHALL be able to scroll the preview contents up and down by half a page (`<C-u>` / `<C-d>` by default). Scroll position SHALL reset when the previewed pane changes.

#### Scenario: Scroll preview
- **WHEN** the user presses `<C-u>` while the preview shows a pane with history
- **THEN** the preview shows content half a page further up

### Requirement: Self-pane preview suppression
When the picker runs inside a regular tmux pane, the preview SHALL NOT render that pane's contents and SHALL show a placeholder instead. When the picker runs inside a tmux popup, no pane is suppressed.

#### Scenario: Picker in a normal pane
- **WHEN** the picker runs in pane `work:1.0` and that pane is the previewed pane
- **THEN** the preview shows a placeholder message instead of the pane contents

#### Scenario: Picker in a popup
- **WHEN** the picker runs inside `tmux display-popup` and the previewed pane is the client's current pane
- **THEN** the preview shows that pane's contents

### Requirement: Live refresh
The picker SHALL periodically refresh the tmux tree and the preview so that external changes (new/killed sessions, pane output) appear without user input, preserving the cursor on the same item when it still exists.

#### Scenario: External session created
- **WHEN** another process runs `tmux new-session -d -s extra` while the picker is open
- **THEN** `extra` appears in the sessions column within about one second

### Requirement: Pick and print target
On `<Enter>`, the picker SHALL exit and print exactly one line to stdout: the target of the hovered item at the output level, in the active backend's target format. On the tmux backend the target SHALL be formatted `session`, `session:window_index` or `session:window_index.pane_index`. On the Rex backend the format is defined by `rex-backend`. The output level SHALL be set by `--session`, `--window` or `--pane` (mutually exclusive); without a flag it SHALL be the focused column's level. The UI SHALL never be written to stdout.

#### Scenario: Session flag from pane column
- **WHEN** the user runs `pane-mux picker --session`, focuses the panes column, hovers `work:1.2` and presses `<Enter>`
- **THEN** stdout is exactly `work\n` and the exit code is 0

#### Scenario: Default level follows focus
- **WHEN** the user runs `pane-mux picker` without a level flag, focuses the windows column on window `1` of `work` and presses `<Enter>`
- **THEN** stdout is exactly `work:1\n`

#### Scenario: Captured in a script
- **WHEN** a script runs `selected=$(pane-mux picker --session)` and the user picks `work`
- **THEN** the picker UI is visible on the terminal and `$selected` equals `work`

#### Scenario: Conflicting flags
- **WHEN** the user runs `pane-mux picker --session --pane`
- **THEN** the command prints a usage error to stderr and exits with code 2 without opening the UI

#### Scenario: Rex backend
- **WHEN** the Rex backend is active and the user picks a block with `pane-mux picker --pane`
- **THEN** stdout is exactly that block's full Rex ID followed by a newline

### Requirement: Cancel and exit codes
Quitting without picking SHALL print nothing to stdout and exit with code 130. Errors (tmux unavailable, no tmux server, invalid config) SHALL print a message to stderr and exit with code 2.

#### Scenario: Cancel
- **WHEN** the user presses `q` in the picker
- **THEN** stdout is empty and the exit code is 130

#### Scenario: No tmux server
- **WHEN** no tmux server is running
- **THEN** the picker prints an error to stderr and exits with code 2

### Requirement: Current-item markers
The picker SHALL mark the current session, window and pane (those of the tmux client the picker belongs to) with the theme's active indicator text (default `*`, magenta) placed before the icon, so a row reads `* <icon> <name>`. Rows that are not current SHALL reserve the same width so names stay aligned. The current item's name SHALL NOT be restyled.

#### Scenario: Current session marked
- **WHEN** the picker is opened from client attached to session `work`
- **THEN** the `work` row reads `* <icon> work` with `*` in the active indicator colour

### Requirement: Hovered-row indicator
Each column's hovered row SHALL be styled by position relative to the focused column (yazi model): focused column `indicator.current`, columns left of it `indicator.parent` (both default `reversed`), columns right of it `indicator.preview` (default `underline`), patched over the row's text style across the full inner width. On rows filled by `bg` or `reversed`, icon and marker SHALL drop their colours; on underline rows they SHALL keep them.

#### Scenario: Focus on sessions
- **WHEN** the sessions column is focused
- **THEN** the hovered session row is reversed, and the hovered window and pane rows are underlined

#### Scenario: Focus on panes
- **WHEN** the panes column is focused
- **THEN** the hovered session and window rows use the parent style and the hovered pane row the current style, all reversed

#### Scenario: Uniform hover background
- **WHEN** a session row with a coloured icon is hovered in a reversed column
- **THEN** the icon cell and the name cells have the same background

#### Scenario: Underline keeps colours
- **WHEN** a row with a coloured icon and the `*` marker is hovered in a column right of the focused one
- **THEN** the row is underlined and the icon and `*` keep their own colours
- **AND** the underline has one colour across the row: the entry text colour

### Requirement: Hovered-row padding caps
When a hovered row's indicator style has a `bg` or is `reversed`, the row SHALL start with `[indicator] padding.open` and end with `padding.close` at the column's right edge, drawn in the highlight colour against the terminal background. Otherwise (e.g. underline), and on unhovered rows, those positions SHALL be spaces.

#### Scenario: Rounded padding
- **WHEN** the theme sets `[indicator] padding = { open = "<", close = ">" }` and a row is hovered in a reversed column
- **THEN** that row begins with `<` and ends with `>` at the column's right edge

#### Scenario: No caps for underline
- **WHEN** a row is hovered in a column right of the focused one
- **THEN** it is underlined and has spaces instead of caps

### Requirement: Row text colours
Session and window names SHALL be drawn in the theme's `[picker] session` / `window` text styles, defaulting to the same colour as their icons. Pane names SHALL use the `[picker] pane` style, which defaults to `white`.

#### Scenario: Session name colour
- **WHEN** no user theme is set
- **THEN** an unhovered session name has the same fg as the session icon

### Requirement: Create session and window
The picker SHALL let the user create a session (sessions column focused) or a window in the hovered session (windows column focused) via a name input prompt. Submitting an empty name SHALL use tmux's default naming. Creation SHALL be a no-op when the panes column is focused.

#### Scenario: Create session
- **WHEN** the sessions column is focused, the user presses `a`, types `notes` and presses `<Enter>`
- **THEN** a detached session `notes` is created and the cursor moves to it

#### Scenario: Create window
- **WHEN** the windows column is focused on session `work`, the user presses `a`, types `logs` and presses `<Enter>`
- **THEN** a window named `logs` is created in `work` and the cursor moves to it

#### Scenario: Cancel input
- **WHEN** the input prompt is open and the user presses `<Esc>`
- **THEN** the prompt closes and nothing is created

### Requirement: Rename session and window
The picker SHALL let the user rename the hovered session or window via an input prompt pre-filled with the current name. Rename SHALL be a no-op when the panes column is focused.

#### Scenario: Rename session
- **WHEN** session `work` is hovered, the user presses `r`, replaces the text with `job` and presses `<Enter>`
- **THEN** the session is renamed to `job` and remains hovered

### Requirement: Delete with confirmation
The picker SHALL let the user delete the hovered session, window or pane after a confirmation prompt. Deleting the current session, window or pane SHALL be refused with an on-screen error and no prompt.

#### Scenario: Delete confirmed
- **WHEN** the user hovers window `dotfiles:2`, presses `d d` and confirms with `y`
- **THEN** window `dotfiles:2` is killed and removed from the list

#### Scenario: Delete declined
- **WHEN** the confirmation prompt is open and the user presses `n`
- **THEN** nothing is deleted

#### Scenario: Delete current refused
- **WHEN** the user hovers the current session and presses `d d`
- **THEN** no prompt appears, an error message is shown, and nothing is deleted

### Requirement: tmux errors are non-fatal in the UI
If a create, rename or delete operation fails in tmux, the picker SHALL show the tmux error message on screen and remain open.

#### Scenario: Duplicate session name
- **WHEN** the user creates a session named `work` while `work` already exists
- **THEN** the picker shows tmux's error and stays open

### Requirement: Multi-key sequences and help
The picker SHALL support key bindings made of multiple keys (e.g. `g g`, `d d`), showing a popup of possible continuations after a prefix key. A help popup (`?` / `<F1>`) SHALL list all active bindings with descriptions.

#### Scenario: Which popup
- **WHEN** the user presses `g`
- **THEN** a popup lists bindings starting with `g`, and pressing `g` again moves the cursor to the top

#### Scenario: Help
- **WHEN** the user presses `?`
- **THEN** a popup lists the key bindings and their descriptions

### Requirement: Sessions ordered by name
Unless a command specifies another session order, the picker's sessions column SHALL list sessions in tmux's session order, which is by name. The cursor SHALL open on the first row. Windows SHALL be listed by window index and panes by pane index.

#### Scenario: Plain picker order
- **WHEN** sessions `work`, `dotfiles` and `home` exist, the client is on `work`, and the user runs `pane-mux picker`
- **THEN** the sessions column lists `dotfiles`, `home`, `work` in that order, with the cursor on `dotfiles`

#### Scenario: Recency does not affect the plain picker
- **WHEN** the client most recently switched from `work` to `home` and the user runs `pane-mux picker`
- **THEN** the sessions column still lists sessions by name

### Requirement: Stashed-float indicator on window rows
A window row SHALL show the theme's `[icons] stashed` indicator when that window has floats stashed by `pane-mux float stash`, with `$count` replaced by the number of stashed floats. The stash SHALL be matched to its source window by identity, so renaming or renumbering the window keeps the indicator. Windows with nothing stashed SHALL show no stash indicator.

#### Scenario: Window with stashed floats
- **WHEN** two floats of window `work:1` are stashed and the picker shows the windows of `work`
- **THEN** the `1: editor` row reads `1: editor  󰦤 2` with `󰦤 2` in `lightcyan`

#### Scenario: Nothing stashed
- **WHEN** window `work:2` has no stashed floats
- **THEN** its row shows no stash indicator

#### Scenario: Renamed source window
- **WHEN** floats of window `work:1` are stashed and the window is then renamed to `build`
- **THEN** the `1: build` row shows the stash indicator with the same count

#### Scenario: Placeholder pane killed
- **WHEN** one float of `work:1` is stashed and the user killed that stash window's placeholder pane
- **THEN** the `work:1` row shows `󰦤 1`

#### Scenario: Live update after unstash
- **WHEN** the picker is open showing `work:1` with a stash indicator and another client runs `pane-mux float unstash` on `work:1`
- **THEN** the indicator disappears from the `work:1` row within about one second

### Requirement: Pane-mode indicator on pane rows
A pane row SHALL show the theme's `[icons] copy_mode` indicator when the pane is in tmux `copy-mode` or `view-mode`. Panes in no mode, or in any other mode, SHALL show no mode indicator.

#### Scenario: Pane in copy mode
- **WHEN** pane `work:1.1` running `zsh` is in copy mode and the picker shows the panes of `work:1`
- **THEN** the `1: zsh` row reads `1: zsh  󱣱` with `󱣱` in `lightyellow`

#### Scenario: Pane in view mode
- **WHEN** pane `work:1.2` shows `run-shell` output in view mode
- **THEN** its row shows the mode indicator

#### Scenario: Pane in another mode
- **WHEN** pane `work:1.0` is in clock mode
- **THEN** its row shows no mode indicator

### Requirement: Row indicator placement
A row's stash or mode indicator SHALL follow its name after two spaces, inline rather than aligned to the column edge. When the find `[X/Y]` badge is also shown, it SHALL follow the indicator. When the row is too narrow, the name SHALL be clipped before the indicator and badge are.

#### Scenario: Indicator before find badge
- **WHEN** a finder matches the hovered window `1: editor`, which has two stashed floats
- **THEN** the row reads `1: editor  󰦤 2 [X/Y]`

#### Scenario: Long name in a narrow column
- **WHEN** a window with stashed floats has a name longer than its column
- **THEN** the name is clipped and the stash indicator is fully visible before the row's end cap

### Requirement: Row indicator colours follow hover fill
On rows filled by `bg` or `reversed`, stash and mode indicators SHALL drop their colours, so the row background stays uniform. On unhovered and underline-only rows they SHALL keep their own colours.

#### Scenario: Reversed hovered row
- **WHEN** a pane in copy mode is hovered in the focused column with the default theme
- **THEN** the mode indicator cells have the same background as the name cells

#### Scenario: Underlined hovered row
- **WHEN** a window with stashed floats is hovered in a column right of the focused one
- **THEN** the row is underlined and the stash indicator keeps its `lightcyan` colour

### Requirement: Preview errors do not abort startup
When capturing the first preview fails while the picker is starting, the picker SHALL still open, and the preview box SHALL show the capture error. The cause can be that the pane closed, the capture failed, or it timed out. Only failures to read the session tree SHALL prevent the picker from opening.

#### Scenario: Previewed pane closes during startup
- **WHEN** the pane the picker would first preview closes between reading the tree and capturing its contents
- **THEN** the picker opens with all three columns shown
- **AND** the preview box shows the capture error instead of pane contents

#### Scenario: Preview recovers
- **WHEN** the picker opened with a preview error and the user moves to another pane
- **THEN** the preview shows that pane's contents

### Requirement: Terminal restored on termination signals
When pane-mux receives SIGTERM or SIGHUP while the picker is open, it SHALL leave the alternate screen, disable raw mode and show the cursor before exiting. It SHALL print nothing to stdout, and it SHALL exit with a non-zero code.

#### Scenario: Popup killed
- **WHEN** the tmux popup running the picker is closed externally and pane-mux receives SIGHUP
- **THEN** the terminal is back in normal mode with the cursor visible, and nothing was printed to stdout

#### Scenario: Process terminated
- **WHEN** another process sends SIGTERM to pane-mux while the picker is open
- **THEN** the terminal is restored and pane-mux exits with a non-zero code

### Requirement: Current markers follow refresh
On each live refresh, the picker SHALL recompute the current session, window and pane from the backend, and update the current-item markers. The current-item safety checks applied when deleting or submitting SHALL use the refreshed values.

#### Scenario: Current window changes while open
- **WHEN** the picker is open in a popup and the client's current window changes from `work:1` to `work:2` through another client
- **THEN** after the next refresh the current-window marker is on `work:2`

### Requirement: tmux command timeouts
On the tmux backend, every `tmux` invocation SHALL be bounded by a timeout. When tmux does not answer within it, the command SHALL fail with an error naming the timeout instead of waiting indefinitely. Inside the picker the error SHALL be shown and the picker SHALL stay open. Outside the picker it SHALL be printed to stderr with exit code 2.

#### Scenario: tmux server hangs during refresh
- **WHEN** the tmux server stops answering while the picker is open
- **THEN** within the timeout the picker shows an error naming the timeout and still responds to `q`

### Requirement: Pane output with invalid UTF-8 previews
The preview SHALL render pane output that contains bytes which are not valid UTF-8. It SHALL substitute replacement characters for those bytes instead of failing the capture.

#### Scenario: Binary output on screen
- **WHEN** the previewed tmux pane shows output containing invalid UTF-8 bytes
- **THEN** the preview shows the pane's contents with replacement characters where the invalid bytes were
- **AND** no capture error is shown

### Requirement: Responsive input under key repeat
The picker SHALL apply all queued input before drawing a frame. It SHALL capture the preview for a newly selected pane only after about 35 ms without input, and SHALL draw its first frame before the initial capture. Periodic refresh SHALL wait while input or a preview capture is pending. These rules SHALL NOT change which item a key selects or acts on.

#### Scenario: Held navigation key captures once
- **WHEN** the user holds `j` and 10 navigation key events arrive in quick succession, each selecting a different pane
- **THEN** the cursor ends on the pane selected by the tenth event
- **AND** exactly one preview capture runs after the keys stop, and it is for that pane

#### Scenario: Queued keys applied before redraw
- **WHEN** 3 navigation key events are already queued when the picker reads input
- **THEN** all 3 are applied before the next frame is drawn, and no frame shows an intermediate cursor position

#### Scenario: Find typing does not capture per keystroke
- **WHEN** the user types `api` in Find mode with each character arriving within 35 ms of the previous one
- **THEN** no preview capture runs between the keystrokes, and one capture runs for the selected match after typing pauses

#### Scenario: First frame before initial capture
- **WHEN** the picker opens and the backend takes 200 ms to capture the initial pane preview
- **THEN** the three columns are drawn before that capture starts, with the preview shown as pending, and the preview fills in when the capture completes

#### Scenario: Selection actions are unaffected
- **WHEN** the user presses `j` twice and then `<Enter>` before the debounced preview capture has run
- **THEN** the picker exits with the pane two rows down as the picked target, and no preview capture runs

#### Scenario: Refresh deferred while typing
- **WHEN** a periodic refresh becomes due while Find key events are still queued
- **THEN** the queued keys are applied first, and the refresh runs only after input is idle
