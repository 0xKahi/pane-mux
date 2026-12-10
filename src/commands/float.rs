//! Window-wide floating-pane stash, serialized per tmux server.

use std::{
    fs::{File, OpenOptions},
    path::Path,
};

use anyhow::{Context, Result, ensure};

use super::Outcome;
use crate::tmux::{
    FloatMux, OptionScope,
    model::{FloatGeometry, FloatPane, FloatWindow},
};

const X: &str = "@pmux_x";
const Y: &str = "@pmux_y";
const WIDTH: &str = "@pmux_w";
const HEIGHT: &str = "@pmux_h";
const Z: &str = "@pmux_z";
const WINDOW_WIDTH: &str = "@pmux_win_w";
const WINDOW_HEIGHT: &str = "@pmux_win_h";
const ACTIVE: &str = "@pmux_active";

impl FloatGeometry {
    /// Convert inner tmux coordinates to border-inclusive command flags.
    pub fn capture(pane: &FloatPane) -> Self {
        Self {
            x: pane.left - 1,
            y: pane.top - 1,
            width: pane.width + 2,
            height: pane.height + 2,
        }
    }

    /// Scale and clamp in border-inclusive cells, rounding to the nearest cell.
    pub fn scaled(self, old: (i32, i32), new: (i32, i32)) -> Self {
        let scale = |v: i32, before: i32, after: i32| {
            (f64::from(v) * f64::from(after) / f64::from(before)).round() as i32
        };
        let width = scale(self.width, old.0, new.0).clamp(3, new.0);
        let height = scale(self.height, old.1, new.1).clamp(3, new.1);
        Self {
            width,
            height,
            x: scale(self.x, old.0, new.0).clamp(0, new.0 - width),
            y: scale(self.y, old.1, new.1).clamp(0, new.1 - height),
        }
    }
}

/// OS-owned lock: a crash releases it, unlike a tmux wait-for channel.
fn lock(path: &Path) -> Result<File> {
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
        .with_context(|| format!("cannot open float lock {}", path.display()))?;
    file.lock().context("cannot lock float commands")?;
    Ok(file)
}

struct Source {
    window: String,
    name: String,
    state: FloatWindow,
}

#[cfg(test)]
fn resolve(target: Option<&str>, tmux: &dyn FloatMux, inside: bool) -> Result<Source> {
    Ok(resolve_with_tree(target, tmux, inside)?.0)
}

/// Keep resolution's model snapshot local to this command; never cache across actions.
fn resolve_with_tree(
    target: Option<&str>,
    tmux: &dyn FloatMux,
    inside: bool,
) -> Result<(Source, crate::mux::Tree)> {
    ensure!(
        target.is_some() || inside,
        "float requires a target outside tmux"
    );
    let pane = tmux.resolve_or_current(target, inside)?;
    let tree = tmux.tree()?;
    let (session, window, _) = tree.find_pane(&pane).context("target window not found")?;
    ensure!(
        session.name != "pmux" || window.stash_source.is_none(),
        "float commands cannot target a stash window"
    );
    let source = Source {
        window: window.id.clone(),
        name: format!("{}:{}", session.name, window.index),
        state: tmux.float_window(&window.id)?,
    };
    Ok((source, tree))
}

/// Stash ownership and matching windows from one model snapshot.
struct StashState {
    session: Option<String>,
    windows: Vec<String>,
    tree: crate::mux::Tree,
    snapshots: Vec<(String, FloatWindow)>,
}

fn stash_state(tree: crate::mux::Tree, source: &str) -> Result<StashState> {
    let session = tree.sessions.iter().find(|s| s.name == "pmux");
    if let Some(session) = session {
        ensure!(session.stash, "session pmux is not a pane-mux stash");
    }
    let windows = session
        .into_iter()
        .flat_map(|s| &s.windows)
        .filter(|w| w.stash_source.as_deref() == Some(source))
        .map(|w| w.id.clone())
        .collect();
    Ok(StashState {
        session: session.map(|s| s.id.clone()),
        windows,
        tree,
        snapshots: Vec::new(),
    })
}

fn create_stash(tmux: &dyn FloatMux, source: &Source, session: Option<&str>) -> Result<String> {
    let text = format!("{} — pane-mux float unstash {}", source.name, source.window);
    let quoted = format!("'{}'", text.replace('\'', "'\\''"));
    let command = format!("printf '%s\\n' {quoted}; exec tail -f /dev/null");
    let window = tmux.stash_window(
        session,
        &source.name,
        &command,
        source.state.width,
        source.state.height,
    )?;
    let tree = tmux.tree()?;
    let id = &tree
        .sessions
        .iter()
        .find(|s| s.name == "pmux")
        .context("stash session disappeared")?
        .id;
    tmux.set_options(OptionScope::Session, id, &[("@pmux_stash", "1")])?;
    tmux.set_options(
        OptionScope::Window,
        &window,
        &[("@pmux_source", &source.window)],
    )?;
    Ok(window)
}

