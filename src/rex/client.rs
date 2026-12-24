use std::{
    cell::{Cell, RefCell},
    io::ErrorKind,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};

use super::{
    ProcessRunner, Runner, RunnerError,
    agent_snapshot::{AGENT_SCRIPT, AgentSnapshot},
    history,
    snapshot::{CAPTURE, SCRIPT, SessionView, Snapshot, UNSCOPED, pane_location},
};
use crate::{
    config::settings::{FloatingPaneConfig, FloatingPosition},
    mux::{Current, Level, Mux, Pane, Session, Target, Tree},
};

#[derive(Deserialize)]
struct Whoami {
    api_revision: u32,
    endpoint: Option<String>,
}

#[derive(Deserialize)]
struct Capture {
    rows: u32,
    content: String,
    partial: bool,
}

#[derive(Deserialize)]
struct Inspect {
    block: Block,
}

#[derive(Deserialize)]
struct Block {
    block_id: String,
}

#[derive(Deserialize)]
struct Created {
    session_id: String,
}

pub(super) fn refresh_interval_for(endpoint: Option<&str>, last: Option<Duration>) -> Duration {
    if endpoint.is_some_and(|endpoint| endpoint.starts_with("unix://")) {
        Duration::from_secs(1)
    } else {
        last.unwrap_or_default()
            .saturating_mul(4)
            .max(Duration::from_secs(2))
    }
}

pub(super) fn agent_poll_interval_for(endpoint: Option<&str>, last: Option<Duration>) -> Duration {
    if endpoint.is_some_and(|endpoint| endpoint.starts_with("unix://")) {
        Duration::from_secs(2)
    } else {
        last.unwrap_or_default()
            .saturating_mul(4)
            .max(Duration::from_secs(2))
    }
}

const MIN_API_REVISION: u32 = 18;
const CAPTURE_BUDGET: u32 = 131_072;
/// Label Rex gives the session behind its Quick Terminal.
const QUICK_TERMINAL_SESSION: &str = "quick-terminal";

#[derive(Clone, Copy)]
enum RexFeature {
    VisibleScreenCapture,
    TransferWindow,
}

impl RexFeature {
    const fn min_revision(self) -> u32 {
        match self {
            Self::VisibleScreenCapture | Self::TransferWindow => 37,
        }
    }
}

/// Send-safe configuration to construct an independent `RexCli` on a worker thread.
#[derive(Debug, Clone)]
pub struct WorkerConfig {
    pub server: Option<String>,
    pub block: Option<String>,
    pub app_client: Option<String>,
    pub endpoint: Option<String>,
}

/// Outcome of a dashboard jump whose target block was focused.
#[derive(Debug)]
pub struct Jump {
    /// Non-fatal problem to show the user.
    pub hint: Option<String>,
    /// Whether the jump tried to toggle the Quick Terminal. Running another jump
    /// queued behind it could show the Quick Terminal again.
    pub toggled_quick_terminal: bool,
}

#[derive(Default)]
struct SnapshotCache {
    last_duration: Option<Duration>,
    api_revision: Option<u32>,
    tree: Option<Tree>,
    non_terminal_blocks: std::collections::HashSet<String>,
}

pub struct RexCli {
    runner: Box<dyn Runner>,
    server: Option<String>,
    block: Option<String>,
    app_client: Option<String>,
    history_path: Option<PathBuf>,
    history_cache: RefCell<Box<history::Cache>>,
    endpoint: RefCell<Option<String>>,
    snapshot_cache: RefCell<Box<SnapshotCache>>,
    last_current: RefCell<Option<Box<Current>>>,
    self_owner: RefCell<Option<String>>,
    in_quick_terminal: Cell<bool>,
    /// Rex app that `rex app` opens, from `REX_APP`.
    app_path: Option<PathBuf>,
}

impl RexCli {
    pub fn new(server: Option<String>, block: Option<String>) -> Self {
        let mut client = Self::with_runner(server, block, ProcessRunner);
        client.app_client = std::env::var("REX_CLIENT")
            .ok()
            .filter(|id| !id.trim().is_empty());
        client.history_path = history::default_path();
        client.app_path = std::env::var_os("REX_APP").map(PathBuf::from);
        client
    }

    pub fn with_runner(
        server: Option<String>,
        block: Option<String>,
        runner: impl Runner + 'static,
    ) -> Self {
        Self {
            runner: Box::new(runner),
            server,
            block: block.filter(|value| !value.trim().is_empty()),
            app_client: None,
            history_path: None,
            history_cache: RefCell::default(),
            endpoint: RefCell::default(),
            snapshot_cache: RefCell::default(),
            last_current: RefCell::default(),
            self_owner: RefCell::default(),
            in_quick_terminal: Cell::default(),
            app_path: None,
        }
    }

    pub(super) fn last_snapshot_duration(&self) -> Option<Duration> {
        self.snapshot_cache.borrow().last_duration
    }

    pub fn run(&self, args: &[&str], env_remove: &[&str]) -> Result<String> {
        let mut argv = vec!["--autostart=false", "--timeout", "5s"];
        if let Some(server) = &self.server {
            argv.extend(["-S", server]);
        }
        argv.extend_from_slice(args);
        match self.runner.run(&argv, env_remove) {
            Ok(output) => Ok(output),
            Err(RunnerError::Spawn(err)) if err.kind() == ErrorKind::NotFound => {
                bail!("`rex` command not found on PATH")
            }
            Err(RunnerError::Spawn(err)) => Err(err).context("could not run `rex`"),
            Err(RunnerError::Timeout(timeout)) => {
                bail!("rex timed out after {}s", timeout.as_secs_f64())
            }
            Err(RunnerError::Exit(stderr)) => {
                let message = stderr.trim();
                if message.starts_with("Error: no Rex server is running")
                    || message.starts_with("Error: connecting to Rex server:")
                {
                    bail!("Rex server unreachable: {message}");
                }
                bail!("{message}")
            }
        }
    }

