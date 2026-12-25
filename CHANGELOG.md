# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.5.2](https://github.com/0xKahi/pane-mux/compare/v0.5.1...v0.5.2) - 2026-12-25

### Added

- *(rex)* confirm quit and distinguish entered groups in the agent dashboard ([#28](https://github.com/0xKahi/pane-mux/pull/28))

## [0.5.1](https://github.com/0xKahi/pane-mux/compare/v0.5.0...v0.5.1) - 2026-12-24

### Fixed

- *(rex)* switch the main window when jumping from the Quick Terminal ([#26](https://github.com/0xKahi/pane-mux/pull/26))

## [0.5.0](https://github.com/0xKahi/pane-mux/compare/v0.4.6...v0.5.0) - 2026-12-19

### Added

- *(rex)* [**breaking**] add a live agent dashboard and provider usage view

## [0.4.6](https://github.com/0xKahi/pane-mux/compare/v0.4.5...v0.4.6) - 2026-12-11

### Other

- *(picker)* debounce preview capture and drain input before redraw ([#22](https://github.com/0xKahi/pane-mux/pull/22))

## [0.4.5](https://github.com/0xKahi/pane-mux/compare/v0.4.4...v0.4.5) - 2026-12-11

### Added

- *(rex)* move panes between sessions on servers with session.transfer_window ([#20](https://github.com/0xKahi/pane-mux/pull/20))

## [0.4.4](https://github.com/0xKahi/pane-mux/compare/v0.4.3...v0.4.4) - 2026-12-10

### Other

- improve performance, robustness and code quality ([#18](https://github.com/0xKahi/pane-mux/pull/18))

## [0.4.3](https://github.com/0xKahi/pane-mux/compare/v0.4.2...v0.4.3) - 2026-11-26

### Fixed

- *(rex)* switch the app that opened the picker when several are connected ([#16](https://github.com/0xKahi/pane-mux/pull/16))

## [0.4.2](https://github.com/0xKahi/pane-mux/compare/v0.4.1...v0.4.2) - 2026-11-25

### Fixed

- *(rex)* preview only the block's visible screen ([#14](https://github.com/0xKahi/pane-mux/pull/14))

## [0.4.1](https://github.com/0xKahi/pane-mux/compare/v0.4.0...v0.4.1) - 2026-11-24

### Fixed

- *(rex)* hide the picker's own floating block from the panes column ([#12](https://github.com/0xKahi/pane-mux/pull/12))

## [0.4.0](https://github.com/0xKahi/pane-mux/compare/v0.3.1...v0.4.0) - 2026-11-23

### Added

- *(rex)* add a Rex backend for picker, switch-session and move-pane

### Other

- split a backend-neutral mux core out of the tmux module

## [0.3.1](https://github.com/0xKahi/pane-mux/compare/v0.3.0...v0.3.1) - 2026-10-28

### Added

- *(picker)* show stashed-float and copy-mode indicators ([#9](https://github.com/0xKahi/pane-mux/pull/9))

## [0.3.0](https://github.com/0xKahi/pane-mux/compare/v0.2.0...v0.3.0) - 2026-10-26

### Added

- *(float)* [**breaking**] stash and unstash floating panes ([#7](https://github.com/0xKahi/pane-mux/pull/7))

## [0.2.0](https://github.com/0xKahi/pane-mux/compare/v0.1.1...v0.2.0) - 2026-10-24

### Added

- [**breaking**] move panes with cut/paste and move-pane; ignore unknown config keys ([#6](https://github.com/0xKahi/pane-mux/pull/6))
- *(switch-session)* exclude sessions from recency ranking ([#4](https://github.com/0xKahi/pane-mux/pull/4))

## [0.1.1](https://github.com/0xKahi/pane-mux/compare/v0.1.0...v0.1.1) - 2026-10-23

### Added

- *(switch-session)* open cursor on previous session ([#2](https://github.com/0xKahi/pane-mux/pull/2))

## [0.1.0]

### Added

- `pane-mux picker`: a yazi-style three-column picker for tmux sessions, windows
  and panes with a pane preview. It prints exactly one tmux target to stdout and
  supports `--session`, `--window` and `--pane` level flags.
- Find action (`<Space> /`): regex search over the focused column with smart,
  case-sensitive and case-insensitive modes, match highlighting, an `[X/Y]`
  position badge, and `n`/`N` to jump between matches.
- `pane-mux switch-session`: switches the current tmux client to the picked
  session, window or pane. Sessions are ordered current first, then by most
  recent attach.
- Configuration through `config.toml` in `$PANE_MUX_CONFIG_HOME`,
  `$XDG_CONFIG_HOME/pane-mux` or `~/.config/pane-mux`, with preview position and
  ratio settings.
- Configurable key bindings in `keymap.toml` with `keymap`, `prepend_keymap` and
  `append_keymap` layers for the picker, input, confirm and help modes.
- Themes in `theme.toml` covering rows, indicators, icons, preview, status,
  which-key, input, confirm, help and find highlights.

[Unreleased]: https://github.com/0xKahi/pane-mux/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/0xKahi/pane-mux/releases/tag/v0.1.0
