use super::*;
use crate::{
    config::{Config, keymap::Keymap, preset, settings::PreviewPosition},
    mux::{Current, Pane, Tree, Window},
    picker::{
        PickerOptions,
        action::{Action, Case},
        finder::Finder,
        test_fixtures::{preset_keymap, rex_shaped, settle_preview},
    },
    tmux::{FakeTmux, sample_tree},
};
use ratatui::{
    Terminal,
    backend::TestBackend,
    style::{Color, Modifier},
};

fn fixture() -> (State, FakeTmux, Theme, PickerConfig, Keymap) {
    let mut tree = sample_tree(&["work", "dotfiles"]);
    tree.sessions[0].windows = vec![
        Window {
            id: "@5".into(),
            index: 1,
            name: "editor".into(),
            active: true,
            panes: vec![
                Pane {
                    id: "%12".into(),
                    index: 0,
                    active: true,
                    command: "nvim".into(),
                    ..Pane::default()
                },
                Pane {
                    id: "%13".into(),
                    index: 2,
                    command: "zsh".into(),
                    ..Pane::default()
                },
            ],
            ..Window::default()
        },
        Window {
            id: "@6".into(),
            index: 2,
            name: "server logs".into(),
            ..Window::default()
        },
    ];
    let fake = FakeTmux::new(tree)
        .with_current(Current {
            session_id: "$0".into(),
            window_id: "@5".into(),
            pane_id: "%12".into(),
        })
        .with_capture(
            "%12",
            "\x1b[31mred output\x1b[0m\n\x1b[1;32mready\x1b[0m\n$ cargo test\nall tests passed\n",
        );
    let mut state = State::load(
        PickerOptions {
            header: "[Pick session]".into(),
            ..PickerOptions::default()
        },
        &fake,
        None,
    )
    .unwrap();
    settle_preview(&mut state, &fake);
    let theme = Theme::from_toml(&preset::theme(), None).unwrap();
    let config = Config::from_toml(&preset::config(), None).unwrap().picker;
    let keymap = preset_keymap();
    (state, fake, theme, config, keymap)
}

fn draw(
    state: &mut State,
    fake: &FakeTmux,
    theme: &Theme,
    config: &PickerConfig,
) -> Terminal<TestBackend> {
    draw_width(state, fake, theme, config, 80)
}

fn draw_width(
    state: &mut State,
    fake: &FakeTmux,
    theme: &Theme,
    config: &PickerConfig,
    width: u16,
) -> Terminal<TestBackend> {
    let mut terminal = Terminal::new(TestBackend::new(width, 24)).unwrap();
    terminal
        .draw(|frame| {
            let hints = heights(frame.area(), config);
            state.list_height = hints.list;
            state.preview_height = hints.preview;
            render(frame, state, fake, theme, config);
        })
        .unwrap();
    terminal
}

fn press(state: &mut State, fake: &FakeTmux, keymap: &Keymap, key: &str) {
    state.handle_key(key.parse().unwrap(), keymap, fake);
    settle_preview(state, fake);
}

fn add_row_indicators(state: &mut State) {
    state.stash_counts.insert("@5".into(), 2);
    let panes = &mut state.tree.sessions[0].windows[0].panes;
    panes[1].index = 1;
    panes[1].mode = "copy-mode".into();
}

#[test]
fn rex_rows_have_no_copy_mode_or_stash_indicators() {
    let (_, _, theme, config, _) = fixture();
    let fake = rex_shaped();
    let mut state = State::load(
        PickerOptions {
            header: "[Pick]".into(),
            ..PickerOptions::default()
        },
        &fake,
        None,
    )
    .unwrap();
    settle_preview(&mut state, &fake);
    let terminal = draw(&mut state, &fake, &theme, &config);
    let screen = terminal.backend().to_string();
    for label in ["home", "1: config", "2: pi", "1: nvim", "2: zsh"] {
        assert!(screen.contains(label), "missing {label}");
    }
    assert!(!screen.contains(&theme.icons.copy_mode.text));
    assert!(!screen.contains(theme.icons.stashed.text.split_whitespace().next().unwrap()));
    insta::assert_snapshot!(terminal.backend());
}