    /// Execute a JSON-returning command, retaining the operation's parse context.
    fn json<T: DeserializeOwned>(
        &self,
        args: &[&str],
        env_remove: &[&str],
        context: &str,
    ) -> Result<T> {
        let output = self.run(args, env_remove)?;
        serde_json::from_str(&output).with_context(|| format!("invalid Rex {context}"))
    }

    pub fn check_api_revision(&self) -> Result<()> {
        let Whoami {
            api_revision,
            endpoint,
        } = self.json::<Whoami>(&["whoami", "--json"], &[], "whoami response")?;
        if api_revision < MIN_API_REVISION {
            bail!(
                "Rex too old: pane-mux needs API revision {MIN_API_REVISION} or newer (found {api_revision})"
            );
        }
        self.snapshot_cache.borrow_mut().api_revision = Some(api_revision);
        self.endpoint.replace(endpoint);
        Ok(())
    }

    fn supports(&self, feature: RexFeature) -> bool {
        self.snapshot_cache
            .borrow()
            .api_revision
            .is_some_and(|revision| revision >= feature.min_revision())
    }

    pub fn with_history_path(mut self, path: PathBuf) -> Self {
        self.history_path = Some(path);
        self.history_cache = RefCell::default();
        self
    }

    pub fn with_app_client(mut self, client: String) -> Self {
        self.app_client = Some(client);
        self
    }

    #[cfg(test)]
    pub fn with_app_path(mut self, path: &Path) -> Self {
        self.app_path = Some(path.into());
        self
    }

    /// Extract Send-safe connection settings so a worker thread can build its own `RexCli`.
    pub fn worker_config(&self) -> WorkerConfig {
        WorkerConfig {
            server: self.server.clone(),
            block: self.block.clone(),
            app_client: self.app_client.clone(),
            endpoint: self.endpoint.borrow().clone(),
        }
    }

    /// Construct a `RexCli` from `WorkerConfig` on a background thread.
    pub fn from_worker_config(config: WorkerConfig) -> Self {
        let mut client = Self::new(config.server, config.block);
        client.app_client = config.app_client;
        client.endpoint.replace(config.endpoint);
        client
    }

    /// Query all Rex sessions, windows, layers, terminal processes, and OSC 7501 status records.
    pub fn agent_snapshot(&self) -> Result<AgentSnapshot> {
        let started = Instant::now();
        let snapshot = self.json::<AgentSnapshot>(
            &["do", "-e", AGENT_SCRIPT, "--json"],
            UNSCOPED,
            "agent snapshot",
        );
        self.snapshot_cache.borrow_mut().last_duration = Some(started.elapsed());
        let snapshot = snapshot?;
        self.in_quick_terminal.set(false);
        if let Some(self_block) = self.block.as_deref() {
            for session in &snapshot.sessions {
                for window in &session.windows {
                    for layer in &window.layers {
                        if let Some(found) = layer.blocks.iter().find(|b| b.block_id == self_block)
                        {
                            self.in_quick_terminal
                                .set(session.label == QUICK_TERMINAL_SESSION);
                            self.self_owner.replace(found.owner.clone());
                            self.last_current.replace(Some(Box::new(Current {
                                session_id: session.session_id.clone(),
                                window_id: window.window_id.clone(),
                                pane_id: found.block_id.clone(),
                            })));
                        }
                    }
                }
            }
        }
        Ok(snapshot)
    }

    /// Polling cadence for the agent dashboard (2s local, adaptive 4x duration remote).
    pub fn agent_poll_interval(&self) -> Duration {
        let endpoint = self.endpoint.borrow();
        agent_poll_interval_for(
            endpoint
                .as_deref()
                .or(self.server.as_deref().filter(|server| !server.is_empty())),
            self.last_snapshot_duration(),
        )
    }

    /// Unminimize a floating layer if needed, focus the target block, and ask the resolved
    /// Rex app client to select its session and window without exiting.
    ///
    /// The returned hint is set when `session.select` fails (e.g. Remote Control disabled
    /// or multiple ambiguous Rex app clients) after focusing the block.
    pub fn jump_to_block(
        &self,
        session_id: &str,
        session_label: &str,
        window_id: &str,
        block_id: &str,
        minimized_layer_id: Option<&str>,
    ) -> Result<Jump> {
        let mut warnings = Vec::new();
        if let Some(layer_id) = minimized_layer_id
            && let Err(err) = self.mutate(
                session_id,
                "session.set_layer_state",
                json!({
                    "layer_id": layer_id,
                    "state": "normal",
                    "focus": true,
                }),
            )
        {
            warnings.push(format!("Could not unminimize layer: {err:#}"));
        }
        self.focus_block(session_id, block_id)?;
        let left = self
            .last_current
            .borrow()
            .as_deref()
            .map(|c| c.session_id.clone());
        let mut toggled_quick_terminal = false;
        let shown = self.app_client_id(left.as_deref()).and_then(|app| {
            if self.in_quick_terminal.get() && left.as_deref() != Some(session_id) {
                toggled_quick_terminal = true;
                self.select_from_quick_terminal(&app, session_id, window_id)
            } else {
                self.select_session(&app, session_id, Some(window_id))
            }
        });
        if let Err(err) = shown {
            let msg = if let Some(ambiguous) = err.downcast_ref::<AmbiguousApp>() {
                format!(
                    "Pane focused; tab switch failed: {ambiguous}. Set REX_CLIENT to choose one."
                )
            } else {
                let text = format!("{err:#}");
                if text.contains("SessionNotFoundOnServerError") {
                    format!(
                        "Pane focused; tab switch failed: Rex app couldn't find {session_label:?} on this server."
                    )
                } else if text.contains("no connected Rex app client") {
                    format!(
                        "Pane focused; tab switch failed: no connected Rex app client for {session_label:?}."
                    )
                } else if text
                    .to_ascii_lowercase()
                    .contains("remote control is disabled")
                {
                    "Pane focused; tab switch failed: enable Remote Control in Rex settings.".into()
                } else {
                    format!("Pane focused; tab switch failed for {session_label:?}: {text}")
                }
            };
            warnings.push(msg);
        }
        Ok(Jump {
            hint: (!warnings.is_empty()).then(|| warnings.join(" | ")),
            toggled_quick_terminal,
        })
    }

