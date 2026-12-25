//! Persistent Rex agent dashboard TUI command.

use std::{
    collections::HashMap,
    io::Write,
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::Result;
use crossterm::event::{self, Event};

use crate::{
    commands::Outcome,
    dashboard::{
        agents::AgentTracker,
        sprites::{KittySpriteBank, SpriteChoices},
        state::{DashboardAction, DashboardState, JumpRequest},
        terminal,
        types::AgentInfo,
        ui,
        usage::{Provider, ProviderSnapshot, UsageCache, fetch_provider},
    },
    rex::RexCli,
};

enum WorkerEvent {
    Agents(Vec<AgentInfo>),
    Usage(Vec<ProviderSnapshot>),
    Status(String),
}

enum PollCmd {
    Jump(JumpRequest),
    Shutdown,
}

enum UsageCmd {
    Refresh { manual: bool },
    Shutdown,
}

fn now_epoch() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Run the persistent Rex agent dashboard TUI.
pub fn run(rex: &RexCli) -> Result<Outcome> {
    let mut session = terminal::setup()?;
    let (event_tx, event_rx) = mpsc::channel::<WorkerEvent>();
    let (poll_tx, poll_rx) = mpsc::channel::<PollCmd>();
    let (usage_tx, usage_rx) = mpsc::channel::<UsageCmd>();

    let poll_cfg = rex.worker_config();
    let poll_event_tx = event_tx.clone();
    let poll_handle = thread::Builder::new()
        .name("agent-poller".into())
        .spawn(move || {
            let poll_rex = RexCli::from_worker_config(poll_cfg);
            agent_poller_loop(poll_rex, poll_rx, poll_event_tx);
        })?;

    let usage_event_tx = event_tx;
    let usage_handle = thread::Builder::new()
        .name("usage-worker".into())
        .spawn(move || usage_worker_loop(usage_rx, usage_event_tx))?;

    let result = run_ui_loop(&mut session.terminal, &event_rx, &poll_tx, &usage_tx);

    let _ = poll_tx.send(PollCmd::Shutdown);
    let _ = usage_tx.send(UsageCmd::Shutdown);
    drop(session);
    // Workers exit cleanly on shutdown; don't block terminal teardown if a subprocess is mid-flight.
    drop(poll_handle);
    drop(usage_handle);

    result
}

fn agent_poller_loop(rex: RexCli, cmd_rx: Receiver<PollCmd>, tx: Sender<WorkerEvent>) {
    let mut tracker = AgentTracker::default();
    loop {
        match rex.agent_snapshot() {
            Ok(snapshot) => {
                let agents = tracker.update(&snapshot);
                if tx.send(WorkerEvent::Agents(agents)).is_err() {
                    break;
                }
            }
            Err(err) => {
                if tx
                    .send(WorkerEvent::Status(format!("Rex poll error: {err:#}")))
                    .is_err()
                {
                    break;
                }
            }
        }
        let deadline = std::time::Instant::now() + rex.agent_poll_interval();
        loop {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() {
                break;
            }
            match cmd_rx.recv_timeout(remaining) {
                Ok(PollCmd::Jump(req)) => {
                    let (status, toggled_quick_terminal) = perform_jump(&rex, &req);
                    if tx.send(WorkerEvent::Status(status)).is_err() {
                        return;
                    }
                    if toggled_quick_terminal && !drop_queued_jumps(&cmd_rx) {
                        return;
                    }
                }
                Ok(PollCmd::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Err(mpsc::RecvTimeoutError::Timeout) => break,
            }
        }
    }
}

/// Discard jumps queued by repeated presses, which would toggle the Quick Terminal back.
/// Returns `false` if the poller should stop.
fn drop_queued_jumps(cmd_rx: &Receiver<PollCmd>) -> bool {
    loop {
        match cmd_rx.try_recv() {
            Ok(PollCmd::Jump(_)) => {}
            Ok(PollCmd::Shutdown) | Err(mpsc::TryRecvError::Disconnected) => return false,
            Err(mpsc::TryRecvError::Empty) => return true,
        }
    }
}

fn usage_worker_loop(cmd_rx: Receiver<UsageCmd>, tx: Sender<WorkerEvent>) {
    let cache = UsageCache::with_dir(UsageCache::default_dir());
    let mut manual = false;
    loop {
        let snapshots: Vec<ProviderSnapshot> = Provider::ALL
            .into_iter()
            .map(|provider| {
                cache.refresh_provider(provider, now_epoch(), manual, || fetch_provider(provider))
            })
            .collect();
        if tx.send(WorkerEvent::Usage(snapshots)).is_err() {
            break;
        }
        match cmd_rx.recv_timeout(Duration::from_secs(60)) {
            Ok(UsageCmd::Refresh { manual: is_manual }) => manual = is_manual,
            Ok(UsageCmd::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => manual = false,
        }
    }
}

fn run_ui_loop(
    terminal: &mut terminal::Term,
    event_rx: &Receiver<WorkerEvent>,
    poll_tx: &Sender<PollCmd>,
    usage_tx: &Sender<UsageCmd>,
) -> Result<Outcome> {
    let mut state = DashboardState::new();
    let mut choices = SpriteChoices::default();
    let mut sprite_bank = KittySpriteBank::new();
    let mut sprite_ids = HashMap::new();
    let mut graphics_out = terminal::output()?;
    let mut dirty = true;
    let mut had_status = false;
    let mut had_quit_warning = false;

    loop {
        while let Ok(msg) = event_rx.try_recv() {
            match msg {
                WorkerEvent::Agents(agents) => {
                    choices.update(&agents);
                    state.set_agents(agents);
                }
                WorkerEvent::Usage(snapshots) => state.set_usage(snapshots),
                WorkerEvent::Status(text) => state.set_status(text),
            }
            dirty = true;
        }

        let has_status = state.active_status().is_some();
        if had_status && !has_status {
            dirty = true;
        }
        had_status = has_status;

        let has_quit_warning = state.quit_armed();
        if had_quit_warning && !has_quit_warning {
            dirty = true;
        }
        had_quit_warning = has_quit_warning;

        if dirty {
            if let Err(err) = upload_visible_sprites(
                &state,
                &choices,
                &mut sprite_bank,
                &mut sprite_ids,
                &mut *graphics_out,
            ) {
                state.set_status(format!("Sprite upload error: {err:#}"));
                had_status = true;
            }
            let now = now_epoch();
            terminal.draw(|frame| ui::render(frame, &mut state, Some(&sprite_ids), now))?;
            dirty = false;
        }

        let viewport_rows = usize::from(terminal.size()?.height.saturating_sub(2));
        if event::poll(Duration::from_millis(50))? {
            let action = match event::read()? {
                Event::Key(key) => {
                    dirty = true;
                    state.handle_key(key, viewport_rows)
                }
                Event::Mouse(mouse) => {
                    let act = state.handle_mouse(mouse);
                    if !matches!(mouse.kind, event::MouseEventKind::Moved) {
                        dirty = true;
                    }
                    act
                }
                Event::Resize(_, _) => {
                    dirty = true;
                    DashboardAction::None
                }
                _ => DashboardAction::None,
            };
            match action {
                DashboardAction::None => {}
                DashboardAction::Quit => return Ok(Outcome::Done),
                DashboardAction::ManualUsageRefresh => {
                    let _ = usage_tx.send(UsageCmd::Refresh { manual: true });
                    state.set_status("Refreshing usage...");
                    dirty = true;
                }
                DashboardAction::Jump(req) => {
                    let _ = poll_tx.send(PollCmd::Jump(req));
                    state.set_status("Jumping to pane...");
                    dirty = true;
                }
            }
        }
    }
}

fn upload_visible_sprites(
    state: &DashboardState,
    choices: &SpriteChoices,
    bank: &mut KittySpriteBank,
    sprite_ids: &mut HashMap<String, u32>,
    writer: &mut dyn Write,
) -> Result<()> {
    sprite_ids.clear();
    for group in &state.groups {
        for agent in &group.agents {
            let Some(variant) = choices.get(&agent.block_id) else {
                continue;
            };
            let id = bank.ensure_uploaded(variant, writer)?;
            sprite_ids.insert(agent.block_id.clone(), id);
        }
    }
    writer.flush()?;
    Ok(())
}

/// Returns the status to show and whether the jump toggled the Quick Terminal.
fn perform_jump(rex: &RexCli, req: &JumpRequest) -> (String, bool) {
    match rex.jump_to_block(
        &req.session_id,
        &req.session_label,
        &req.window_id,
        &req.block_id,
        req.minimized_layer_id.as_deref(),
    ) {
        Ok(jump) => (
            jump.hint.unwrap_or_else(|| {
                format!(
                    "Pane focused; tab switch requested for {}",
                    req.session_label
                )
            }),
            jump.toggled_quick_terminal,
        ),
        Err(err) => (format!("Jump failed: {err:#}"), false),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{
        dashboard::types::{AgentState, Harness},
        rex::{AGENT_SCRIPT, FixtureRunner, RunnerError},
    };

    fn reply(runner: &FixtureRunner, args: &[&str], result: Result<&str, &str>) {
        let full = [&["--autostart=false", "--timeout", "5s"][..], args].concat();
        runner.reply(
            &full,
            result
                .map(str::to_owned)
                .map_err(|s| RunnerError::Exit(s.into())),
        );
    }

    fn working_agent() -> AgentInfo {
        AgentInfo {
            block_id: "block:1".into(),
            session_id: "session:1".into(),
            session_label: "work".into(),
            session_order: 0,
            window_id: "window:1".into(),
            window_label: "dev".into(),
            window_order: 0,
            pane_label: "pi".into(),
            minimized_layer_id: None,
            harness: Harness::Pi,
            state: AgentState::Working,
            blocked_kind: None,
            status_msg: None,
            long_idle: false,
            model: None,
            thinking: None,
            context_percent: None,
            log_entries: Vec::new(),
        }
    }

    #[test]
    fn draws_only_on_entry_or_preference_change() {
        let mut choices = SpriteChoices::default();
        let mut agents = [working_agent(), working_agent()];
        agents[1].block_id = "other".into();
        choices.update_with(&agents, |_| 0);
        let first = choices.get("block:1").unwrap();
        agents.swap(0, 1);
        choices.update_with(&agents, |_| panic!("refresh rerolled"));
        agents[1].state = AgentState::Idle;
        choices.update_with(&agents, |n| {
            assert_eq!(n, 4);
            0
        });
        agents[1].long_idle = true;
        choices.update_with(&agents, |n| {
            assert_eq!(n, 2);
            0
        });
        let id = choices.get("block:1").unwrap().id;
        assert!(id.contains("sleep") || id.contains("lying-down"));
        agents[1].state = AgentState::Working;
        agents[1].long_idle = false;
        choices.update_with(&agents, |_| 1);
        assert_ne!(choices.get("block:1").unwrap().id, first.id);
        assert_eq!(choices.get("other").unwrap().id, first.id);
        agents[1].state = AgentState::Blocked;
        agents[1].blocked_kind = Some("auth".into());
        choices.update(&agents);
        assert!(choices.get("block:1").unwrap().id.ends_with("-locked"));
        agents[1].blocked_kind = Some("question".into());
        choices.update(&agents);
        assert!(choices.get("block:1").unwrap().id.contains("paused"));
        agents[1].blocked_kind = Some("permission".into());
        choices.update_with(&agents, |n| {
            assert_eq!(n, 2);
            1
        });
        assert!(choices.get("block:1").unwrap().id.ends_with("-roadblock"));
        agents[1].harness = Harness::Claude;
        choices.update(&agents);
        assert_eq!(choices.get("block:1").unwrap().harness, Harness::Claude);
        choices.update(&agents[..1]);
        assert!(choices.get("block:1").is_none());
        let mut draws = 0;
        choices.update_with(&agents, |_| {
            draws += 1;
            0
        });
        assert_eq!(draws, 1);
    }

    #[test]
    fn upload_visible_sprites_populates_ids_and_is_idempotent() {
        let mut state = DashboardState::new();
        let agents = vec![working_agent()];
        let mut choices = SpriteChoices::default();
        choices.update(&agents);
        state.set_agents(agents);

        let mut bank = KittySpriteBank::new();
        let mut ids = HashMap::new();
        let mut out = Vec::new();
        upload_visible_sprites(&state, &choices, &mut bank, &mut ids, &mut out).unwrap();
        assert_eq!(ids.get("block:1"), Some(&1));
        let first_len = out.len();
        assert!(first_len > 0);

        upload_visible_sprites(&state, &choices, &mut bank, &mut ids, &mut out).unwrap();
        assert_eq!(out.len(), first_len);
    }

    #[test]
    fn perform_jump_reports_missing_app_without_failing() {
        let runner = FixtureRunner::default();
        let params = json!({"block_id": "block:1"}).to_string();
        reply(
            &runner,
            &[
                "api",
                "call",
                "-s",
                "session:1",
                "session.focus_block",
                &params,
            ],
            Ok("{}"),
        );
        reply(
            &runner,
            &["client", "ls", "--json"],
            Ok(r#"{"clients":[]}"#),
        );
        let rex = RexCli::with_runner(None, None, runner);
        let req = JumpRequest {
            session_id: "session:1".into(),
            session_label: "work".into(),
            window_id: "window:1".into(),
            block_id: "block:1".into(),
            minimized_layer_id: None,
        };
        let (status, toggled) = perform_jump(&rex, &req);
        assert!(status.contains("no connected Rex app client"), "{status}");
        assert!(!toggled);
    }

    /// Run the poller in a session labelled `own_label` with two queued jumps and a shutdown.
    /// Returns the actions it sent to the Rex app.
    fn app_actions_for_two_queued_jumps(own_label: &str) -> Vec<String> {
        let runner = FixtureRunner::default();
        let snapshot = json!({"sessions": [{
            "session_id": "session:own",
            "label": own_label,
            "windows": [{
                "window_id": "window:own",
                "layers": [{"kind": "tiled", "blocks": [{"block_id": "block:own"}]}],
            }],
        }]})
        .to_string();
        // One snapshot only: polling again instead of shutting down would panic.
        reply(
            &runner,
            &["do", "-e", AGENT_SCRIPT, "--json"],
            Ok(&snapshot),
        );
        let params = json!({"block_id": "block:1"}).to_string();
        for _ in 0..2 {
            reply(
                &runner,
                &[
                    "api",
                    "call",
                    "-s",
                    "session:1",
                    "session.focus_block",
                    &params,
                ],
                Ok("{}"),
            );
            reply(
                &runner,
                &["-C", "app", "do", "client.quick_terminal.toggle", "--json"],
                Ok("null"),
            );
            reply(
                &runner,
                &[
                    "-C",
                    "app",
                    "do",
                    "session.select",
                    "session_id=session:1",
                    "window_id=window:1",
                    "--json",
                ],
                Ok("null"),
            );
        }
        let rex = RexCli::with_runner(None, Some("block:own".into()), runner.clone())
            .with_app_client("app".into());

        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (event_tx, _event_rx) = mpsc::channel();
        for _ in 0..2 {
            cmd_tx
                .send(PollCmd::Jump(JumpRequest {
                    session_id: "session:1".into(),
                    session_label: "work".into(),
                    window_id: "window:1".into(),
                    block_id: "block:1".into(),
                    minimized_layer_id: None,
                }))
                .unwrap();
        }
        cmd_tx.send(PollCmd::Shutdown).unwrap();
        agent_poller_loop(rex, cmd_rx, event_tx);

        runner
            .calls()
            .into_iter()
            .filter(|call| call.args[3] == "-C")
            .map(|call| call.args[6].clone())
            .collect()
    }

    #[test]
    fn quick_terminal_jump_drops_queued_jumps_but_honors_shutdown() {
        assert_eq!(
            app_actions_for_two_queued_jumps("quick-terminal"),
            ["client.quick_terminal.toggle", "session.select"]
        );
    }

    #[test]
    fn normal_jumps_are_not_dropped() {
        assert_eq!(
            app_actions_for_two_queued_jumps("work"),
            ["session.select", "session.select"]
        );
    }
}