#[test]
fn row_indicators_inline_and_hover_colours() {
    let (mut state, fake, mut theme, config, _) = fixture();
    add_row_indicators(&mut state);
    let terminal = draw(&mut state, &fake, &theme, &config);
    insta::assert_snapshot!("row_indicators", terminal.backend());
    assert!(terminal.backend().to_string().contains("1: editor  󰦤 2"));
    assert!(terminal.backend().to_string().contains("1: zsh  󱣱"));
    let areas = layout::areas(Rect::new(0, 0, 80, 24), &config);
    let buffer = terminal.backend().buffer();
    let stash = &buffer[(areas.columns[1].x + 18, areas.columns[1].y + 1)];
    assert_eq!(stash.symbol(), "󰦤");
    assert_eq!(stash.fg, Color::LightCyan);
    assert_eq!(
        stash.bg,
        buffer[(areas.columns[1].x + 10, areas.columns[1].y + 1)].bg
    );
    assert!(stash.modifier.contains(Modifier::UNDERLINED));
    let mode_pos = (areas.columns[2].x + 15, areas.columns[2].y + 2);
    assert_eq!(buffer[mode_pos].symbol(), "󱣱");
    assert_eq!(buffer[mode_pos].fg, Color::LightYellow);

    state.focus = Level::Pane;
    state.pane = Some("%13".into());
    for (reversed, bg) in [(true, None), (false, Some(Color::Blue))] {
        theme.indicator.current.reversed = Some(reversed);
        theme.indicator.current.bg = bg;
        let terminal = draw(&mut state, &fake, &theme, &config);
        let buffer = terminal.backend().buffer();
        let mode = &buffer[mode_pos];
        let name = &buffer[(areas.columns[2].x + 10, mode_pos.1)];
        assert_eq!(
            (mode.fg, mode.bg, mode.modifier),
            (name.fg, name.bg, name.modifier)
        );
    }
}

#[test]
fn row_indicator_before_find_badge() {
    let (mut state, fake, theme, config, _) = fixture();
    add_row_indicators(&mut state);
    state.focus = Level::Window;
    state.finder = Some(Finder::new("editor".into(), Case::Sensitive).unwrap());
    let terminal = draw_width(&mut state, &fake, &theme, &config, 110);
    insta::assert_snapshot!(terminal.backend());
    assert!(
        terminal
            .backend()
            .to_string()
            .contains("1: editor  󰦤 2 [1/1]")
    );
}

#[test]
fn row_indicator_survives_clipping_before_cap() {
    let (mut state, fake, mut theme, config, _) = fixture();
    add_row_indicators(&mut state);
    state.focus = Level::Window;
    state.tree.sessions[0].windows[0].name = "界".repeat(40);
    theme.indicator.padding.open = "<".into();
    theme.indicator.padding.close = ">".into();
    let terminal = draw(&mut state, &fake, &theme, &config);
    insta::assert_snapshot!(terminal.backend());
    let area = Block::bordered().inner(layout::areas(Rect::new(0, 0, 80, 24), &config).columns[1]);
    let buffer = terminal.backend().buffer();
    assert_eq!(buffer[(area.right() - 1, area.y)].symbol(), ">");
    for (offset, symbol) in "  󰦤 2".chars().enumerate() {
        assert_eq!(
            buffer[(area.right() - 6 + offset as u16, area.y)].symbol(),
            symbol.to_string()
        );
    }
}

#[test]
fn hidden_row_indicators_leave_no_gap_and_modes_are_filtered() {
    let (mut state, fake, mut theme, config, _) = fixture();
    add_row_indicators(&mut state);
    theme.icons.stashed.text.clear();
    theme.icons.copy_mode.text.clear();
    state.focus = Level::Pane;
    state.pane = Some("%13".into());
    state.finder = Some(Finder::new("zsh".into(), Case::Sensitive).unwrap());
    let terminal = draw(&mut state, &fake, &theme, &config);
    insta::assert_snapshot!("hidden_row_indicators", terminal.backend());
    assert!(terminal.backend().to_string().contains("1: zsh [1/1]"));
    theme.icons.copy_mode.text = "M".into();
    for (mode, expected) in [
        ("view-mode", "1: zsh  M [1/1]"),
        ("clock-mode", "1: zsh [1/1]"),
        ("", "1: zsh [1/1]"),
    ] {
        state.tree.sessions[0].windows[0].panes[1].mode = mode.into();
        assert!(
            draw(&mut state, &fake, &theme, &config)
                .backend()
                .to_string()
                .contains(expected)
        );
    }
}

