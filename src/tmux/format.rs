//! Tmux snapshots separated by unit separators, plus detailed float parsing.

use std::str::FromStr;

use anyhow::{Context, Result, ensure};

use crate::mux::{Pane, Session, Tree, Window};

/// Parse a number with an operation-specific diagnostic.
fn parse_num<T: FromStr>(value: &str, context: &'static str) -> Result<T>
where
    T::Err: std::error::Error + Send + Sync + 'static,
{
    value.parse().context(context)
}

/// Validate a stable tmux id without changing the caller's diagnostic.
fn ensure_id(value: &str, prefix: char, context: &str) -> Result<()> {
    ensure!(value.starts_with(prefix), "{context}");
    Ok(())
}

/// One row per pane; unit separators preserve spaces and tabs in names/commands.
pub const PANE_FORMAT: &str = "#{session_id}\x1f#{session_name}\x1f#{window_id}\x1f#{window_index}\x1f#{window_name}\x1f#{window_active}\x1f#{pane_id}\x1f#{pane_index}\x1f#{pane_active}\x1f#{pane_current_command}\x1f#{session_last_attached}\x1f#{window_zoomed_flag}\x1f#{pane_floating_flag}\x1f#{pane_mode}\x1f#{@pmux_stash}\x1f#{@pmux_source}";

/// Parse a snapshot, preserving the first-seen session/window/pane order.
pub fn parse_tree(output: &str) -> Result<Tree> {
    let mut tree = Tree::default();
    for (number, line) in output.lines().enumerate() {
        let row =
            parse_row(line).with_context(|| format!("invalid tmux pane row {}", number + 1))?;
        let session_index = tree
            .sessions
            .iter()
            .position(|s| s.id == row.0)
            .unwrap_or_else(|| {
                tree.sessions.push(Session {
                    id: row.0.into(),
                    name: row.1.into(),
                    last_attached: row.4,
                    stash: row.5,
                    windows: Vec::new(),
                });
                tree.sessions.len() - 1
            });
        let session = &mut tree.sessions[session_index];
        let window_index = session
            .windows
            .iter()
            .position(|w| w.id == row.2.id)
            .unwrap_or_else(|| {
                session.windows.push(row.2.clone());
                session.windows.len() - 1
            });
        session.windows[window_index].panes.push(row.3);
    }
    Ok(tree)
}

fn parse_row(line: &str) -> Result<(&str, &str, Window, Pane, u64, bool)> {
    let fields: Vec<&str> = line.split('\x1f').collect();
    ensure!(
        fields.len() == 16,
        "expected 16 unit-separated fields, got {}",
        fields.len()
    );
    for (index, prefix) in [(0, '$'), (2, '@'), (6, '%')] {
        ensure_id(fields[index], prefix, "invalid tmux ids")?;
    }
    let window = Window {
        id: fields[2].into(),
        index: parse_num(fields[3], "invalid window index")?,
        name: fields[4].into(),
        active: parse_active(fields[5])?,
        zoomed: parse_active(fields[11])?,
        stash_source: (!fields[15].is_empty()).then(|| fields[15].into()),
        panes: Vec::new(),
    };
    let pane = Pane {
        id: fields[6].into(),
        index: parse_num(fields[7], "invalid pane index")?,
        active: parse_active(fields[8])?,
        command: fields[9].into(),
        mode: fields[13].into(),
        // Older tmux versions expand the unsupported floating flag to empty.
        floating: if fields[12].is_empty() {
            false
        } else {
            parse_active(fields[12])?
        },
    };
    let last_attached = if fields[10].is_empty() {
        0
    } else {
        parse_num(fields[10], "invalid session last attached")?
    };
    Ok((
        fields[0],
        fields[1],
        window,
        pane,
        last_attached,
        fields[14] == "1",
    ))
}

/// Pane-local metadata used by the stash, including recovery after a failed move.
pub const FLOAT_OPTIONS: &[&str] = &[
    "@pmux_x",
    "@pmux_y",
    "@pmux_w",
    "@pmux_h",
    "@pmux_z",
    "@pmux_win_w",
    "@pmux_win_h",
    "@pmux_active",
];

const FLOAT_OPTIONS_START: usize = 11;
const FLOAT_FLAGS: usize = FLOAT_OPTIONS_START + FLOAT_OPTIONS.len();
const FLOAT_TITLE: usize = FLOAT_FLAGS + 1;
const FLOAT_COLUMNS: usize = FLOAT_TITLE + 1;

/// Build the detailed query; each option is read from the pane, not its window.
pub fn float_format() -> String {
    let mut format = "#{window_width}\t#{window_height}\t#{window_zoomed_flag}\t#{pane_id}\t#{pane_floating_flag}\t#{pane_active}\t#{pane_z}\t#{pane_width}\t#{pane_height}\t#{pane_left}\t#{pane_top}".to_owned();
    for option in FLOAT_OPTIONS {
        format.push_str(&format!("\t#{{{option}}}"));
    }
    // Title must be last: splitn below preserves embedded tabs.
    format.push_str("\t#{pane_flags}\t#{pane_title}");
    format
}

/// Parse a window's detailed pane snapshot (empty flags support older tmux).
pub fn parse_float_window(output: &str) -> Result<super::model::FloatWindow> {
    use super::model::{FloatPane, FloatWindow};
    let mut window = FloatWindow::default();
    for line in output.lines() {
        let f: Vec<_> = line.splitn(FLOAT_COLUMNS, '\t').collect();
        ensure!(f.len() == FLOAT_COLUMNS, "invalid float pane row");
        let number = |i: usize| -> Result<i32> {
            if f[i].is_empty() {
                Ok(0)
            } else {
                parse_num(f[i], "invalid float geometry")
            }
        };
        window.width = number(0)?;
        window.height = number(1)?;
        window.zoomed = parse_active(f[2])?;
        ensure_id(f[3], '%', "invalid pane id")?;
        window.panes.push(FloatPane {
            id: f[3].into(),
            flags: f[FLOAT_FLAGS].into(),
            title: f[FLOAT_TITLE].into(),
            floating: !f[4].is_empty() && parse_active(f[4])?,
            active: parse_active(f[5])?,
            z: number(6)?,
            width: number(7)?,
            height: number(8)?,
            left: number(9)?,
            top: number(10)?,
            options: FLOAT_OPTIONS
                .iter()
                .zip(&f[FLOAT_OPTIONS_START..FLOAT_FLAGS])
                .filter(|(_, v)| !v.is_empty())
                .map(|(k, v)| ((*k).into(), (*v).into()))
                .collect(),
        });
    }
    Ok(window)
}

#[derive(serde::Deserialize)]
struct Layout {
    #[serde(rename = "L")]
    root: LayoutNode,
}

#[derive(serde::Deserialize)]
struct LayoutNode {
    t: String,
    #[serde(default)]
    c: Vec<LayoutNode>,
    #[serde(rename = "I")]
    id: Option<String>,
    w: Option<i32>,
    h: Option<i32>,
    x: Option<i32>,
    y: Option<i32>,
    z: Option<i32>,
}

impl LayoutNode {
    fn collect(self, floats: &mut Vec<super::model::FloatPane>) -> Result<()> {
        if self.t == "p"
            && let Some(z) = self.z
        {
            let id = self.id.context("missing layout pane id")?;
            ensure_id(&id, '%', "invalid layout pane id")?;
            floats.push(super::model::FloatPane {
                id,
                floating: true,
                width: self.w.context("missing layout geometry")?,
                height: self.h.context("missing layout geometry")?,
                left: self.x.context("missing layout geometry")?,
                top: self.y.context("missing layout geometry")?,
                z,
                ..Default::default()
            });
        }
        for child in self.c {
            child.collect(floats)?;
        }
        Ok(())
    }
}

/// Parse tmux 3.8's JSON window_layout, retaining only leaves with a z-index.
/// Coordinates are inner (pane-format) cells, including for zoom-hidden floats.
pub fn parse_layout_floats(layout: &str) -> Result<Vec<super::model::FloatPane>> {
    let layout: Layout = serde_json::from_str(layout).context("invalid tmux window layout")?;
    let mut floats = Vec::new();
    layout.root.collect(&mut floats)?;
    Ok(floats)
}

/// Hidden floats misreport both membership and z while a window is zoomed.
pub fn apply_layout_floats(window: &mut super::model::FloatWindow, layout: &str) -> Result<()> {
    let floats = parse_layout_floats(layout)?;
    for pane in &mut window.panes {
        let entry = floats.iter().find(|entry| entry.id == pane.id);
        pane.floating = entry.is_some();
        if let Some(entry) = entry {
            pane.z = entry.z;
            pane.width = entry.width;
            pane.height = entry.height;
            pane.left = entry.left;
            pane.top = entry.top;
        }
    }
    Ok(())
}

fn parse_active(value: &str) -> Result<bool> {
    ensure!(value == "0" || value == "1", "invalid active flag: {value}");
    Ok(value == "1")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_separator_preserves_tabs_in_names() {
        let tree = parse_tree("$0\x1fwork\tspace\x1f@0\x1f0\x1ftab\tname\x1f1\x1f%0\x1f0\x1f1\x1fsh\x1f0\x1f0\x1f0\x1f\x1f\x1f").unwrap();
        assert_eq!(tree.sessions[0].name, "work\tspace");
        assert_eq!(tree.sessions[0].windows[0].name, "tab\tname");
    }

    #[test]
    fn groups_multiple_sessions_and_preserves_order_and_spaces() {
        let tree = parse_tree("$3\x1fwork space\x1f@5\x1f1\x1fmy editor\x1f1\x1f%12\x1f0\x1f1\x1fnvim\x1f100\x1f1\x1f0\x1f\x1f\x1f\n$3\x1fwork space\x1f@5\x1f1\x1fmy editor\x1f1\x1f%13\x1f1\x1f0\x1fzsh\x1f200\x1f1\x1f1\x1fcopy-mode\x1f1\x1f@3\n$8\x1fnotes\x1f@9\x1f0\x1flogs\x1f1\x1f%20\x1f0\x1f1\x1ftail\x1f\x1f0\x1f\x1f\x1f\x1f\n$3\x1fwork space\x1f@6\x1f2\x1fshell\x1f0\x1f%14\x1f0\x1f1\x1fzsh\x1f300\x1f0\x1f0\x1f\x1f\x1f\n").unwrap();
        assert_eq!(tree.sessions.len(), 2);
        assert!(tree.sessions[0].windows[0].zoomed);
        assert!(tree.sessions[0].windows[0].panes[1].floating);
        assert!(tree.sessions[0].windows[0].panes[1].in_copy_mode());
        assert!(tree.sessions[0].windows[0].panes[0].mode.is_empty());
        assert!(!tree.sessions[0].stash);
        assert!(tree.sessions[0].windows[0].stash_source.is_none());
        assert!(!tree.sessions[1].windows[0].panes[0].floating);
        assert_eq!(tree.sessions[0].last_attached, 100);
        assert_eq!(tree.sessions[1].last_attached, 0);
        assert_eq!(tree.sessions[0].name, "work space");
        assert_eq!(tree.sessions[0].windows[0].name, "my editor");
        assert_eq!(tree.sessions[0].windows[0].panes.len(), 2);
        assert_eq!(tree.sessions[0].windows[1].id, "@6");
        assert_eq!(tree.sessions[1].id, "$8");
    }

    #[test]
    fn parses_stash_metadata_and_raw_mode() {
        let tree =
            parse_tree("$1\x1fpmux\x1f@2\x1f0\x1fstash\x1f1\x1f%3\x1f0\x1f1\x1fsh\x1f0\x1f0\x1f1\x1fview-mode\x1f1\x1f@9\n")
                .unwrap();
        let session = &tree.sessions[0];
        assert!(session.stash);
        assert_eq!(session.windows[0].stash_source.as_deref(), Some("@9"));
        assert_eq!(session.windows[0].panes[0].mode, "view-mode");
    }

    #[test]
    fn malformed_line_reports_row() {
        let error = parse_tree("not a pane").unwrap_err();
        assert!(format!("{error:#}").contains("row 1"));
        assert!(parse_tree("$0\x1fx\x1f@0\x1fbad\x1fx\x1f1\x1f%0\x1f0\x1f1\x1fsh\x1f0").is_err());
    }

    #[test]
    fn invalid_last_attached_reports_row() {
        let error = parse_tree(
            "$0\x1fx\x1f@0\x1f0\x1fx\x1f1\x1f%0\x1f0\x1f1\x1fsh\x1finvalid\x1f0\x1f0\x1f\x1f\x1f",
        )
        .unwrap_err();
        let message = format!("{error:#}");
        assert!(message.contains("row 1"));
        assert!(message.contains("invalid session last attached"));
    }

    #[test]
    fn invalid_zoomed_or_floating_flags_report_row() {
        for flags in ["bad\x1f0", "0\x1fbad"] {
            let error = parse_tree(&format!(
                "$0\x1fx\x1f@0\x1f0\x1fx\x1f1\x1f%0\x1f0\x1f1\x1fsh\x1f0\x1f{flags}\x1f\x1f\x1f"
            ))
            .unwrap_err();
            let message = format!("{error:#}");
            assert!(message.contains("row 1"));
            assert!(message.contains("invalid active flag"));
        }
    }

    #[test]
    fn detailed_float_rows_and_missing_options() {
        let empty = "\t".repeat(FLOAT_OPTIONS.len());
        let w = parse_float_window(&format!(
            "200\t50\t0\t%1\t\t1\t\t60\t15\t120\t5{empty}\t\t\n"
        ))
        .unwrap();
        assert!(!w.panes[0].floating);
        assert!(w.panes[0].options.is_empty());
        let options = ["119", "4", "62", "17", "2", "200", "50", "1"].join("\t");
        let w = parse_float_window(&format!(
            "200\t50\t1\t%2\t1\t0\t2\t60\t15\t120\t5\t{options}\tFA\ttitle\twith tabs\n"
        ))
        .unwrap();
        assert!(w.zoomed && w.panes[0].floating);
        assert_eq!(w.panes[0].z, 2);
        assert_eq!(w.panes[0].title, "title\twith tabs");
        assert_eq!(w.panes[0].flags, "FA");
        assert_eq!(w.panes[0].options["@pmux_w"], "62");
        assert!(parse_float_window("bad").is_err());
    }

    #[test]
    fn layout_json_accepts_whitespace_and_reordered_fields() {
        let floats = parse_layout_floats(
            r#"{ "L": {
            "c": [{ "z": 0, "I": "%9", "y": 5, "x": 4, "h": 3, "w": 2, "t": "p" }],
            "t": "h"
        }, "V": 2 }"#,
        )
        .unwrap();
        assert_eq!(floats[0].id, "%9");
        assert_eq!(
            (
                floats[0].left,
                floats[0].top,
                floats[0].width,
                floats[0].height
            ),
            (4, 5, 2, 3)
        );
        for layout in [
            r#"{"L":{"t":"p","I":"bad","w":2,"h":3,"x":4,"y":5,"z":0}}"#,
            r#"{"L":{"t":"p","I":"%9","z":0}}"#,
            r#"{"L":{"t":"p","I":"%9","w":"bad","z":0}}"#,
        ] {
            assert!(parse_layout_floats(layout).is_err());
        }
    }

    #[test]
    fn nested_layout_leaves_use_inner_geometry_and_only_z_marks_floats() {
        let layout = r#"{"V":2,"L":{"t":"v","w":200,"h":50,"x":0,"y":0,"c":[{"t":"h","w":200,"h":50,"x":0,"y":0,"c":[{"t":"p","w":100,"h":50,"x":0,"y":0,"i":0,"a":true,"I":"%0"},{"t":"p","w":99,"h":50,"x":101,"y":0,"i":1,"I":"%2"}]},{"t":"p","w":60,"h":15,"x":120,"y":5,"i":3,"z":0,"I":"%1"}]}}"#;
        let floats = parse_layout_floats(layout).unwrap();
        assert_eq!(floats.len(), 1);
        assert_eq!(floats[0].id, "%1");
        assert_eq!(
            (
                floats[0].width,
                floats[0].height,
                floats[0].left,
                floats[0].top,
                floats[0].z
            ),
            (60, 15, 120, 5, 0)
        );
    }

    #[test]
    fn zoomed_layout_overrides_membership_geometry_and_bogus_z() {
        let layout = r#"{"V":2,"L":{"t":"v","w":200,"h":50,"x":0,"y":0,"c":[{"t":"p","w":200,"h":50,"x":0,"y":0,"i":0,"a":true,"I":"%0"},{"t":"p","w":60,"h":15,"x":120,"y":5,"i":1,"z":1,"I":"%1"},{"t":"p","w":38,"h":10,"x":10,"y":8,"i":2,"z":0,"I":"%2"}]}}"#;
        let mut window = super::super::model::FloatWindow {
            zoomed: true,
            panes: vec![
                super::super::model::FloatPane {
                    id: "%1".into(),
                    z: 2,
                    title: "keep".into(),
                    ..Default::default()
                },
                super::super::model::FloatPane {
                    id: "%0".into(),
                    floating: true,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        apply_layout_floats(&mut window, layout).unwrap();
        let pane = &window.panes[0];
        assert!(pane.floating);
        assert_eq!(
            (pane.z, pane.width, pane.height, pane.left, pane.top),
            (1, 60, 15, 120, 5)
        );
        assert_eq!(pane.title, "keep");
        assert!(!window.panes[1].floating);
        assert!(parse_layout_floats(r#"{"t":"p","z":0}"#).is_err());
    }

    #[test]
    fn empty_snapshot_is_empty_tree() {
        assert_eq!(parse_tree("").unwrap(), Tree::default());
    }
}