    /// Rex accepts `session.select` while the Quick Terminal is active but leaves the main
    /// window unchanged, so hide the Quick Terminal first. Rex offers only a toggle.
    fn select_from_quick_terminal(&self, app: &str, session: &str, window: &str) -> Result<()> {
        self.toggle_quick_terminal(app)
            .context("could not hide the Quick Terminal")?;
        if let Err(err) = self.select_session(app, session, Some(window)) {
            // Show the dashboard again so the user can read the failure.
            return Err(match self.toggle_quick_terminal(app) {
                Ok(()) => err,
                Err(toggle) => {
                    anyhow::anyhow!("{err:#}; could not show the Quick Terminal again: {toggle:#}")
                }
            });
        }
        // `rex app` acts on this machine, which has no Rex app if the session is remote.
        if self.app_path.as_deref().is_some_and(Path::exists) {
            // Best effort: the main window has already switched.
            let _ = self.run(&["app"], UNSCOPED);
        }
        Ok(())
    }

    fn toggle_quick_terminal(&self, app: &str) -> Result<()> {
        self.run(
            &["-C", app, "do", "client.quick_terminal.toggle", "--json"],
            UNSCOPED,
        )
        .map(|_| ())
    }

    fn api<T: DeserializeOwned>(
        &self,
        session: Option<&str>,
        method: &str,
        args: Value,
    ) -> Result<T> {
        let arg = args.to_string();
        let mut argv = vec!["api", "call"];
        if let Some(session) = session {
            argv.extend(["-s", session]);
        }
        argv.extend([method, &arg]);
        self.json(&argv, UNSCOPED, &format!("{method} response"))
    }

    fn mutate(&self, session: &str, method: &str, args: Value) -> Result<()> {
        self.api::<Value>(Some(session), method, args).map(|_| ())
    }

    // The picker already fetches a tree before issuing operations. Refresh only
    // on a cache miss so looking up a window or block normally costs no spawn.
    fn lookup<T>(&self, find: impl Fn(&Tree) -> Option<T>) -> Result<Option<T>> {
        if let Some(found) = self.snapshot_cache.borrow().tree.as_ref().and_then(&find) {
            return Ok(Some(found));
        }
        Ok(find(&self.tree()?))
    }

    fn window_session(&self, window: &str) -> Result<String> {
        self.lookup(|tree| tree.find_window(window).map(|(s, _)| s.id.clone()))?
            .with_context(|| format!("window not found: {window}"))
    }

    /// Locate a block using the cached snapshot, refreshing once on a miss.
    fn locate_pane(&self, pane: &str) -> Result<Current> {
        self.lookup(|tree| pane_location(tree, pane))?
            .with_context(|| format!("pane not found: {pane}"))
    }

    fn create_window(&self, session: &str, name: Option<&str>) -> Result<NewWindow> {
        let mut args = shell_window(name);
        args["focus"] = json!(false);
        self.api(Some(session), "session.new_window", args)
    }

    fn close_block(&self, session: &str, pane: &str) -> Result<()> {
        self.mutate(session, "block.close", json!({"block_id":pane}))
    }

    fn close_window(&self, session: &str, window: &str) -> Result<()> {
        self.mutate(session, "session.close_window", json!({"window_id":window}))
    }

    fn move_block(&self, session: &str, pane: &str, anchor: &str) -> Result<()> {
        self.mutate(
            session,
            "session.move_block",
            json!({"block_id":pane, "anchor_block_id":anchor}),
        )
    }

    fn focus_block(&self, session: &str, pane: &str) -> Result<()> {
        self.mutate(session, "session.focus_block", json!({"block_id":pane}))
    }

    fn focus_window(&self, session: &str, window: &str) -> Result<()> {
        self.mutate(session, "session.focus_window", json!({"window_id":window}))
    }

    fn session_view(&self, session: &str) -> Result<Session> {
        let view: SessionView = self.json(
            &["session", "inspect", session, "--json"],
            UNSCOPED,
            "session inspect response",
        )?;
        // Move cleanup must see every block when testing whether a window is empty.
        Ok(view.into_session(None).0)
    }

    fn finish_move(&self, before: &Session, empty_candidates: &[&str]) -> Result<()> {
        let id = &before.id;
        let after = self.session_view(id)?;
        // Rex usually closes empty windows itself. Never close a window that
        // still has blocks, including a destination of a timed-out move.
        let mut close = Ok(());
        for window in after
            .windows
            .iter()
            .filter(|w| empty_candidates.contains(&w.id.as_str()) && w.panes.is_empty())
        {
            close = combine(close, self.close_window(id, &window.id));
        }
        combine(close, self.restore_focus(before, &after))
    }