#[test]
fn cut_marker_independent_of_hover_and_current() {
    for (name, pane, cut_id, current) in [
        ("cut_unhovered", "%12", "%13", false),
        ("cut_hovered", "%13", "%13", false),
        ("cut_hovered_current", "%12", "%12", true),
    ] {
        let (mut state, fake, theme, config, _) = fixture();
        state.focus = Level::Pane;
        state.pane = Some(pane.into());
        state.cut = Some(cut_id.into());
        let terminal = draw(&mut state, &fake, &theme, &config);
        insta::assert_snapshot!(name, terminal.backend());
        let area = layout::areas(Rect::new(0, 0, 80, 24), &config).columns[2];
        let y = area.y + if cut_id == "%12" { 1 } else { 2 };
        let buffer = terminal.backend().buffer();
        let marker = &buffer[(area.x, y)];
        assert_eq!(marker.symbol(), "│");
        assert_eq!(marker.fg, Color::LightRed);
        assert_eq!(marker.bg, Color::LightRed);
        assert_eq!(
            buffer[(area.x + 3, y)].symbol(),
            if current { "*" } else { " " }
        );
        if pane == cut_id {
            assert!(
                buffer[(area.x + 7, y)]
                    .modifier
                    .contains(Modifier::REVERSED)
            );
        }
    }
}

#[test]
fn cut_badge_right_aligned_and_custom_marker_style() {
    let (mut state, fake, mut theme, config, _) = fixture();
    state.cut = Some("%13".into());
    theme.marker.symbol = "!".into();
    theme.marker.cut.fg = Some(Color::Yellow);
    theme.marker.cut.bg = Some(Color::Yellow);
    let terminal = draw(&mut state, &fake, &theme, &config);
    insta::assert_snapshot!(terminal.backend());
    let areas = layout::areas(Rect::new(0, 0, 80, 24), &config);
    let buffer = terminal.backend().buffer();
    let badge = " cut work:1.2 ";
    let x = areas.header.right() - badge.len() as u16;
    for (offset, symbol) in badge.chars().enumerate() {
        let cell = &buffer[(x + offset as u16, areas.header.y)];
        assert_eq!(cell.symbol(), symbol.to_string());
        assert_eq!(cell.fg, Color::White);
        assert_eq!(cell.bg, Color::Red);
    }
    let marker = &buffer[(areas.columns[2].x, areas.columns[2].y + 2)];
    assert_eq!(marker.symbol(), "!");
    assert_eq!(marker.fg, Color::Yellow);
    assert_eq!(marker.bg, Color::Yellow);
}

#[test]
fn cut_badge_uses_live_target() {
    let (mut state, fake, theme, config, _) = fixture();
    state.cut = Some("%13".into());
    state.tree.sessions[0].name = "renamed".into();
    state.tree.sessions[0].windows[0].index = 8;
    state.tree.sessions[0].windows[0].panes[1].index = 9;
    let terminal = draw(&mut state, &fake, &theme, &config);
    assert!(terminal.backend().to_string().contains("cut renamed:8.9"));
}

#[test]
fn find_highlight_and_badge_follow_focus() {
    let (mut state, fake, theme, config, _) = fixture();
    state.tree = sample_tree(&["logs", "api", "blog"]);
    state.session = Some(state.tree.sessions[2].id.clone());
    state.tree.sessions[2].windows[0].name = "logs".into();
    state.tree.sessions[2].windows[0].panes[0].command = "logs".into();
    state.window = Some(state.tree.sessions[2].windows[0].id.clone());
    state.pane = Some(state.tree.sessions[2].windows[0].panes[0].id.clone());
    state.finder = Some(Finder::new("log".into(), Case::Sensitive).unwrap());
    let terminal = draw(&mut state, &fake, &theme, &config);
    insta::assert_snapshot!(terminal.backend());
    let areas = layout::areas(Rect::new(0, 0, 80, 24), &config);
    let buffer = terminal.backend().buffer();
    for (x, y, hovered) in [(7, 2, false), (8, 4, true)] {
        for offset in 0..3 {
            let cell = &buffer[(x + offset, y)];
            assert_eq!(cell.fg, Color::Yellow);
            let mut expected = Modifier::BOLD | Modifier::ITALIC | Modifier::UNDERLINED;
            if hovered {
                expected |= Modifier::REVERSED;
            }
            assert_eq!(cell.modifier, expected);
        }
    }
    assert_eq!(buffer[(7, 4)].fg, theme.picker.session.fg.unwrap());
    for (offset, symbol) in " [2/2]".chars().enumerate() {
        let cell = &buffer[(11 + offset as u16, 4)];
        assert_eq!(cell.symbol(), symbol.to_string());
        assert_eq!(cell.fg, Color::Magenta);
        assert_eq!(cell.bg, Color::Reset);
        assert!(cell.modifier.contains(Modifier::BOLD | Modifier::ITALIC));
    }
    for area in &areas.columns[1..] {
        for y in area.y + 1..area.bottom() - 1 {
            for x in area.x + 1..area.right() - 1 {
                assert!(!buffer[(x, y)].modifier.contains(Modifier::BOLD));
                assert_ne!(buffer[(x, y)].fg, Color::Yellow);
            }
        }
    }
}