fn command(
    target: Option<&str>,
    tmux: &dyn FloatMux,
    operation: impl FnOnce(&Source, &dyn FloatMux, &StashState) -> Result<()>,
) -> Result<Outcome> {
    let inside = tmux.in_client();
    ensure!(
        target.is_some() || inside,
        "float requires a target outside tmux"
    );
    let path = format!("{}.pane-mux-float.lock", tmux.socket_path()?);
    let _guard = lock(Path::new(&path))?;
    let (source, tree) = resolve_with_tree(target, tmux, inside)?;
    let (source, state) = clean(&source, tmux, tree)?;
    operation(&source, tmux, &state)?;
    Ok(Outcome::Done)
}

/// Stash all floating panes of the target window.
pub fn run_stash(target: Option<&str>, tmux: &dyn FloatMux) -> Result<Outcome> {
    command(target, tmux, stash_with)
}

fn recorded(p: &FloatPane) -> bool {
    p.options.contains_key(WIDTH)
}

fn number(p: &FloatPane, key: &str) -> Result<i32> {
    p.options
        .get(key)
        .with_context(|| format!("{} missing {key}", p.id))?
        .parse()
        .with_context(|| format!("{} invalid {key}", p.id))
}

fn stored(p: &FloatPane, size: Option<(i32, i32)>) -> Result<FloatGeometry> {
    let g = FloatGeometry {
        x: number(p, X)?,
        y: number(p, Y)?,
        width: number(p, WIDTH)?,
        height: number(p, HEIGHT)?,
    };
    let old = (number(p, WINDOW_WIDTH)?, number(p, WINDOW_HEIGHT)?);
    ensure!(
        old.0 > 0 && old.1 > 0,
        "invalid stored window size for {}",
        p.id
    );
    Ok(match size {
        Some(size) if size != old => g.scaled(old, size),
        _ => g,
    })
}

fn save(tmux: &dyn FloatMux, p: &FloatPane, source: &Source) -> Result<()> {
    let g = FloatGeometry::capture(p);
    let values = [
        (X, g.x),
        (Y, g.y),
        (WIDTH, g.width),
        (HEIGHT, g.height),
        (Z, p.z),
        (WINDOW_WIDTH, source.state.width),
        (WINDOW_HEIGHT, source.state.height),
        (ACTIVE, i32::from(p.active)),
    ]
    .map(|(key, value)| (key, value.to_string()));
    let options: Vec<_> = values
        .iter()
        .map(|(key, value)| (*key, value.as_str()))
        .collect();
    tmux.set_options(OptionScope::Pane, &p.id, &options)
}

fn failures(errors: Vec<String>) -> Result<()> {
    ensure!(
        errors.is_empty(),
        "failed floating panes: {}",
        errors.join("; ")
    );
    Ok(())
}

fn attempt(errors: &mut Vec<String>, pane: &str, f: impl FnOnce() -> Result<()>) {
    if let Err(e) = f() {
        errors.push(format!("{pane}: {e:#}"));
    }
}

/// Remove leftover dummies once and retain the detailed snapshots for dispatch.
fn clean(
    source: &Source,
    tmux: &dyn FloatMux,
    tree: crate::mux::Tree,
) -> Result<(Source, StashState)> {
    let mut stash = stash_state(tree, &source.window)?;
    let mut state = source.state.clone();
    for window in &stash.windows {
        let mut snapshot = tmux.float_window(window)?;
        let mut removed = false;
        for pane in &snapshot.panes {
            if pane.title == "pane-mux-dummy" {
                tmux.kill_pane(&pane.id)?;
                removed = true;
            }
        }
        if removed {
            // Removing the last dummy can destroy its window and session.
            // Keep the model current even when there are no panes to restore.
            stash.tree = tmux.tree()?;
            if stash.tree.find_window(window).is_none() {
                continue;
            }
            snapshot = tmux.float_window(window)?;
        }
        stash.snapshots.push((window.clone(), snapshot));
    }
    stash
        .windows
        .retain(|id| stash.tree.find_window(id).is_some());
    stash.session = stash
        .session
        .filter(|id| stash.tree.find_session(id).is_some());
    let mut removed = false;
    for pane in &state.panes {
        if pane.title == "pane-mux-dummy" {
            tmux.kill_pane(&pane.id)?;
            removed = true;
        }
    }
    if removed {
        state = tmux.float_window(&source.window)?;
    }
    Ok((
        Source {
            window: source.window.clone(),
            name: source.name.clone(),
            state,
        },
        stash,
    ))
}