    fn restore_focus(&self, before: &Session, after: &Session) -> Result<()> {
        let id = &before.id;
        let Some(previous) = before.windows.iter().find(|w| w.active) else {
            return Ok(());
        };
        let Some(window) = after
            .windows
            .iter()
            .find(|w| w.id == previous.id && !w.panes.is_empty())
        else {
            return Ok(());
        };
        if let Some(pane) = previous.panes.iter().find(|p| p.active)
            && let Some(remaining) = window.panes.iter().find(|p| p.id == pane.id)
            && !remaining.active
        {
            return self.focus_block(id, &pane.id);
        }
        if !window.active {
            self.focus_window(id, &window.id)?;
        }
        Ok(())
    }

    fn app_client_id(&self, left: Option<&str>) -> Result<String> {
        if let Some(id) = &self.app_client {
            return Ok(id.clone());
        }

        let clients: Clients =
            self.json(&["client", "ls", "--json"], UNSCOPED, "client ls response")?;
        let mut apps: Vec<_> = clients
            .clients
            .into_iter()
            .filter(|c| {
                c.connection_state == "connected"
                    && c.info.as_ref().is_some_and(|i| i.kind == "app")
            })
            .collect();
        if let Some(owner) = self.self_owner.borrow().as_ref()
            && apps.iter().any(|app| &app.client_id == owner)
        {
            return Ok(owner.clone());
        }

        if let Some(left) = left {
            let attached = |app: &AppCandidate| app.session_ids.iter().any(|id| id == left);
            if apps.iter().any(attached) {
                apps.retain(attached);
            }
        }
        match apps.len() {
            0 => bail!("no connected Rex app client"),
            1 => Ok(apps.swap_remove(0).client_id),
            count => Err(AmbiguousApp(count).into()),
        }
    }

    fn select_app(&self, left: Option<&str>, session: &str, window: Option<&str>) -> Result<()> {
        self.select_session(&self.app_client_id(left)?, session, window)
    }

    fn select_session(&self, app: &str, session: &str, window: Option<&str>) -> Result<()> {
        let session_arg = format!("session_id={session}");
        let mut argv = vec!["-C", app, "do", "session.select", &session_arg];
        let window_arg = window.map(|w| format!("window_id={w}"));
        if let Some(w) = &window_arg {
            argv.push(w);
        }
        argv.push("--json");
        self.run(&argv, UNSCOPED)?;
        Ok(())
    }

    pub(super) fn switch(&self, target: &str) -> Result<Option<String>> {
        let (session, window, pane) = self
            .lookup(|tree| {
                if let Some(s) = tree.find_session(target) {
                    return Some(((s.id.clone(), s.name.clone()), None, None));
                }
                if let Some((s, w)) = tree.find_window(target) {
                    return Some(((s.id.clone(), s.name.clone()), Some(w.id.clone()), None));
                }
                tree.find_pane(target).map(|(s, w, p)| {
                    (
                        (s.id.clone(), s.name.clone()),
                        Some(w.id.clone()),
                        Some(p.id.clone()),
                    )
                })
            })?
            .with_context(|| format!("Rex target not found: {target}"))?;
        let (id, label) = session;
        let left = self.current()?.map(|c| c.session_id);
        if let Some(pane) = pane {
            self.focus_block(&id, &pane)?;
        } else if let Some(window) = &window {
            self.focus_window(&id, window)?;
        }
        let hint = self.select_app(left.as_deref(), &id, window.as_deref()).err().map(|err| {
            if let Some(ambiguous) = err.downcast_ref::<AmbiguousApp>() {
                format!("pane-mux could not tell which Rex app to switch to session {label:?}: {ambiguous}. Set REX_CLIENT to an app's label or client ID to choose one.")
            } else {
                format!("Could not show Rex session {label:?}. Turn on Remote Control in Rex settings to switch sessions from pane-mux.\n{err:#}")
            }
        });

        let endpoint = self.endpoint.borrow();
        if let Some((path, server)) = self
            .history_path
            .as_deref()
            .zip(self.server.as_deref().or(endpoint.as_deref()))
        {
            match history::record(path, server, left.as_deref(), &id) {
                Ok(history) => self.history_cache.borrow_mut().replace(history),
                Err(err) => eprintln!("pane-mux: could not save Rex recency: {err:#}"),
            }
        }
        Ok(hint)
    }
}

#[derive(Deserialize)]
struct NewWindow {
    window_id: String,
    #[serde(default)]
    block_ids: Vec<String>,
}

#[derive(Debug)]
struct AmbiguousApp(usize);

impl std::fmt::Display for AmbiguousApp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} connected apps are candidates", self.0)
    }
}

impl std::error::Error for AmbiguousApp {}

#[derive(Deserialize)]
struct Clients {
    #[serde(deserialize_with = "super::snapshot::list")]
    clients: Vec<AppCandidate>,
}

#[derive(Deserialize)]
struct AppCandidate {
    client_id: String,
    info: Option<ClientInfo>,
    connection_state: String,
    #[serde(default, deserialize_with = "super::snapshot::list")]
    session_ids: Vec<String>,
}

#[derive(Deserialize)]
struct ClientInfo {
    kind: String,
}

fn shell_window(name: Option<&str>) -> Value {
    let mut args = json!({"layout":{"block":{"flavor":"com.superlogical.terminal.shell"}}});
    if let Some(name) = name {
        args["window_label"] = json!(name);
    }
    args
}

pub(super) fn bounds(config: &FloatingPaneConfig) -> [f64; 4] {
    use FloatingPosition::*;
    let (x, y) = match config.position {
        TopLeft => (0., 0.),
        TopCentre => (0.5, 0.),
        TopRight => (1., 0.),
        CentreLeft => (0., 0.5),
        Centre => (0.5, 0.5),
        CentreRight => (1., 0.5),
        BottomLeft => (0., 1.),
        BottomCentre => (0.5, 1.),
        BottomRight => (1., 1.),
        TopLeftCentre => (0.25, 0.),
        TopRightCentre => (0.75, 0.),
        BottomLeftCentre => (0.25, 1.),
        BottomRightCentre => (0.75, 1.),
    };
    let w = f64::from(config.width) / 100.;
    let h = f64::from(config.height) / 100.;
    [x * (1. - w), y * (1. - h), w, h]
}