#[test]
fn find_highlights_only_first_name_match_after_index() {
    let (mut state, fake, theme, config, _) = fixture();
    state.focus = Level::Window;
    state.tree.sessions[0].windows[0].name = "élog log".into();
    state.finder = Some(Finder::new("log|1".into(), Case::Sensitive).unwrap());
    let terminal = draw(&mut state, &fake, &theme, &config);
    let area = layout::areas(Rect::new(0, 0, 80, 24), &config).columns[1];
    let buffer = terminal.backend().buffer();
    let start = area.x + 7;
    assert_eq!(buffer[(start, area.y + 1)].symbol(), "1");
    assert_ne!(buffer[(start, area.y + 1)].fg, Color::Yellow);
    assert_eq!(buffer[(start + 3, area.y + 1)].symbol(), "é");
    for offset in 4..7 {
        assert_eq!(buffer[(start + offset, area.y + 1)].fg, Color::Yellow);
    }
    assert_ne!(buffer[(start + 8, area.y + 1)].fg, Color::Yellow);
}

#[test]
fn find_badge_and_caps_survive_long_wide_names() {
    let (mut state, fake, mut theme, config, _) = fixture();
    theme.indicator.padding.open = "<".into();
    theme.indicator.padding.close = ">".into();
    state.tree.sessions[0].name = format!("log{}", "界".repeat(40));
    state.finder = Some(Finder::new("log".into(), Case::Sensitive).unwrap());
    let terminal = draw(&mut state, &fake, &theme, &config);
    insta::assert_snapshot!(terminal.backend());
    let area = Block::bordered().inner(layout::areas(Rect::new(0, 0, 80, 24), &config).columns[0]);
    let buffer = terminal.backend().buffer();
    assert_eq!(buffer[(area.x, area.y)].symbol(), "<");
    assert_eq!(buffer[(area.right() - 1, area.y)].symbol(), ">");
    assert_eq!(buffer[(area.right(), area.y)].symbol(), "│");
    for (offset, symbol) in " [1/1]".chars().enumerate() {
        let cell = &buffer[(area.right() - 7 + offset as u16, area.y)];
        assert_eq!(cell.symbol(), symbol.to_string());
        assert_eq!(cell.fg, Color::Magenta);
    }
}

#[test]
fn bottom_50_layout_and_current_columns() {
    let (mut state, fake, theme, config, _) = fixture();
    let terminal = draw(&mut state, &fake, &theme, &config);
    insta::assert_snapshot!(terminal.backend());
    let areas = layout::areas(Rect::new(0, 0, 80, 24), &config);
    let buffer = terminal.backend().buffer();
    for area in areas.columns {
        let icon = &buffer[(area.x + 5, area.y + 1)];
        let name = &buffer[(area.x + 7, area.y + 1)];
        let marker = &buffer[(area.x + 3, area.y + 1)];
        if area == areas.columns[0] {
            // Reversed (filled) row: icon and marker share the row's style.
            assert_eq!(
                (icon.bg, icon.fg, icon.modifier),
                (name.bg, name.fg, name.modifier)
            );
            assert_eq!(
                (marker.bg, marker.fg, marker.modifier),
                (name.bg, name.fg, name.modifier)
            );
            assert!(name.modifier.contains(Modifier::REVERSED));
        } else {
            // Underline row: underline everywhere, but icon/marker keep their colours.
            for cell in [icon, name, marker] {
                assert!(cell.modifier.contains(Modifier::UNDERLINED));
                // One underline colour: the entry text colour.
                assert_eq!(cell.underline_color, name.fg);
            }
            let icon_theme = if area == areas.columns[1] {
                &theme.icons.window
            } else {
                &theme.icons.pane
            };
            assert_eq!(icon.fg, icon_theme.fg.unwrap_or(Color::Reset));
            if marker.symbol() == "*" {
                assert_eq!(marker.fg, Color::Magenta);
            }
        }
    }
}

#[test]
fn top_75_layout_with_switch_header() {
    let (mut state, fake, theme, mut config, _) = fixture();
    config.preview_position = PreviewPosition::Top;
    config.preview_ratio = 75;
    state.options.header = "[Switch]".into();
    let terminal = draw(&mut state, &fake, &theme, &config);
    insta::assert_snapshot!(terminal.backend());
}