fn move_float(tmux: &dyn FloatMux, pane: &str, window: &str, g: FloatGeometry) -> Result<()> {
    let dummy = tmux.new_dummy_float(
        window,
        &g.width.to_string(),
        &g.height.to_string(),
        Some(g.x),
        Some(g.y),
    )?;
    let result = tmux.swap_and_kill(pane, &dummy);
    if result.is_err() {
        let _ = tmux.kill_pane(&dummy);
    }
    result
}

#[cfg(test)]
fn stash(source: &Source, tmux: &dyn FloatMux) -> Result<()> {
    let (source, state) = clean(source, tmux, tmux.tree()?)?;
    stash_with(&source, tmux, &state)
}

fn stash_with(source: &Source, tmux: &dyn FloatMux, state: &StashState) -> Result<()> {
    let windows = &state.windows;
    let mut floats: Vec<_> = source.state.panes.iter().filter(|p| p.floating).collect();
    floats.sort_by_key(|p| std::cmp::Reverse(p.z));
    if floats.is_empty() {
        return tmux.display_message(&source.window, "no floating panes");
    }
    let window = match windows.first() {
        Some(w) => w.clone(),
        None => create_stash(tmux, source, state.session.as_deref())?,
    };
    let mut width = source.state.width;
    let mut height = source.state.height;
    for (_, snapshot) in &state.snapshots {
        for p in snapshot.panes.iter().filter(|p| recorded(p)) {
            let g = stored(p, None)?;
            width = width.max(g.x.saturating_add(g.width));
            height = height.max(g.y.saturating_add(g.height));
        }
    }
    tmux.resize_window(&window, width, height)?;
    let mut errors = Vec::new();
    for p in floats {
        attempt(&mut errors, &p.id, || {
            save(tmux, p, source)?;
            move_float(tmux, &p.id, &window, FloatGeometry::capture(p))
        });
    }
    if source.state.zoomed && !tmux.float_window(&source.window)?.zoomed {
        let pane = source
            .state
            .panes
            .iter()
            .find(|p| p.active && !p.floating)
            .context("no zoomed tiled pane")?;
        tmux.toggle_zoom(&pane.id)?;
    }
    failures(errors)
}

/// Restore all stashed panes for the target window.
pub fn run_unstash(target: Option<&str>, tmux: &dyn FloatMux) -> Result<Outcome> {
    command(target, tmux, unstash_with)
}

#[cfg(test)]
fn unstash(source: &Source, tmux: &dyn FloatMux) -> Result<()> {
    let (source, state) = clean(source, tmux, tmux.tree()?)?;
    unstash_with(&source, tmux, &state)
}

/// Unzoom the tiled anchor before restoring floats; otherwise reuse its snapshot.
fn untile_zoom(source: &Source, tmux: &dyn FloatMux) -> Result<FloatWindow> {
    if !source.state.zoomed {
        return Ok(source.state.clone());
    }
    let target = source
        .state
        .panes
        .iter()
        .find(|p| p.active && !p.floating)
        .context("no zoomed tiled pane")?;
    tmux.toggle_zoom(&target.id)?;
    tmux.float_window(&source.window)
}

fn unstash_with(source: &Source, tmux: &dyn FloatMux, stash: &StashState) -> Result<()> {
    let mut panes: Vec<_> = stash
        .snapshots
        .iter()
        .flat_map(|(_, w)| &w.panes)
        .filter(|p| p.floating)
        .cloned()
        .collect();
    let state = untile_zoom(source, tmux)?;
    ensure!(
        state.width >= 3 && state.height >= 3,
        "source window is too small for floats"
    );
    panes.sort_by_key(|p| std::cmp::Reverse(number(p, Z).unwrap_or(p.z)));
    let empty = panes.is_empty();
    let mut errors = Vec::new();
    for p in panes {
        attempt(&mut errors, &p.id, || {
            let g = stored(&p, Some((state.width, state.height)))?;
            move_float(tmux, &p.id, &source.window, g)?;
            if p.options.get(ACTIVE).is_some_and(|v| v == "1") {
                tmux.select_pane(&p.id)?;
            }
            Ok(())
        });
    }
    // Moves can close a whole window. Refresh once, not once per stash.
    let tree = if empty {
        stash.tree.clone()
    } else {
        tmux.tree()?
    };
    for id in &stash.windows {
        if let Some((_, window)) = tree.find_window(id)
            && !window.panes.iter().any(|p| p.floating)
            && !window.panes.is_empty()
        {
            tmux.kill_window(id)?;
        }
    }
    if empty {
        tmux.display_message(&source.window, "nothing stashed")?;
    }
    failures(errors)
}