const CROSS_SESSION: &str = "rex does not allow moving panes to different session";

impl Mux for RexCli {
    fn target_string(&self, target: &Target, level: Level) -> String {
        match level {
            Level::Session => &target.session_id,
            Level::Window => target.window_id.as_deref().unwrap_or_default(),
            Level::Pane => target.pane_id.as_deref().unwrap_or_default(),
        }
        .to_owned()
    }

    fn kind(&self) -> crate::mux::BackendKind {
        crate::mux::BackendKind::Rex
    }

    fn in_client(&self) -> bool {
        self.block.is_some()
    }

    fn suppressed_pane(&self) -> Option<String> {
        self.block.clone()
    }

    fn tree(&self) -> Result<Tree> {
        let started = Instant::now();
        let snapshot = self.json::<Snapshot>(&["do", "-e", SCRIPT, "--json"], UNSCOPED, "snapshot");
        self.snapshot_cache.borrow_mut().last_duration = Some(started.elapsed());
        let snapshot = snapshot?;
        let non_terminal_blocks = snapshot.non_terminal_blocks();
        let (mut tree, self_block) = snapshot.into_tree(self.block.as_deref());
        let endpoint = self.endpoint.borrow();
        self.history_cache.borrow_mut().rank(
            &mut tree,
            self.history_path.as_deref(),
            self.server.as_deref().or(endpoint.as_deref()),
        );
        let cache = self.snapshot_cache.borrow();
        let api_revision = cache.api_revision;
        let last_duration = cache.last_duration;
        drop(cache);
        self.snapshot_cache.replace(Box::new(SnapshotCache {
            last_duration,
            api_revision,
            tree: Some(tree.clone()),
            non_terminal_blocks,
        }));
        let (current, owner) = self_block
            .map(|block| (Some(Box::new(block.current)), block.owner))
            .unwrap_or_default();
        self.last_current.replace(current);
        self.self_owner.replace(owner);
        Ok(tree)
    }

    fn capture(&self, pane_id: &str) -> Result<String> {
        let location = self.locate_pane(pane_id)?;
        if self
            .snapshot_cache
            .borrow()
            .non_terminal_blocks
            .contains(pane_id)
        {
            return Ok("This block has no terminal preview".into());
        }
        let args = json!({
            "session_id": location.session_id,
            "block_id": pane_id,
            "budget": CAPTURE_BUDGET,
            "visible": self.supports(RexFeature::VisibleScreenCapture),
        })
        .to_string();
        let capture: Capture = self.json(
            &["do", "-e", CAPTURE, "--json", "--args", &args],
            UNSCOPED,
            "capture response",
        )?;
        Ok(visible_rows(
            &capture.content,
            capture.rows as usize,
            capture.partial,
        ))
    }

    fn refresh_interval(&self) -> Duration {
        let endpoint = self.endpoint.borrow();
        refresh_interval_for(
            endpoint
                .as_deref()
                .or(self.server.as_deref().filter(|server| !server.is_empty())),
            self.last_snapshot_duration(),
        )
    }

    fn preview_interval(&self) -> Duration {
        Duration::from_secs(1)
    }

    fn cross_session_moves(&self) -> bool {
        self.supports(RexFeature::TransferWindow)
    }

    fn current(&self) -> Result<Option<Current>> {
        if self.block.is_none() {
            return Ok(None);
        }
        if self.snapshot_cache.borrow().tree.is_none() {
            self.tree()?;
        }
        Ok(self.last_current.borrow().as_deref().cloned())
    }

    fn resolve_pane(&self, target: &str) -> Result<String> {
        let inspected: Inspect = self
            .json(
                &["block", "inspect", "--json", "--", target],
                UNSCOPED,
                "block inspect response",
            )
            .map_err(|err| {
                let message = err.to_string();
                if message.starts_with("Error: block target ") && message.contains(" not found") {
                    anyhow::anyhow!("pane not found: {target}")
                } else {
                    err
                }
            })?;
        Ok(inspected.block.block_id)
    }

    fn move_pane_to_new_session(
        &self,
        pane_id: &str,
        session_name: Option<&str>,
        window_name: Option<&str>,
    ) -> Result<(String, String)> {
        ensure!(self.supports(RexFeature::TransferWindow), CROSS_SESSION);
        let source = self.locate_pane(pane_id)?;
        let mut args = json!({});
        if let Some(name) = session_name {
            args["label"] = json!(name);
        }
        let created: Created = self.api(None, "session.create", args)?;
        let dst = created.session_id;
        match self.move_to_session(&source, &dst, window_name) {
            Ok(window) => Ok((dst, window)),
            Err(MoveFailure::BeforeTransfer(err)) => {
                Err(with_cleanup(err, self.kill_session(&dst)))
            }
            Err(MoveFailure::TransferFailed { window, error }) => {
                // A timed-out transfer may actually have succeeded. Only a
                // confirmed empty destination is safe to destroy.
                match self.session_view(&dst) {
                    Ok(view) if view.windows.is_empty() => {
                        Err(with_cleanup(error, self.kill_session(&dst)))
                    }
                    inspected => {
                        let error = with_cleanup(error, inspected.map(|_| ()));
                        Err(error.context(format!(
                            "Rex move kept new session {dst}; pane may be in window {window}"
                        )))
                    }
                }
            }
            Err(MoveFailure::AfterTransfer { window, error }) => {
                // Transfer succeeded; never destroy its destination on a
                // later cleanup or focus failure.
                Err(error.context(format!(
                    "Rex move kept new session {dst} with pane in window {window}"
                )))
            }
        }
    }