#[test]
fn pending_preview_placeholder() {
    let (mut state, fake, theme, config, _) = fixture();
    state = State::load(state.options.clone(), &fake, None).unwrap();
    let terminal = draw(&mut state, &fake, &theme, &config);
    insta::assert_snapshot!(terminal.backend());
    let area = Block::bordered().inner(layout::areas(Rect::new(0, 0, 80, 24), &config).preview);
    let y = area.y + area.height.saturating_sub(1) / 2;
    let x = area.x + (area.width - 3).div_ceil(2);
    assert_eq!(terminal.backend().buffer()[(x, y)].symbol(), ".");
    assert!(
        terminal.backend().buffer()[(x, y)]
            .modifier
            .contains(Modifier::DIM)
    );
}

#[test]
fn permanent_preview_placeholders_are_not_dimmed_even_with_pending_deadline() {
    for empty in [false, true] {
        let (mut state, fake, theme, config, _) = fixture();
        if empty {
            state.tree = Tree::default();
        } else {
            state.suppressed_pane = state.preview.pane_id.clone();
        }
        state.preview_due = Some(std::time::Instant::now());
        let terminal = draw(&mut state, &fake, &theme, &config);
        let area = Block::bordered().inner(layout::areas(Rect::new(0, 0, 80, 24), &config).preview);
        let y = area.y + area.height.saturating_sub(1) / 2;
        let mut found_text = false;
        for x in area.x..area.right() {
            let cell = &terminal.backend().buffer()[(x, y)];
            if cell.symbol() != " " {
                found_text = true;
                assert!(!cell.modifier.contains(Modifier::DIM));
            }
        }
        assert!(found_text);
    }
}

#[test]
fn coloured_preview_preserves_ansi_styles() {
    let (mut state, fake, theme, config, _) = fixture();
    let terminal = draw(&mut state, &fake, &theme, &config);
    insta::assert_snapshot!(terminal.backend());
    let area = layout::areas(Rect::new(0, 0, 80, 24), &config).preview;
    let red = &terminal.backend().buffer()[(area.x + 1, area.y + 1)];
    assert_eq!(red.symbol(), "r");
    assert_eq!(red.fg, Color::Red);
    let green = &terminal.backend().buffer()[(area.x + 1, area.y + 2)];
    assert_eq!(green.fg, Color::Green);
    assert!(green.modifier.contains(Modifier::BOLD));
}

#[test]
fn own_pane_placeholder() {
    let (mut state, fake, theme, config, _) = fixture();
    state.suppressed_pane = Some("%12".into());
    state.refresh(&fake).unwrap();
    let terminal = draw(&mut state, &fake, &theme, &config);
    insta::assert_snapshot!(terminal.backend());
}

#[test]
fn empty_tree_placeholder() {
    let (mut state, _, theme, config, _) = fixture();
    let fake = FakeTmux::new(Tree::default());
    state.refresh(&fake).unwrap();
    let terminal = draw(&mut state, &fake, &theme, &config);
    insta::assert_snapshot!(terminal.backend());
}

#[test]
fn which_popup_shows_remaining_keys() {
    let (mut state, fake, theme, config, keymap) = fixture();
    press(&mut state, &fake, &keymap, "g");
    let terminal = draw(&mut state, &fake, &theme, &config);
    insta::assert_snapshot!(terminal.backend());
}

#[test]
fn input_popup_with_cursor() {
    let (mut state, fake, theme, config, keymap) = fixture();
    for key in ["a", "n", "o", "t", "e", "s"] {
        press(&mut state, &fake, &keymap, key);
    }
    let terminal = draw(&mut state, &fake, &theme, &config);
    insta::assert_snapshot!(terminal.backend());
    let buffer = terminal.backend().buffer();
    let cursor = &buffer[(16, 11)];
    assert_eq!(cursor.symbol(), " ");
    assert!(cursor.modifier.contains(Modifier::REVERSED));
    assert_eq!(cursor.fg, Color::Reset);
    assert_eq!(buffer[(11, 11)].fg, Color::White);
}

#[test]
fn input_cursor_uses_selected_style() {
    let (mut state, fake, _, config, keymap) = fixture();
    let theme = Theme::from_toml(
        &preset::theme(),
        Some("[input]\nselected = { bg = 'blue', reversed = false }"),
    )
    .unwrap();
    for key in ["a", "n", "o", "t", "e", "s"] {
        press(&mut state, &fake, &keymap, key);
    }
    let terminal = draw(&mut state, &fake, &theme, &config);
    let cursor = &terminal.backend().buffer()[(16, 11)];
    assert_eq!(cursor.symbol(), " ");
    assert_eq!(cursor.bg, Color::Blue);
    assert!(!cursor.modifier.contains(Modifier::REVERSED));
}