/// Stash when any floats exist (including hidden by zoom), otherwise unstash.
pub fn run_toggle(target: Option<&str>, tmux: &dyn FloatMux) -> Result<Outcome> {
    command(target, tmux, toggle_with)
}

#[cfg(test)]
fn toggle(source: &Source, tmux: &dyn FloatMux) -> Result<()> {
    let (source, state) = clean(source, tmux, tmux.tree()?)?;
    toggle_with(&source, tmux, &state)
}

fn toggle_with(source: &Source, tmux: &dyn FloatMux, state: &StashState) -> Result<()> {
    if source.state.panes.iter().any(|p| p.floating) {
        stash_with(source, tmux, state)
    } else {
        unstash_with(source, tmux, state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find_stash(tmux: &dyn FloatMux, source: &str) -> Result<(Option<String>, Option<String>)> {
        let state = stash_state(tmux.tree()?, source)?;
        Ok((state.session, state.windows.into_iter().next()))
    }

    fn window_exists(tmux: &dyn FloatMux, window: &str) -> Result<bool> {
        Ok(tmux.tree()?.find_window(window).is_some())
    }
    use crate::{
        mux::{Current, Mux},
        tmux::{FakeTmux, sample_tree},
    };

    #[test]
    fn stash_command_overlays_snapshot_options() {
        let fake = FakeTmux::new(sample_tree(&["work", "temp"]));
        fake.float_pane_in_window(
            "%1",
            "@0",
            &crate::config::settings::FloatingPaneConfig {
                width: 50,
                height: 50,
                position: crate::config::settings::FloatingPosition::Centre,
            },
        )
        .unwrap();
        run_stash(Some("%0"), &fake).unwrap();
        assert_eq!(fake.tree().unwrap().stash_counts().get("@0"), Some(&1));
    }

    fn source(tmux: &dyn FloatMux) -> Source {
        resolve(Some("%0"), tmux, false).unwrap()
    }

    fn with_floats() -> FakeTmux {
        let fake = FakeTmux::new(sample_tree(&["work", "a", "b"]));
        for (id, g) in [
            (
                "%1",
                FloatGeometry {
                    x: 119,
                    y: 4,
                    width: 62,
                    height: 17,
                },
            ),
            (
                "%2",
                FloatGeometry {
                    x: 20,
                    y: 10,
                    width: 42,
                    height: 12,
                },
            ),
        ] {
            move_float(&fake, id, "@0", g).unwrap();
        }
        fake
    }

    #[test]
    fn toggle_restore_uses_at_most_ten_calls_and_no_option_queries() {
        let fake = with_floats();
        stash(&source(&fake), &fake).unwrap();
        let source = source(&fake);
        let before = fake.calls().len();
        toggle(&source, &fake).unwrap();
        let calls = &fake.calls()[before..];
        assert!(calls.len() <= 10, "{calls:#?}");
        assert!(
            !calls.iter().any(|call| call.starts_with("show-options")),
            "{calls:#?}"
        );
        assert_eq!(fake.float_window("@0").unwrap().panes.len(), 3);
    }

    #[test]
    fn command_reuses_resolution_tree_without_caching_across_actions() {
        let fake = FakeTmux::new(sample_tree(&["work"]));
        let before = fake.calls().len();
        run_toggle(Some("%0"), &fake).unwrap();
        assert_eq!(
            fake.calls()[before..]
                .iter()
                .filter(|call| *call == "tree")
                .count(),
            1
        );
        // A second action must still observe externally created stash state.
        let window = create_stash(&fake, &source(&fake), None).unwrap();
        run_toggle(Some("%0"), &fake).unwrap();
        assert!(!window_exists(&fake, &window).unwrap());
    }

    #[test]
    fn save_batches_all_eight_options_in_one_call() {
        let fake = with_floats();
        let source = source(&fake);
        let pane = source.state.panes.iter().find(|p| p.floating).unwrap();
        let before = fake.calls().len();
        save(&fake, pane, &source).unwrap();
        let calls = fake.calls();
        assert_eq!(calls.len() - before, 1);
        assert_eq!(calls[before].matches("set-option").count(), 8);
        let saved = fake.float_window("@0").unwrap();
        let saved = saved.panes.iter().find(|p| p.id == pane.id).unwrap();
        assert_eq!(stored(saved, None).unwrap(), FloatGeometry::capture(pane));
    }

    #[test]
    fn stash_two_merge_empty_focus_zoom() {
        let fake = with_floats();
        let before = source(&fake);
        fake.select_pane("%1").unwrap();
        stash(&source(&fake), &fake).unwrap();
        let src = source(&fake);
        assert_eq!(src.state.panes.len(), 1);
        assert!(src.state.panes[0].active);
        let w = find_stash(&fake, "@0").unwrap().1.unwrap();
        let state = fake.float_window(&w).unwrap();
        assert_eq!(state.panes.len(), 3);
        for p in state.panes.iter().filter(|p| p.floating) {
            let old = before.state.panes.iter().find(|o| o.id == p.id).unwrap();
            assert_eq!(FloatGeometry::capture(p), FloatGeometry::capture(old));
            assert_eq!(p.options[ACTIVE], if p.id == "%1" { "1" } else { "0" });
        }
        let new = fake.new_window("$0", None).unwrap();
        let p = fake.float_window(&new).unwrap().panes[0].id.clone();
        move_float(
            &fake,
            &p,
            "@0",
            FloatGeometry {
                x: 0,
                y: 0,
                width: 12,
                height: 8,
            },
        )
        .unwrap();
        fake.toggle_zoom("%0").unwrap();
        stash(&source(&fake), &fake).unwrap();
        assert!(source(&fake).state.zoomed);
        assert_eq!(fake.float_window(&w).unwrap().panes.len(), 4);
        assert_eq!(fake.option("-p", "%1", X).unwrap(), "119");
        let empty = FakeTmux::new(sample_tree(&["work"]));
        stash(&source(&empty), &empty).unwrap();
        assert!(find_stash(&empty, "@0").unwrap().1.is_none());
        assert!(
            empty
                .calls()
                .iter()
                .any(|c| c.ends_with("no floating panes"))
        );
    }

    #[test]
    fn stash_without_placeholder_reuses_window_and_unstashes_everything() {
        let fake = with_floats();
        stash(&source(&fake), &fake).unwrap();
        let old = find_stash(&fake, "@0").unwrap().1.unwrap();
        let p = fake
            .float_window(&old)
            .unwrap()
            .panes
            .into_iter()
            .find(|p| !p.floating)
            .unwrap()
            .id;
        fake.kill_pane(&p).unwrap();
        fake.resize_window("@0", 100, 25).unwrap();
        let new = fake.new_window("$0", None).unwrap();
        let id = fake.float_window(&new).unwrap().panes[0].id.clone();
        move_float(
            &fake,
            &id,
            "@0",
            FloatGeometry {
                x: 1,
                y: 1,
                width: 20,
                height: 10,
            },
        )
        .unwrap();
        stash(&source(&fake), &fake).unwrap();
        let w = find_stash(&fake, "@0").unwrap().1.unwrap();
        assert_eq!(w, old);
        let state = fake.float_window(&w).unwrap();
        assert!(state.panes.iter().all(|p| p.floating));
        assert_eq!(state.panes.iter().filter(|p| p.floating).count(), 3);
        assert!(state.width >= 181 && state.height >= 22);
        unstash(&source(&fake), &fake).unwrap();
        assert_eq!(
            source(&fake)
                .state
                .panes
                .iter()
                .filter(|p| p.floating)
                .count(),
            3
        );
        assert!(!window_exists(&fake, &old).unwrap());
        assert!(find_stash(&fake, "@0").unwrap().0.is_none());
    }

    #[test]
    fn stash_best_effort_and_retry_after_create_or_swap_failure() {
        for step in ["new-pane -d -A -E -T", "swap-pane -d -Z -s %1"] {
            let fake = with_floats();
            fake.fail_next_matching(step, "injected");
            let e = stash(&source(&fake), &fake).unwrap_err().to_string();
            assert!(e.contains("%1") && e.contains("injected"));
            let w = find_stash(&fake, "@0").unwrap().1.unwrap();
            assert!(
                fake.float_window(&w)
                    .unwrap()
                    .panes
                    .iter()
                    .any(|p| p.id == "%2" && p.floating)
            );
            assert!(
                fake.float_window(&w)
                    .unwrap()
                    .panes
                    .iter()
                    .all(|p| p.title != "pane-mux-dummy")
            );
            assert!(
                source(&fake)
                    .state
                    .panes
                    .iter()
                    .all(|p| p.title != "pane-mux-dummy")
            );
            stash(&source(&fake), &fake).unwrap();
            let state = fake.float_window(&w).unwrap();
            assert_eq!(state.panes.iter().filter(|p| p.floating).count(), 2);
            assert_eq!(source(&fake).state.panes.len(), 1);
        }
    }

    #[test]
    fn unstash_exact_geometry_z_focus_cleanup_and_unchanged_focus() {
        for focus in ["%0", "%1"] {
            let fake = with_floats();
            fake.select_pane(focus).unwrap();
            let before = source(&fake).state;
            stash(&source(&fake), &fake).unwrap();
            unstash(&source(&fake), &fake).unwrap();
            let after = source(&fake).state;
            assert_eq!(after.panes.len(), before.panes.len());
            for p in &before.panes {
                let restored = after.panes.iter().find(|r| r.id == p.id).unwrap();
                assert_eq!(p.active, restored.active);
                if p.floating {
                    assert_eq!(FloatGeometry::capture(restored), FloatGeometry::capture(p));
                    assert_eq!(restored.z, p.z);
                }
            }
            assert!(find_stash(&fake, "@0").unwrap().0.is_none());
            unstash(&source(&fake), &fake).unwrap();
            assert!(fake.calls().iter().any(|c| c.ends_with("nothing stashed")));
        }
    }

    #[test]
    fn unstash_into_window_with_only_floats() {
        let fake = with_floats();
        stash(&source(&fake), &fake).unwrap();
        let temp = fake.new_window("$0", None).unwrap();
        let visible = fake.float_window(&temp).unwrap().panes[0].id.clone();
        move_float(
            &fake,
            &visible,
            "@0",
            FloatGeometry {
                width: 20,
                height: 10,
                x: 0,
                y: 0,
            },
        )
        .unwrap();
        fake.kill_pane("%0").unwrap();
        let src = resolve(Some(&visible), &fake, false).unwrap();
        assert!(src.state.panes.iter().all(|p| p.floating));
        unstash(&src, &fake).unwrap();
        let state = fake.float_window("@0").unwrap();
        assert_eq!(state.panes.len(), 3);
        assert!(state.panes.iter().all(|p| p.floating));
        assert_eq!(state.panes.iter().find(|p| p.id == visible).unwrap().z, 2);
        assert!(find_stash(&fake, "@0").unwrap().0.is_none());
    }

    #[test]
    fn unstash_scales_ignores_stash_resize_and_unzooms() {
        let fake = with_floats();
        let before = source(&fake).state;
        stash(&source(&fake), &fake).unwrap();
        let w = find_stash(&fake, "@0").unwrap().1.unwrap();
        fake.resize_window(&w, 80, 20).unwrap();
        fake.resize_window("@0", 100, 25).unwrap();
        fake.toggle_zoom("%0").unwrap();
        unstash(&source(&fake), &fake).unwrap();
        let after = source(&fake).state;
        assert!(!after.zoomed);
        for old in before.panes.iter().filter(|p| p.floating) {
            let p = after.panes.iter().find(|p| p.id == old.id).unwrap();
            assert_eq!(
                FloatGeometry::capture(p),
                FloatGeometry::capture(old).scaled((200, 50), (100, 25))
            );
        }
    }

    #[test]
    fn unstash_keeps_visible_floats_and_other_stashes() {
        let fake = with_floats();
        stash(&source(&fake), &fake).unwrap();
        let other = fake.new_window("$0", Some("other")).unwrap();
        let tiled = fake.float_window(&other).unwrap().panes[0].id.clone();
        let temp = fake.new_window("$0", None).unwrap();
        let float = fake.float_window(&temp).unwrap().panes[0].id.clone();
        move_float(
            &fake,
            &float,
            &other,
            FloatGeometry {
                x: 0,
                y: 0,
                width: 20,
                height: 10,
            },
        )
        .unwrap();
        let other_source = resolve(Some(&tiled), &fake, false).unwrap();
        stash(&other_source, &fake).unwrap();
        let temp = fake.new_window("$0", None).unwrap();
        let visible = fake.float_window(&temp).unwrap().panes[0].id.clone();
        move_float(
            &fake,
            &visible,
            "@0",
            FloatGeometry {
                x: 0,
                y: 0,
                width: 20,
                height: 10,
            },
        )
        .unwrap();
        unstash(&source(&fake), &fake).unwrap();
        let state = source(&fake).state;
        assert_eq!(state.panes.iter().filter(|p| p.floating).count(), 3);
        assert_eq!(state.panes.iter().find(|p| p.id == visible).unwrap().z, 2);
        assert!(find_stash(&fake, "@0").unwrap().1.is_none());
        assert!(find_stash(&fake, &other).unwrap().1.is_some());
    }

    #[test]
    fn unstash_partial_failure_keeps_stash_and_retry_converges() {
        for step in ["new-pane -d -A -E -T", "swap-pane -d -Z -s %1"] {
            let fake = with_floats();
            fake.select_pane("%1").unwrap();
            stash(&source(&fake), &fake).unwrap();
            fake.fail_next_matching(step, "injected unstash");
            let error = unstash(&source(&fake), &fake).unwrap_err().to_string();
            assert!(error.contains("%1"));
            assert!(find_stash(&fake, "@0").unwrap().1.is_some());
            for window in fake
                .tree()
                .unwrap()
                .sessions
                .iter()
                .flat_map(|s| &s.windows)
            {
                assert!(
                    fake.float_window(&window.id)
                        .unwrap()
                        .panes
                        .iter()
                        .all(|p| p.title != "pane-mux-dummy")
                );
            }
            assert!(
                source(&fake)
                    .state
                    .panes
                    .iter()
                    .any(|p| p.id == "%2" && p.floating)
            );
            unstash(&source(&fake), &fake).unwrap();
            let state = source(&fake).state;
            assert_eq!(state.panes.iter().filter(|p| p.floating).count(), 2);
            assert!(state.panes.iter().find(|p| p.id == "%1").unwrap().active);
            assert!(find_stash(&fake, "@0").unwrap().0.is_none());
        }
    }

    #[test]
    fn toggle_visible_hidden_and_mixed_double_toggle() {
        let fake = with_floats();
        toggle(&source(&fake), &fake).unwrap();
        assert_eq!(source(&fake).state.panes.len(), 1);
        toggle(&source(&fake), &fake).unwrap();
        assert_eq!(source(&fake).state.panes.len(), 3);
        stash(&source(&fake), &fake).unwrap();
        let temp = fake.new_window("$0", None).unwrap();
        let id = fake.float_window(&temp).unwrap().panes[0].id.clone();
        move_float(
            &fake,
            &id,
            "@0",
            FloatGeometry {
                x: 1,
                y: 1,
                width: 20,
                height: 10,
            },
        )
        .unwrap();
        toggle(&source(&fake), &fake).unwrap();
        assert_eq!(source(&fake).state.panes.len(), 1);
        toggle(&source(&fake), &fake).unwrap();
        assert_eq!(
            source(&fake)
                .state
                .panes
                .iter()
                .filter(|p| p.floating)
                .count(),
            3
        );
        assert!(find_stash(&fake, "@0").unwrap().0.is_none());
        let empty = FakeTmux::new(sample_tree(&["work"]));
        toggle(&source(&empty), &empty).unwrap();
        assert!(empty.calls().iter().any(|c| c.ends_with("nothing stashed")));
    }

    #[test]
    fn zoom_hidden_floats_are_stashed_by_stash_and_toggle() {
        for operation in [stash, toggle] {
            let fake = with_floats();
            let before = source(&fake).state;
            fake.toggle_zoom("%0").unwrap();
            let hidden = source(&fake).state;
            assert!(
                hidden
                    .panes
                    .iter()
                    .filter(|p| p.floating)
                    .all(|p| !p.flags.contains('F'))
            );
            operation(&source(&fake), &fake).unwrap();
            let src = source(&fake).state;
            assert!(src.zoomed && src.panes[0].active);
            assert_eq!(src.panes.len(), 1);
            let window = find_stash(&fake, "@0").unwrap().1.unwrap();
            let state = fake.float_window(&window).unwrap();
            for p in before.panes.iter().filter(|p| p.floating) {
                let moved = state.panes.iter().find(|r| r.id == p.id).unwrap();
                assert_eq!(FloatGeometry::capture(p), FloatGeometry::capture(moved));
                assert_eq!(moved.options[Z], p.z.to_string());
            }
            toggle(&source(&fake), &fake).unwrap();
            assert!(!source(&fake).state.zoomed);
            assert_eq!(source(&fake).state.panes.len(), 3);
        }
    }

    fn cleanup_dummy_only_stash(keep_placeholder: bool) {
        for operation in [unstash, toggle] {
            let fake = FakeTmux::new(sample_tree(&["work"]));
            let window = create_stash(&fake, &source(&fake), None).unwrap();
            let placeholder = fake.float_window(&window).unwrap().panes[0].id.clone();
            fake.new_dummy_float(&window, "20", "10", None, None)
                .unwrap();
            if !keep_placeholder {
                fake.kill_pane(&placeholder).unwrap();
            }
            operation(&source(&fake), &fake).unwrap();
            let tree = fake.tree().unwrap();
            assert!(tree.find_window(&window).is_none());
            assert!(!tree.sessions.iter().any(|s| s.name == "pmux"));
            assert_eq!(fake.float_window("@0").unwrap().panes.len(), 1);
        }
    }

    #[test]
    fn dummy_cleanup_removes_stash_with_only_placeholder_remaining() {
        cleanup_dummy_only_stash(true);
    }

    #[test]
    fn dummy_cleanup_accepts_stash_destroyed_with_last_dummy() {
        cleanup_dummy_only_stash(false);
    }

    #[test]
    fn every_action_removes_leftover_dummies_in_source_and_all_stashes() {
        for operation in [stash, unstash, toggle] {
            let fake = with_floats();
            stash(&source(&fake), &fake).unwrap();
            let window = find_stash(&fake, "@0").unwrap().1.unwrap();
            let extra = create_stash(
                &fake,
                &source(&fake),
                find_stash(&fake, "@0").unwrap().0.as_deref(),
            )
            .unwrap();
            let mut dummies = Vec::new();
            for w in ["@0", &window, &extra] {
                dummies.push(fake.new_dummy_float(w, "20", "10", None, None).unwrap());
            }
            operation(&source(&fake), &fake).unwrap();
            let tree = fake.tree().unwrap();
            assert!(
                !tree
                    .sessions
                    .iter()
                    .flat_map(|s| &s.windows)
                    .flat_map(|w| &w.panes)
                    .any(|p| dummies.contains(&p.id))
            );
            assert!(
                source(&fake)
                    .state
                    .panes
                    .iter()
                    .all(|p| p.title != "pane-mux-dummy")
            );
        }
    }

    #[test]
    fn capture_scale_and_clamp() {
        let g = FloatGeometry::capture(&FloatPane {
            width: 60,
            height: 15,
            left: 120,
            top: 5,
            ..Default::default()
        });
        assert_eq!(
            g,
            FloatGeometry {
                x: 119,
                y: 4,
                width: 62,
                height: 17
            }
        );
        assert_eq!(g.scaled((200, 50), (200, 50)), g);
        assert_eq!(
            g.scaled((200, 50), (100, 25)),
            FloatGeometry {
                x: 60,
                y: 2,
                width: 31,
                height: 9
            }
        );
        assert_eq!(
            g.scaled((200, 50), (400, 100)),
            FloatGeometry {
                x: 238,
                y: 8,
                width: 124,
                height: 34
            }
        );
        let huge = FloatGeometry {
            x: 999,
            y: -5,
            width: 900,
            height: 1,
        }
        .scaled((200, 50), (10, 5));
        assert_eq!(
            huge,
            FloatGeometry {
                x: 0,
                y: 0,
                width: 10,
                height: 3
            }
        );
    }

    #[test]
    fn stash_creation_reuse_foreign_and_rename() {
        let fake = FakeTmux::new(sample_tree(&["work"]));
        let src = source(&fake);
        assert_eq!(find_stash(&fake, &src.window).unwrap(), (None, None));
        let w = create_stash(&fake, &src, None).unwrap();
        let (session, found) = find_stash(&fake, &src.window).unwrap();
        assert_eq!(found.as_deref(), Some(w.as_str()));
        fake.rename_window(&src.window, "renamed").unwrap();
        assert_eq!(find_stash(&fake, &src.window).unwrap().1, found);
        let other = fake.new_window("$0", Some("other")).unwrap();
        let p = fake.tree().unwrap().sessions[0]
            .windows
            .iter()
            .find(|w| w.id == other)
            .unwrap()
            .panes[0]
            .id
            .clone();
        let second = resolve(Some(&p), &fake, false).unwrap();
        let next = create_stash(&fake, &second, session.as_deref()).unwrap();
        assert_ne!(next, w);
        let foreign = FakeTmux::new(sample_tree(&["work", "pmux"]));
        let before = foreign.tree().unwrap();
        assert!(find_stash(&foreign, "@0").is_err());
        assert_eq!(foreign.tree().unwrap(), before);
    }

    #[test]
    fn second_lock_blocks_until_release() {
        use std::{sync::mpsc, time::Duration};
        let path = std::env::temp_dir().join(format!("pane-mux-lock-test-{}", std::process::id()));
        let first = lock(&path).unwrap();
        let (tx, rx) = mpsc::channel();
        let path2 = path.clone();
        let thread = std::thread::spawn(move || {
            let _guard = lock(&path2).unwrap();
            tx.send(()).unwrap();
        });
        assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());
        drop(first);
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        thread.join().unwrap();
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn targets_explicit_current_unknown_outside_and_stash() {
        let fake = FakeTmux::new(sample_tree(&["work"])).with_current(Current {
            session_id: "$0".into(),
            window_id: "@0".into(),
            pane_id: "%0".into(),
        });
        assert_eq!(resolve(None, &fake, true).unwrap().window, "@0");
        assert_eq!(
            resolve(Some("work:0.0"), &fake, false).unwrap().window,
            "@0"
        );
        assert!(resolve(None, &fake, false).is_err());
        assert!(resolve(Some("nosuch:9"), &fake, true).is_err());
        let w = create_stash(&fake, &source(&fake), None).unwrap();
        let pane = fake.float_window(&w).unwrap().panes[0].id.clone();
        assert!(resolve(Some(&pane), &fake, false).is_err());
    }
}
