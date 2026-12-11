# Spec Delta

## ADDED Requirements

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