#[test]
fn confirm_popup() {
    let (mut state, fake, theme, config, keymap) = fixture();
    for key in ["j", "d", "d"] {
        press(&mut state, &fake, &keymap, key);
    }
    let terminal = draw(&mut state, &fake, &theme, &config);
    insta::assert_snapshot!(terminal.backend());
}

#[test]
fn help_popup_scrolls_to_cursor() {
    let (mut state, fake, theme, config, keymap) = fixture();
    press(&mut state, &fake, &keymap, "?");
    for _ in 0..22 {
        press(&mut state, &fake, &keymap, "j");
    }
    let terminal = draw(&mut state, &fake, &theme, &config);
    insta::assert_snapshot!(terminal.backend());
}

#[test]
fn error_message_uses_notify_style() {
    let (mut state, fake, theme, config, _) = fixture();
    state.message = Some("duplicate session: work".into());
    let terminal = draw(&mut state, &fake, &theme, &config);
    insta::assert_snapshot!(terminal.backend());
    assert_eq!(
        terminal.backend().buffer()[(0, 23)].fg,
        theme.notify.error.fg.unwrap()
    );
}

#[test]
fn heights_match_render_regions_for_both_positions() {
    let (mut state, fake, theme, mut config, _) = fixture();
    for (position, ratio) in [(PreviewPosition::Bottom, 50), (PreviewPosition::Top, 75)] {
        config.preview_position = position;
        config.preview_ratio = ratio;
        let terminal = draw(&mut state, &fake, &theme, &config);
        let area = Rect::new(0, 0, 80, 24);
        let regions = layout::areas(area, &config);
        let hints = heights(area, &config);
        assert_eq!(
            hints.list,
            Block::bordered().inner(regions.columns[0]).height
        );
        assert_eq!(
            hints.preview,
            Block::bordered().inner(regions.preview).height
        );
        assert_eq!(state.list_height, hints.list);
        assert_eq!(state.preview_height, hints.preview);
        // Inspect actual rendered borders, not just two copies of layout arithmetic.
        assert_eq!(
            terminal.backend().buffer()[(regions.columns[0].x, regions.columns[0].y)].symbol(),
            "┌"
        );
        assert_eq!(
            terminal.backend().buffer()[(regions.preview.x, regions.preview.y)].symbol(),
            "╭"
        );
    }
}

#[test]
fn long_columns_scroll_selected_row_into_view() {
    let (mut state, _, theme, config, _) = fixture();
    let names: Vec<String> = (0..30).map(|i| format!("session-{i:02}")).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let fake = FakeTmux::new(sample_tree(&refs));
    state.refresh(&fake).unwrap();
    state.apply(&Action::Arrow(crate::picker::action::Step::Bot), &fake);
    settle_preview(&mut state, &fake);
    let terminal = draw(&mut state, &fake, &theme, &config);
    insta::assert_snapshot!(terminal.backend());
}

#[test]
fn preview_scroll_uses_line_offset() {
    let (mut state, fake, theme, config, _) = fixture();
    state.preview.scroll = 2;
    let terminal = draw(&mut state, &fake, &theme, &config);
    let area = layout::areas(Rect::new(0, 0, 80, 24), &config).preview;
    assert_eq!(
        terminal.backend().buffer()[(area.x + 1, area.y + 1)].symbol(),
        "$"
    );
}

#[test]
fn tiny_terminals_do_not_panic() {
    let (mut state, fake, theme, config, keymap) = fixture();
    add_row_indicators(&mut state);
    state.focus = Level::Window;
    state.finder = Some(Finder::new("editor".into(), Case::Sensitive).unwrap());
    state.cut = Some("%13".into());
    for input_popup in [false, true] {
        if input_popup {
            press(&mut state, &fake, &keymap, "a");
        }
        for width in 0..40 {
            for height in 0..5 {
                let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
                terminal
                    .draw(|frame| render(frame, &state, &fake, &theme, &config))
                    .unwrap();
            }
        }
    }
    assert_eq!(
        heights(Rect::new(0, 0, 1, 1), &config),
        Heights {
            list: 0,
            preview: 0
        }
    );
}