    fn move_pane_to_new_window(
        &self,
        pane: &str,
        session: &str,
        name: Option<&str>,
    ) -> Result<String> {
        let source = self.locate_pane(pane)?;
        if source.session_id != session {
            return self
                .move_to_session(&source, session, name)
                .map_err(MoveFailure::into_error);
        }
        let before = self.session_view(session)?;
        let new = self.isolate(pane, &source, &before, name)?;
        let restore = self.finish_move(&before, &[&source.window_id]);
        combine(new.1, restore)?;
        Ok(new.0)
    }

    fn float_pane_in_window(
        &self,
        pane: &str,
        window_id: &str,
        floating: &FloatingPaneConfig,
    ) -> Result<()> {
        let source = self.locate_pane(pane)?;
        let session = self.window_session(window_id)?;
        if source.session_id != session {
            return self.float_across_sessions(pane, &source, &session, window_id, floating);
        }
        if source.window_id == window_id {
            return Ok(());
        }
        let before = self.session_view(&session)?;
        let anchor = tiled_anchor(&before, window_id)?;
        let operation = self
            .move_block(&session, pane, &anchor.id)
            .and_then(|()| self.float_block(&session, pane, floating));
        let restore = self.finish_move(&before, &[&source.window_id]);
        combine(operation, restore)
    }

    fn new_session(&self, name: Option<&str>) -> Result<String> {
        let mut args = json!({"initial_windows":[shell_window(None)]});
        if let Some(name) = name {
            args["label"] = json!(name);
        }
        let created: Created = self.api(None, "session.create", args)?;
        Ok(created.session_id)
    }

    fn new_window(&self, session_id: &str, name: Option<&str>) -> Result<String> {
        Ok(self.create_window(session_id, name)?.window_id)
    }

    fn rename_session(&self, session_id: &str, name: &str) -> Result<()> {
        self.mutate(session_id, "session.set_label", json!({"label":name}))
    }

    fn rename_window(&self, window_id: &str, name: &str) -> Result<()> {
        self.mutate(
            &self.window_session(window_id)?,
            "session.set_window_label",
            json!({"window_id":window_id,"label":name}),
        )
    }

    fn kill_session(&self, session_id: &str) -> Result<()> {
        self.mutate(session_id, "session.destroy", json!({}))
    }

    fn kill_window(&self, window_id: &str) -> Result<()> {
        self.close_window(&self.window_session(window_id)?, window_id)
    }

    fn kill_pane(&self, pane_id: &str) -> Result<()> {
        let location = self.locate_pane(pane_id)?;
        self.close_block(&location.session_id, pane_id)
    }

    fn switch_client(&self, target: &str) -> Result<()> {
        if let Some(hint) = self.switch(target)? {
            eprintln!("{hint}");
        }
        Ok(())
    }
}

impl RexCli {
    // Return placeholder cleanup separately so same-session cleanup remains
    // unchanged while cross-session callers can stop before transferring.
    fn isolate(
        &self,
        pane: &str,
        source: &Current,
        before: &Session,
        name: Option<&str>,
    ) -> Result<(String, Result<()>)> {
        let session = &source.session_id;
        let new = self.create_window(session, name)?;
        let Some(placeholder) = new.block_ids.first() else {
            return Err(with_cleanup(
                anyhow::anyhow!("Rex did not create a placeholder block"),
                self.close_window(session, &new.window_id)
                    .context("could not clean up Rex move window"),
            ));
        };
        if let Err(err) = self.move_block(session, pane, placeholder) {
            // A failed/timed-out request might still have moved the pane.
            // Close only the placeholder, never a window that may contain it.
            let cleanup = self.close_block(session, placeholder);
            let restore = self.finish_move(before, &[&source.window_id, &new.window_id]);
            return Err(with_cleanup(with_cleanup(err, cleanup), restore));
        }
        let remove = self.close_block(session, placeholder).or_else(|err| {
            self.close_block(session, placeholder)
                .map_err(|retry| with_cleanup(err, Err(retry)))
        });
        Ok((new.window_id, remove))
    }

    fn transfer(&self, source: &Current, dst: &str, window: &str) -> Result<()> {
        self.mutate(&source.session_id, "session.transfer_window",
            json!({"session_id":source.session_id,"window_id":window,"to_session_id":dst,"focus":false}))
    }

    fn isolate_for_transfer(
        &self,
        pane: &str,
        source: &Current,
        before: &Session,
        name: Option<&str>,
    ) -> Result<String> {
        let (window, remove) = self.isolate(pane, source, before, name)?;
        if let Err(err) = remove {
            return Err(with_cleanup(
                err.context(format!("Rex move left pane in window {window}")),
                self.finish_move(before, &[&source.window_id]),
            ));
        }
        Ok(window)
    }

    fn move_to_session(
        &self,
        source: &Current,
        dst: &str,
        name: Option<&str>,
    ) -> std::result::Result<String, MoveFailure> {
        let (before_src, before_dst, window) = (|| -> Result<_> {
            ensure!(self.supports(RexFeature::TransferWindow), CROSS_SESSION);
            let before_src = self.session_view(&source.session_id)?;
            let before_dst = self.session_view(dst)?;
            let window = self.isolate_for_transfer(&source.pane_id, source, &before_src, name)?;
            Ok((before_src, before_dst, window))
        })()
        .map_err(MoveFailure::BeforeTransfer)?;
        let transfer = self
            .transfer(source, dst, &window)
            .with_context(|| format!("Rex transfer failed; pane may remain in window {window}"));
        let cleanup = self.finish_move(&before_src, &[&source.window_id]);
        if let Err(error) = transfer {
            return Err(MoveFailure::TransferFailed {
                window,
                error: with_cleanup(error, cleanup),
            });
        }
        let restore = if before_dst.windows.iter().any(|window| window.active) {
            self.session_view(dst)
                .and_then(|after| self.restore_focus(&before_dst, &after))
        } else {
            Ok(())
        };
        combine(cleanup, restore).map_err(|error| MoveFailure::AfterTransfer {
            window: window.clone(),
            error,
        })?;
        Ok(window)
    }