#[test]
fn hovered_caps_use_highlight_colour_at_inner_edges() {
    let (mut state, fake, mut theme, config, _) = fixture();
    for (reversed, fg, bg, expected) in [
        (true, Some(Color::Cyan), Some(Color::Blue), Color::Cyan),
        (true, None, None, Color::Reset),
        (false, None, Some(Color::Blue), Color::Blue),
    ] {
        theme.picker.session.fg = None;
        theme.indicator.current.reversed = Some(reversed);
        theme.indicator.current.fg = fg;
        theme.indicator.current.bg = bg;
        let terminal = draw(&mut state, &fake, &theme, &config);
        let area =
            Block::bordered().inner(layout::areas(Rect::new(0, 0, 80, 24), &config).columns[0]);
        let buffer = terminal.backend().buffer();
        for (x, symbol) in [(area.x, "\u{e0b6}"), (area.right() - 1, "\u{e0b4}")] {
            let cap = &buffer[(x, area.y)];
            assert_eq!(cap.symbol(), symbol);
            assert_eq!(cap.fg, expected);
            assert_eq!(cap.bg, Color::Reset);
            assert!(cap.modifier.is_empty());
        }
        assert_eq!(buffer[(area.x, area.y + 1)].symbol(), " ");
        assert_eq!(buffer[(area.right() - 1, area.y + 1)].symbol(), " ");
    }
}

#[test]
fn custom_caps_and_long_names_keep_right_edge() {
    let (mut state, fake, _, config, _) = fixture();
    let theme = Theme::from_toml(
        &preset::theme(),
        Some("[indicator]\npadding = { open = '<', close = '>' }"),
    )
    .unwrap();
    state.tree.sessions[0].name = "a very long session name that must be clipped".into();
    let terminal = draw(&mut state, &fake, &theme, &config);
    insta::assert_snapshot!(terminal.backend());
    let area = Block::bordered().inner(layout::areas(Rect::new(0, 0, 80, 24), &config).columns[0]);
    assert_eq!(terminal.backend().buffer()[(area.x, area.y)].symbol(), "<");
    assert_eq!(
        terminal.backend().buffer()[(area.right() - 1, area.y)].symbol(),
        ">"
    );
}

#[test]
fn wide_caps_reserve_display_width_and_plain_highlight_uses_spaces() {
    let (mut state, fake, mut theme, config, _) = fixture();
    theme.indicator.padding.open = "界".into();
    theme.indicator.padding.close = "界>".into();
    state.tree.sessions[0].name = "界".repeat(40);
    let terminal = draw(&mut state, &fake, &theme, &config);
    let area = Block::bordered().inner(layout::areas(Rect::new(0, 0, 80, 24), &config).columns[0]);
    assert_eq!(terminal.backend().buffer()[(area.x, area.y)].symbol(), "界");
    assert_eq!(
        terminal.backend().buffer()[(area.right() - 3, area.y)].symbol(),
        "界"
    );
    assert_eq!(
        terminal.backend().buffer()[(area.right() - 1, area.y)].symbol(),
        ">"
    );
    theme.indicator.current.reversed = Some(false);
    theme.indicator.current.bg = None;
    let terminal = draw(&mut state, &fake, &theme, &config);
    assert_eq!(terminal.backend().buffer()[(area.x, area.y)].symbol(), " ");
    assert_eq!(
        terminal.backend().buffer()[(area.right() - 1, area.y)].symbol(),
        " "
    );
}

#[test]
fn current_marker_moves_after_refresh() {
    let (mut state, fake, theme, config, _) = fixture();
    let terminal = draw(&mut state, &fake, &theme, &config);
    let area = layout::areas(Rect::new(0, 0, 80, 24), &config).columns[0];
    let current = (area.x + 3, area.y + 1);
    let next = (area.x + 3, area.y + 2);
    assert_eq!(terminal.backend().buffer()[current].symbol(), "*");
    assert_eq!(terminal.backend().buffer()[next].symbol(), " ");
    let fake = fake.with_current(Current {
        session_id: "$1".into(),
        window_id: "@1".into(),
        pane_id: "%1".into(),
    });
    assert!(state.refresh(&fake).unwrap());
    let terminal = draw(&mut state, &fake, &theme, &config);
    assert_eq!(terminal.backend().buffer()[current].symbol(), " ");
    assert_eq!(terminal.backend().buffer()[next].symbol(), "*");
}