    fn float_block(&self, session: &str, pane: &str, floating: &FloatingPaneConfig) -> Result<()> {
        self.mutate(
            session,
            "session.float_block",
            json!({"block_id":pane,"bounds":bounds(floating)}),
        )
    }

    fn float_across_sessions(
        &self,
        pane: &str,
        source: &Current,
        dst: &str,
        window_id: &str,
        floating: &FloatingPaneConfig,
    ) -> Result<()> {
        ensure!(self.supports(RexFeature::TransferWindow), CROSS_SESSION);
        let before_dst = self.session_view(dst)?;
        let anchor = tiled_anchor(&before_dst, window_id)?;
        let before_src = self.session_view(&source.session_id)?;
        let tmp = self.isolate_for_transfer(pane, source, &before_src, None)?;
        if let Err(err) = self.transfer(source, dst, &tmp) {
            return Err(with_cleanup(
                err.context(format!(
                    "Rex transfer failed; pane may remain in window {tmp}"
                )),
                self.finish_move(&before_src, &[&source.window_id]),
            ));
        }
        let operation = self
            .move_block(dst, pane, &anchor.id)
            .with_context(|| format!("Rex move failed; pane may remain in window {tmp}"))
            .and_then(|()| self.float_block(dst, pane, floating));
        let source_cleanup = self.finish_move(&before_src, &[&source.window_id]);
        let dst_cleanup = self.finish_move(&before_dst, &[&tmp]);
        combine(combine(operation, source_cleanup), dst_cleanup)
    }
}

enum MoveFailure {
    BeforeTransfer(anyhow::Error),
    TransferFailed {
        window: String,
        error: anyhow::Error,
    },
    AfterTransfer {
        window: String,
        error: anyhow::Error,
    },
}

impl MoveFailure {
    fn into_error(self) -> anyhow::Error {
        match self {
            Self::BeforeTransfer(error)
            | Self::TransferFailed { error, .. }
            | Self::AfterTransfer { error, .. } => error,
        }
    }
}

fn tiled_anchor<'a>(session: &'a Session, window_id: &str) -> Result<&'a Pane> {
    let window = session
        .windows
        .iter()
        .find(|window| window.id == window_id)
        .with_context(|| format!("window not found: {window_id}"))?;
    window
        .panes
        .iter()
        .find(|pane| pane.active && !pane.floating)
        .or_else(|| window.panes.iter().find(|pane| !pane.floating))
        .context("Rex target window has no tiled block")
}

fn with_cleanup(err: anyhow::Error, cleanup: Result<()>) -> anyhow::Error {
    match cleanup {
        Ok(()) => err,
        Err(cleanup) => anyhow::anyhow!("{err:#}; Rex move cleanup failed: {cleanup:#}"),
    }
}

fn visible_rows(content: &str, rows: usize, partial: bool) -> String {
    let normalized = content.replace("\r\n", "\n");
    let content = if partial {
        normalized.split_once('\n').map_or("", |(_, tail)| tail)
    } else {
        &normalized
    };
    if rows == 0 {
        return content.to_owned();
    }

    // Don't count a final newline as a row, but retain it in the returned slice.
    let start = content
        .strip_suffix('\n')
        .unwrap_or(content)
        .rmatch_indices('\n')
        .nth(rows - 1)
        .map_or(0, |(i, _)| i + 1);
    content[start..].to_owned()
}

fn combine(operation: Result<()>, cleanup: Result<()>) -> Result<()> {
    match operation {
        Ok(()) => cleanup,
        Err(err) => Err(with_cleanup(err, cleanup)),
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::*;
    use crate::rex::{FixtureCall, FixtureRunner};

    const WHOAMI: &[&str] = &["--autostart=false", "--timeout", "5s", "whoami", "--json"];

    #[test]
    fn revision_features_require_known_revision_37() {
        let client = RexCli::with_runner(None, None, FixtureRunner::default());
        for (revision, expected) in [(None, false), (Some(36), false), (Some(37), true)] {
            client.snapshot_cache.borrow_mut().api_revision = revision;
            assert_eq!(client.supports(RexFeature::VisibleScreenCapture), expected);
            assert_eq!(client.cross_session_moves(), expected);
        }
    }

    #[test]
    fn transfer_fixtures_parse_and_errors_surface_verbatim() {
        #[derive(Deserialize)]
        struct Transferred {
            revision: u32,
            to_revision: u32,
        }
        let transfer: Transferred =
            serde_json::from_str(include_str!("fixtures/api_transfer_window.json")).unwrap();
        assert_eq!((transfer.revision, transfer.to_revision), (6, 3));
        let created: Created =
            serde_json::from_str(include_str!("fixtures/api_create_empty.json")).unwrap();
        assert_eq!(
            created.session_id,
            "session:00000000-0000-7000-8000-000000000061"
        );
        for stderr in [
            include_str!("fixtures/api_transfer_window_same_session.txt"),
            include_str!("fixtures/api_transfer_window_session_not_found.txt"),
            include_str!("fixtures/api_transfer_window_window_not_found.txt"),
        ] {
            let runner = FixtureRunner::default();
            runner.reply(WHOAMI, Err(RunnerError::Exit(stderr.into())));
            let client = RexCli::with_runner(None, None, runner);
            assert_eq!(
                client
                    .run(&["whoami", "--json"], &[])
                    .unwrap_err()
                    .to_string(),
                stderr.trim()
            );
        }
    }

    #[test]
    fn check_api_revision_accepts_supported_server() {
        let runner = FixtureRunner::default();
        let server = "unix:///tmp/pane-mux-fixture.sock";
        let args = [
            "--autostart=false",
            "--timeout",
            "5s",
            "-S",
            server,
            "whoami",
            "--json",
        ];
        runner.reply(
            &args,
            Ok(r#"{"api_revision":18,"endpoint":"unix:///tmp/rex-test/server.sock"}"#.into()),
        );
        runner.reply(&args, Ok(r#"{"api_revision": 19}"#.into()));
        let client = RexCli::with_runner(Some(server.into()), None, runner.clone());
        client.check_api_revision().unwrap();
        client.check_api_revision().unwrap();
        assert_eq!(
            runner.calls(),
            vec![
                FixtureCall {
                    args: args.map(String::from).into(),
                    env_remove: vec![],
                };
                2
            ]
        );
    }

    #[test]
    fn check_api_revision_rejects_old_server() {
        let runner = FixtureRunner::default();
        runner.reply(WHOAMI, Ok(r#"{"api_revision":17}"#.into()));
        let client = RexCli::with_runner(None, None, runner);
        assert_eq!(
            client.check_api_revision().unwrap_err().to_string(),
            "Rex too old: pane-mux needs API revision 18 or newer (found 17)"
        );
    }

    #[test]
    fn maps_runner_errors() {
        let unreachable = include_str!("fixtures/core_unreachable.txt");
        for (input, expected) in [
            (
                RunnerError::Timeout(Duration::from_secs(6)),
                "rex timed out after 6s".into(),
            ),
            (
                RunnerError::Spawn(io::Error::from(ErrorKind::NotFound)),
                "`rex` command not found on PATH".into(),
            ),
            (
                RunnerError::Spawn(io::Error::from(ErrorKind::PermissionDenied)),
                "could not run `rex`".into(),
            ),
            (
                RunnerError::Exit(unreachable.into()),
                format!("Rex server unreachable: {}", unreachable.trim()),
            ),
            (
                RunnerError::Exit("  Error: session not found\n".into()),
                "Error: session not found".into(),
            ),
        ] {
            let runner = FixtureRunner::default();
            runner.reply(WHOAMI, Err(input));
            let client = RexCli::with_runner(None, None, runner);
            assert_eq!(
                client.check_api_revision().unwrap_err().to_string(),
                expected
            );
        }
    }

    #[test]
    fn forwards_environment_removals() {
        let runner = FixtureRunner::default();
        let args = [
            "--autostart=false",
            "--timeout",
            "5s",
            "do",
            "-e",
            "return 1",
        ];
        runner.reply(&args, Ok("1\n".into()));
        let client = RexCli::with_runner(None, None, runner.clone());
        assert_eq!(
            client
                .run(&args[3..], &["REX_SESSION", "REX_BLOCK"])
                .unwrap(),
            "1\n"
        );
        assert_eq!(
            runner.calls(),
            [FixtureCall {
                args: args.map(String::from).into(),
                env_remove: vec!["REX_SESSION".into(), "REX_BLOCK".into()],
            }]
        );
    }

    #[test]
    fn history_is_read_once_across_refreshes_and_updated_after_switch() {
        let temp = crate::rex::tests::TempPath::new();
        let path = temp.0.clone();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, br#"{"server":["s","t"]}"#).unwrap();
        let runner = FixtureRunner::default();
        let client = RexCli::with_runner(Some("server".into()), None, runner.clone())
            .with_history_path(path.clone())
            .with_app_client("app".into());
        let snapshot = r#"{"sessions":[{"session_id":"s"},{"session_id":"t"}]}"#;
        let args = [
            "--autostart=false",
            "--timeout",
            "5s",
            "-S",
            "server",
            "do",
            "-e",
            SCRIPT,
            "--json",
        ];
        for _ in 0..4 {
            runner.reply(&args, Ok(snapshot.into()));
        }
        let rank = |tree: Tree| {
            tree.sessions
                .iter()
                .map(|s| s.last_attached)
                .collect::<Vec<_>>()
        };
        assert_eq!(rank(client.tree().unwrap()), [2, 1]);
        std::fs::write(&path, br#"{"server":["t","s"],"other":["keep"]}"#).unwrap();
        assert_eq!(rank(client.tree().unwrap()), [2, 1]);
        assert_eq!(rank(client.tree().unwrap()), [2, 1]);
        assert_eq!(client.history_cache.borrow().reads, 1);
        runner.reply(
            &[
                "--autostart=false",
                "--timeout",
                "5s",
                "-S",
                "server",
                "-C",
                "app",
                "do",
                "session.select",
                "session_id=t",
                "--json",
            ],
            Ok("null".into()),
        );
        client.switch("t").unwrap();
        assert_eq!(rank(client.tree().unwrap()), [1, 2]);
        assert_eq!(client.history_cache.borrow().reads, 1);
        let stored: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(stored["other"], json!(["keep"]));
    }

    #[test]
    fn client_context_comes_from_nonblank_block() {
        for (block, expected) in [
            (None, None),
            (Some(""), None),
            (Some(" \t"), None),
            (Some("block:abc"), Some("block:abc")),
        ] {
            let client = RexCli::new(None, block.map(String::from));
            assert_eq!(client.in_client(), expected.is_some());
            assert_eq!(client.suppressed_pane().as_deref(), expected);
        }
    }
}