#[test]
fn unhovered_current_marker_is_magenta_but_name_keeps_base_colour() {
    let (mut state, fake, theme, config, keymap) = fixture();
    press(&mut state, &fake, &keymap, "j");
    let terminal = draw(&mut state, &fake, &theme, &config);
    insta::assert_snapshot!(
        "unhovered_current_marker_is_magenta_but_name_is_unstyled",
        terminal.backend()
    );
    let buffer = terminal.backend().buffer();
    let marker = &buffer[(3, 2)];
    assert_eq!(marker.symbol(), "*");
    assert_eq!(marker.fg, Color::Magenta);
    let name = &buffer[(7, 2)];
    assert_eq!(name.symbol(), "w");
    assert_eq!(name.fg, theme.picker.session.fg.unwrap());
    assert_eq!(name.bg, Color::Reset);
    assert!(name.modifier.is_empty());
    assert_eq!(buffer[(5, 2)].fg, theme.icons.session.fg.unwrap());
    assert_eq!(buffer[(3, 3)].symbol(), " ");
    assert_eq!(buffer[(7, 3)].symbol(), "d");
}

#[test]
fn column_roles_follow_focus_and_cover_full_row_width() {
    let (mut state, fake, theme, config, _) = fixture();
    for (focus_index, focus) in [Level::Session, Level::Window, Level::Pane]
        .into_iter()
        .enumerate()
    {
        state.focus = focus;
        let terminal = draw(&mut state, &fake, &theme, &config);
        let areas = layout::areas(Rect::new(0, 0, 80, 24), &config);
        let buffer = terminal.backend().buffer();
        for (index, area) in areas.columns.into_iter().enumerate() {
            let inner = Block::bordered().inner(area);
            let reversed = index <= focus_index;
            let expected = if reversed {
                Modifier::REVERSED
            } else {
                Modifier::UNDERLINED
            };
            let name = &buffer[(inner.x + 6, inner.y)];
            assert_eq!(name.modifier, expected);
            for x in inner.x..inner.right() {
                let cell = &buffer[(x, inner.y)];
                let edge = x == inner.x || x == inner.right() - 1;
                if reversed && edge {
                    assert_eq!(
                        cell.symbol(),
                        if x == inner.x { "\u{e0b6}" } else { "\u{e0b4}" }
                    );
                    assert_eq!(cell.fg, name.fg);
                    assert_eq!(cell.bg, Color::Reset);
                    assert!(cell.modifier.is_empty());
                } else if reversed {
                    assert_eq!(
                        (cell.fg, cell.bg, cell.modifier),
                        (name.fg, name.bg, name.modifier)
                    );
                } else {
                    // Underline rows: same bg/modifiers across the width; icon and
                    // marker cells may keep their own fg.
                    assert_eq!((cell.bg, cell.modifier), (name.bg, name.modifier));
                    if edge {
                        assert_eq!(cell.symbol(), " ");
                    }
                }
            }
        }
    }
}

#[test]
fn parent_current_and_preview_are_distinct_style_overlays() {
    let (mut state, fake, mut theme, config, _) = fixture();
    theme.indicator.parent.bold = Some(true);
    theme.indicator.current.italic = Some(true);
    theme.indicator.preview.dim = Some(true);
    state.focus = Level::Window;
    let terminal = draw(&mut state, &fake, &theme, &config);
    insta::assert_snapshot!(terminal.backend());
    let areas = layout::areas(Rect::new(0, 0, 80, 24), &config);
    for (area, expected) in areas.columns.into_iter().zip([
        Modifier::REVERSED | Modifier::BOLD,
        Modifier::REVERSED | Modifier::ITALIC,
        Modifier::UNDERLINED | Modifier::DIM,
    ]) {
        assert_eq!(
            terminal.backend().buffer()[(area.x + 7, area.y + 1)].modifier,
            expected
        );
    }
}

#[test]
fn unhovered_names_use_level_text_colours() {
    let (mut state, fake, theme, config, _) = fixture();
    let terminal = draw(&mut state, &fake, &theme, &config);
    let areas = layout::areas(Rect::new(0, 0, 80, 24), &config);
    for (area, expected, icon_fg) in [
        (
            areas.columns[0],
            theme.icons.session.fg.unwrap(),
            theme.icons.session.fg.unwrap(),
        ),
        (
            areas.columns[1],
            theme.icons.window.fg.unwrap(),
            theme.icons.window.fg.unwrap(),
        ),
        (areas.columns[2], Color::White, theme.icons.pane.fg.unwrap()),
    ] {
        let buffer = terminal.backend().buffer();
        let name = &buffer[(area.x + 7, area.y + 2)];
        assert_eq!(name.fg, expected);
        assert!(name.modifier.is_empty());
        assert_eq!(buffer[(area.x + 5, area.y + 2)].fg, icon_fg);
    }
}
