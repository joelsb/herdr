//! Fork contract tests: crate-internal proof that every feature in `FORK.md`
//! survives an upstream merge.
//!
//! Run `cargo nextest run fork_contract` to run exactly this set (plus the
//! sibling binary/CLI-driving set in `tests/fork_contract.rs`, which the same
//! prefix also selects). A red test here means a fork feature was lost in a
//! merge: go read the matching `FORK.md` section (`## F<n> - ...`) for what
//! the feature is, how it is supposed to work, and the replication hazard
//! that most likely caused the loss.
//!
//! Every test here, and in `tests/fork_contract.rs`, is named `fork_contract_*`.
//! Fork tests must never move back into an upstream-owned file (anything
//! upstream also has, e.g. `src/integration/tests.rs`, `src/detect/mod.rs`,
//! `src/terminal/state.rs`, `src/client/shell/tests/*`): upstream owns those
//! files, so a merge can delete a hunk inside one and silently take a fork
//! assertion with it. This file (wired in from `src/main.rs` with one line)
//! does not exist upstream, so a merge can only ever add to it, never delete
//! it out from under a fork feature.
//!
//! A handful of small visibility bumps (`pub(super)` -> `pub(crate)`, and a
//! few `#[cfg(test)] pub(crate) use` re-exports) were made in the product
//! modules this file reaches into, purely so these tests can see the items
//! they assert on from outside those modules. None of them change what the
//! product code does; each is commented at its site with why it exists.

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    /// FORK.md F4: `state_entered_at` must advance only on a real state
    /// transition, never on a repeated report of the same state, because
    /// screen detection re-reports the same state on every scan. If this goes
    /// red, the idle-staleness clock restarts on every detection tick and
    /// nothing ever crosses the stale threshold.
    #[test]
    fn fork_contract_state_entered_at_tracks_only_real_state_changes() {
        let mut terminal = crate::terminal::TerminalState::new(
            crate::terminal::TerminalId::alloc(),
            "/tmp".into(),
        );
        let t0 = Instant::now();

        terminal.set_detected_state_with_screen_signals_at(
            Some(crate::detect::Agent::Pi),
            crate::detect::AgentState::Idle,
            false,
            false,
            false,
            false,
            t0,
        );
        assert_eq!(terminal.state, crate::detect::AgentState::Idle);
        assert_eq!(terminal.state_entered_at(), t0);

        let later = t0 + Duration::from_secs(60);
        terminal.set_detected_state_with_screen_signals_at(
            Some(crate::detect::Agent::Pi),
            crate::detect::AgentState::Idle,
            false,
            false,
            false,
            false,
            later,
        );
        assert_eq!(
            terminal.state_entered_at(),
            t0,
            "a repeated report of the same state must not restart the clock"
        );

        let moved = t0 + Duration::from_secs(90);
        terminal.set_detected_state_with_screen_signals_at(
            Some(crate::detect::Agent::Pi),
            crate::detect::AgentState::Working,
            false,
            false,
            false,
            false,
            moved,
        );
        assert_eq!(terminal.state, crate::detect::AgentState::Working);
        assert_eq!(terminal.state_entered_at(), moved);
    }

    /// FORK.md F4: `mark_seen` must advance the look clock every time it is
    /// called, including a re-focus of an already-seen pane, or a pane the
    /// user keeps checking would still age into the parked bucket. If this
    /// goes red, glancing at a pane repeatedly stops resetting its "last
    /// looked at" time.
    #[test]
    fn fork_contract_mark_seen_advances_the_look_clock_every_time() {
        let mut pane = crate::pane::PaneState::new(crate::terminal::TerminalId::alloc());
        let t0 = Instant::now();

        pane.seen = false;
        pane.seen_at = t0;
        assert!(pane.mark_seen(t0 + Duration::from_secs(10)));
        assert!(pane.seen);
        assert_eq!(pane.seen_at, t0 + Duration::from_secs(10));

        assert!(!pane.mark_seen(t0 + Duration::from_secs(20)));
        assert_eq!(pane.seen_at, t0 + Duration::from_secs(20));
    }

    /// FORK.md F4: an unread result crossing the stale threshold raises the
    /// needs-attention notification exactly once per idle episode, and a pane
    /// the user has looked at never alerts on going parked (parking is
    /// deliberate). If this goes red, either a user gets spammed every timer
    /// tick for one stale pane, or a parked pane starts alerting.
    #[test]
    fn fork_contract_unread_result_alerts_once_when_stale_but_never_when_looked_at() {
        let mut state = crate::app::AppState::test_new();
        state
            .workspaces
            .push(crate::workspace::Workspace::test_new("a"));
        state.ensure_test_terminals();
        state.active = Some(0);
        state.idle_stale_after = Duration::from_secs(300);
        let pane_id = *state.workspaces[0].panes.keys().next().unwrap();
        let terminal_id = state.workspaces[0].panes[&pane_id]
            .attached_terminal_id
            .clone();

        let t0 = Instant::now();
        state
            .terminals
            .get_mut(&terminal_id)
            .expect("terminal")
            .set_detected_state_with_screen_signals_at(
                Some(crate::detect::Agent::Pi),
                crate::detect::AgentState::Idle,
                false,
                false,
                false,
                false,
                t0,
            );

        // Unseen and off the active tab, which is what "you have not looked" is.
        state.active = None;
        state.workspaces[0]
            .panes
            .get_mut(&pane_id)
            .expect("pane")
            .seen = false;

        let crossed = t0 + Duration::from_secs(300);
        let first = state.alert_stale_unread_panes_at(crossed);
        assert_eq!(first.len(), 1, "crossing the threshold must alert once");

        let later = crossed + Duration::from_secs(60);
        assert!(
            state.alert_stale_unread_panes_at(later).is_empty(),
            "the same idle episode must not alert twice"
        );

        // A pane the user has looked at must never alert on going parked.
        state.workspaces[0]
            .panes
            .get_mut(&pane_id)
            .expect("pane")
            .mark_seen(later);
        let parked = later + Duration::from_secs(300);
        assert!(
            state.alert_stale_unread_panes_at(parked).is_empty(),
            "parking is deliberate and must stay silent"
        );
    }

    /// FORK.md F4 / JSB-17: the idle-age deadline is the moment the server
    /// loop must next wake, so it must never lie in the past. Before the fix,
    /// one idle pane that had already crossed the threshold kept the deadline
    /// at that crossing forever: every loop pass saw it due, repainted,
    /// recomputed the same past instant, and the server main thread never
    /// slept (observed 2026-09-28 on Joel's Mac: 99.5% of a core, main thread
    /// busy in 4115 of 4116 samples under `repaint_due_idle_age`).
    #[test]
    fn fork_contract_idle_age_deadline_never_lies_in_the_past() {
        let mut state = crate::app::AppState::test_new();
        state
            .workspaces
            .push(crate::workspace::Workspace::test_new("a"));
        state.ensure_test_terminals();
        state.idle_stale_after = Duration::from_secs(300);
        let pane_id = *state.workspaces[0].panes.keys().next().unwrap();
        let terminal_id = state.workspaces[0].panes[&pane_id]
            .attached_terminal_id
            .clone();
        let long_ago = Instant::now()
            .checked_sub(Duration::from_secs(400))
            .expect("uptime longer than 400s");
        state
            .terminals
            .get_mut(&terminal_id)
            .expect("terminal")
            .set_detected_state_with_screen_signals_at(
                Some(crate::detect::Agent::Pi),
                crate::detect::AgentState::Idle,
                false,
                false,
                false,
                false,
                long_ago,
            );
        state.workspaces[0]
            .panes
            .get_mut(&pane_id)
            .expect("pane")
            .seen = false;

        let deadline = state.next_idle_age_expiry();
        let now = Instant::now();
        assert!(
            deadline.is_none_or(|deadline| deadline > now),
            "a crossing that already happened must not be the next wake-up, or the loop spins: deadline {deadline:?}, now {now:?}"
        );
    }

    // -----------------------------------------------------------------
    // FORK.md F4 - idle aging visible: the four buckets render distinct
    // glyphs and labels in the drawn agent row
    // -----------------------------------------------------------------

    /// FORK.md F4: the four idle buckets (FreshUnseen/StaleUnseen/FreshSeen/
    /// ParkedSeen) must render distinct glyphs, driven by the age that
    /// arrives on the client snapshot's `state_age_seconds` - not by calling
    /// the classification function directly, but by reading the actual drawn
    /// row from `agent_sidebar::render_agent_row`. If this goes red, either
    /// the age never reached the client snapshot again, or the draw site
    /// stopped consulting it, and every idle pane looks identical regardless
    /// of how long it has been sitting.
    #[test]
    fn fork_contract_idle_age_glyph_renders_from_wire_state_age_seconds() {
        use ratatui::buffer::Buffer;
        use ratatui::layout::Rect;

        let mut config = crate::config::Config::default();
        config.ui.status_indicators = crate::config::StatusIndicatorStyle::Symbols;
        config.ui.idle_stale_after_seconds = 300;
        let shell_config = crate::client::shell::ClientShellConfig::from_config(&config);

        let icon_for = |status: crate::api::schema::AgentStatus, idle_age_seconds: u64| {
            let row = crate::client::shell::AgentRow {
                pane_id: "pane_1".into(),
                status,
                focused: false,
                rows: Vec::new(),
                nested: false,
                last_child: false,
                idle_age_seconds: Some(idle_age_seconds),
            };
            let rect = Rect::new(0, 0, 10, 1);
            let mut buffer = Buffer::empty(rect);
            crate::client::shell::render_agent_row(&mut buffer, rect, &row, &shell_config);
            // Indent for a top-level, non-nested row is one space, so the icon
            // is the second cell.
            buffer.cell((1, 0)).expect("icon cell").symbol().to_owned()
        };

        use crate::api::schema::AgentStatus;
        assert_eq!(
            icon_for(AgentStatus::Done, 10),
            "✓",
            "fresh unseen (done) should keep its glyph"
        );
        assert_eq!(
            icon_for(AgentStatus::Done, 3_600),
            "!",
            "stale unseen should get the distinct stale glyph"
        );
        assert_eq!(
            icon_for(AgentStatus::Idle, 10),
            "○",
            "fresh seen (idle) should keep its glyph"
        );
        assert_eq!(
            icon_for(AgentStatus::Idle, 3_600),
            "◌",
            "parked seen should get the distinct parked glyph"
        );
    }

    /// FORK.md F4, review must-fix #1: a *seen* pane must age from the look
    /// clock (`pane.seen_at`), not the state clock
    /// (`terminal.state_entered_at()`), the same two-clock rule
    /// `crate::workspace::pane_aged_from` already uses for the server-side
    /// stale/parked alert. Drives a real `App`: a real hook report (the same
    /// `AppEvent::HookStateReported` the API layer emits for
    /// `pane.report_agent`), a real sleep so the state clock actually ages,
    /// then a real look (`focus_pane_in_workspace` + `mark_active_tab_seen`,
    /// the same two calls `pane.focus` makes) - not a hand-set age on a
    /// synthetic row. If this goes red, a pane the user just looked at draws
    /// the parked glyph instead of idle, disagreeing with the server-side
    /// alert about the same pane.
    #[test]
    fn fork_contract_pane_reports_idle_age_seconds_from_the_look_clock() {
        let (_api_tx, api_rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = crate::app::App::new(
            &crate::config::Config::default(),
            crate::app::AppPolicy::TEST,
            None,
            api_rx,
            crate::api::EventHub::default(),
        );
        app.state
            .workspaces
            .push(crate::workspace::Workspace::test_new("fork-idle-age"));
        app.state.ensure_test_terminals();

        let pane_id = *app.state.workspaces[0]
            .panes
            .keys()
            .next()
            .expect("a fresh workspace has a pane");

        // No workspace active yet, i.e. "you have not looked": otherwise the
        // active-tab heuristic treats the incoming report as already seen.
        app.state.active = None;

        // Real report: exactly the event `handle_pane_report_agent` emits
        // for a live `pane.report_agent` call. Working then idle is a real
        // completion transition (`is_background_completion_transition`),
        // which is what actually clears `pane.seen` - reporting idle alone
        // from the pane's default `seen: true` would prove nothing.
        app.handle_internal_event(crate::events::AppEvent::HookStateReported {
            pane_id,
            source: "herdr:fork-contract-test".into(),
            agent_label: "fork-contract-agent".into(),
            state: crate::detect::AgentState::Working,
            message: None,
            seq: None,
            session_ref: None,
        });
        app.handle_internal_event(crate::events::AppEvent::HookStateReported {
            pane_id,
            source: "herdr:fork-contract-test".into(),
            agent_label: "fork-contract-agent".into(),
            state: crate::detect::AgentState::Idle,
            message: None,
            seq: None,
            session_ref: None,
        });

        std::thread::sleep(Duration::from_millis(1200));

        let unseen = app.agent_info(0, pane_id).expect("agent info exists");
        assert_eq!(
            unseen.agent_status,
            crate::api::schema::AgentStatus::Done,
            "a freshly reported idle pane nobody has looked at is unseen"
        );
        let unseen_age = unseen
            .idle_age_seconds
            .expect("idle_age_seconds must be reported once an agent state exists");
        assert!(
            unseen_age >= 1,
            "an unseen pane must age from the result clock: got {unseen_age}"
        );

        // Real look: the exact state mutation `pane.focus` performs.
        app.state.focus_pane_in_workspace(0, pane_id);
        app.state.mark_active_tab_seen();

        let seen = app.agent_info(0, pane_id).expect("agent info exists");
        assert_eq!(
            seen.agent_status,
            crate::api::schema::AgentStatus::Idle,
            "focusing the pane must mark it seen"
        );
        let seen_age = seen
            .idle_age_seconds
            .expect("idle_age_seconds must be reported once an agent state exists");
        assert_eq!(
            seen_age, 0,
            "a pane just looked at must age from the look clock, not the stale result clock: got {seen_age}"
        );

        // The drawn glyph must actually differ, fed the real ages above, not
        // hand-set numbers: the unseen pane is stale, the just-looked-at
        // pane is fresh.
        let mut config = crate::config::Config::default();
        config.ui.status_indicators = crate::config::StatusIndicatorStyle::Symbols;
        config.ui.idle_stale_after_seconds = 1;
        let shell_config = crate::client::shell::ClientShellConfig::from_config(&config);

        let icon_for = |status: crate::api::schema::AgentStatus, idle_age_seconds: Option<u64>| {
            let row = crate::client::shell::AgentRow {
                pane_id: "pane_1".into(),
                status,
                focused: false,
                rows: Vec::new(),
                nested: false,
                last_child: false,
                idle_age_seconds,
            };
            let rect = ratatui::layout::Rect::new(0, 0, 10, 1);
            let mut buffer = ratatui::buffer::Buffer::empty(rect);
            crate::client::shell::render_agent_row(&mut buffer, rect, &row, &shell_config);
            buffer.cell((1, 0)).expect("icon cell").symbol().to_owned()
        };

        let unseen_glyph = icon_for(unseen.agent_status, unseen.idle_age_seconds);
        let seen_glyph = icon_for(seen.agent_status, seen.idle_age_seconds);
        assert_eq!(
            unseen_glyph, "!",
            "the unseen stale pane must draw the stale glyph"
        );
        assert_eq!(
            seen_glyph, "○",
            "the just-looked-at pane must draw the fresh glyph, not the parked glyph the bug drew before the fix"
        );
        assert_ne!(
            unseen_glyph, seen_glyph,
            "an unseen stale pane and a seen-then-aged pane must draw different glyphs"
        );
    }

    // -----------------------------------------------------------------
    // FORK.md F5 - agents above spaces, subagent nesting
    // -----------------------------------------------------------------

    /// FORK.md F5: a pane that reports `parent_pane` renders indented under
    /// that pane in the drawn agent rows, and a missing or cyclic parent
    /// degrades to a flat row rather than a broken one. This drives the real
    /// composed frame (`ClientShellState::compose`), not the ordering
    /// function alone, because this exact feature was computed correctly but
    /// rendered flat for weeks after the v0.9.0 port - the failure mode this
    /// port exists to catch. If this goes red, subagent panes scatter as
    /// siblings again.
    #[test]
    fn fork_contract_subagent_panes_render_indented_under_their_parent() {
        use crate::protocol::{
            ClientShellAgent, ClientShellPane, ClientShellSnapshot, ClientShellTab,
            ClientShellWorkspace,
        };

        let mut snapshot = ClientShellSnapshot {
            boot_id: "boot-1".into(),
            revision: 1,
            config_diagnostic: None,
            product_announcement: None,
            update_available: None,
            update_install_command: "herdr update".into(),
            server_keybindings_toml: None,
            latest_release_notes_available: false,
            integration_updates_available: false,
            worktree_directory: "/tmp/herdr-worktrees".into(),
            release_notes: None,
            focused_workspace_id: Some("ws_1".into()),
            focused_tab_id: Some("tab_1".into()),
            focused_pane_id: Some("pane_1".into()),
            tab_bar_right: Vec::new(),
            tab_bar_right_separator: " ".into(),
            agent_view_label: None,
            agent_order: Vec::new(),
            workspaces: vec![ClientShellWorkspace {
                workspace_id: "ws_1".into(),
                active_tab_id: "tab_1".into(),
                new_workspace_cwd: "/repo".into(),
                number: 1,
                label: "client-shell".into(),
                custom_label: false,
                branch: Some("main".into()),
                git_ahead_behind: None,
                tokens: Vec::new(),
                worktree: None,
                focused: true,
                agent_status: crate::api::schema::AgentStatus::Idle,
            }],
            tabs: vec![ClientShellTab {
                tab_id: "tab_1".into(),
                workspace_id: "ws_1".into(),
                number: 1,
                label: "1".into(),
                custom_label: false,
                zoomed: false,
                focused: true,
                agent_status: crate::api::schema::AgentStatus::Idle,
            }],
            panes: vec![ClientShellPane {
                pane_id: "pane_1".into(),
                workspace_id: "ws_1".into(),
                tab_id: "tab_1".into(),
                label: None,
                cwd: Some("/repo".into()),
                foreground_cwd: Some("/repo".into()),
                focused: true,
                right_click_passthrough: false,
            }],
            agents: Vec::new(),
            commands: Vec::new(),
        };
        for pane_id in ["pane_2", "pane_3"] {
            let mut pane = snapshot.panes[0].clone();
            pane.pane_id = pane_id.into();
            pane.focused = false;
            snapshot.panes.push(pane);
        }
        let agent = |pane_id: &str, name: &str, seq: u64, parent: Option<&str>| ClientShellAgent {
            pane_id: pane_id.into(),
            workspace_id: "ws_1".into(),
            tab_id: "tab_1".into(),
            name: Some(name.into()),
            display_agent: None,
            agent: Some("pi".into()),
            title: None,
            terminal_title: None,
            terminal_title_stripped: None,
            agent_status: crate::api::schema::AgentStatus::Idle,
            state_change_seq: seq,
            state_labels: Vec::new(),
            tokens: parent
                .map(|parent| vec![("parent_pane".into(), parent.into())])
                .unwrap_or_default(),
            state_age_seconds: None,
            idle_age_seconds: None,
            focused: pane_id == "pane_1",
        };
        // The children sort ahead of the parent on their own, so a passing
        // run proves the nesting pass reordered them rather than the sort
        // agreeing by coincidence.
        snapshot.agents = vec![
            agent("pane_3", "child-b", 50, Some("pane_1")),
            agent("pane_1", "parent", 30, None),
            agent("pane_2", "child-a", 40, Some("pane_1")),
        ];

        let mut config = crate::config::Config::default();
        config.ui.agent_panel_sort = crate::config::AgentPanelSortConfig::Priority;
        config.ui.sidebar.agents.rows = vec![vec![crate::config::AgentSidebarToken::Agent]];
        let mut state = crate::client::shell::ClientShellState::new(
            crate::client::shell::ClientShellConfig::from_config(&config),
        );
        state.set_snapshot(Box::new(snapshot));

        let surface_buffer = ratatui::buffer::Buffer::with_lines(["LIVE", "PANE"]);
        state.set_pane_surface(crate::protocol::PaneSurfaceFrame {
            boot_id: "boot-1".into(),
            projection_revision: 1,
            surface_revision: 1,
            frame: crate::protocol::FrameData::from_ratatui_buffer_with_hyperlinks(
                &surface_buffer,
                Some(crate::protocol::CursorState {
                    x: 1,
                    y: 1,
                    visible: true,
                    shape: 2,
                }),
                &[],
            ),
            panes: vec![crate::protocol::PaneSurfacePane {
                pane_id: "pane_1".into(),
                content_revision: 0,
                rect: crate::protocol::SurfaceRect {
                    x: 0,
                    y: 0,
                    width: 4,
                    height: 2,
                },
                inner_rect: crate::protocol::SurfaceRect {
                    x: 0,
                    y: 0,
                    width: 4,
                    height: 2,
                },
                scrollbar_rect: None,
                scroll: None,
                focused: true,
                mouse_reporting: false,
                sgr_pixel_mouse: false,
                alternate_screen_active: false,
                pixel_width: 0,
                pixel_height: 0,
            }],
            splits: Vec::new(),
            popup: None,
            graphics: crate::protocol::SurfaceGraphicsScene::default(),
        });

        let frame = state.compose(106, 30).expect("agent sidebar frame");
        let lines = frame
            .cells
            .chunks(frame.width as usize)
            .map(|row| {
                row.iter()
                    .map(|cell| cell.symbol.as_str())
                    .collect::<String>()
            })
            .collect::<Vec<_>>();
        let row_of = |needle: &str| {
            lines
                .iter()
                .position(|line| line.contains(needle))
                .unwrap_or_else(|| panic!("{needle} missing from {lines:#?}"))
        };
        let parent = row_of("parent");
        assert_eq!(row_of("├─ child-b"), parent + 1, "{lines:#?}");
        assert_eq!(row_of("└─ child-a"), parent + 2, "{lines:#?}");
        assert!(lines[parent + 1].starts_with("   ├─ "), "{lines:#?}");
    }

    /// FORK.md F5: the same nesting must survive with more than one endpoint
    /// connected (a saved SSH machine alongside local). Before this test the
    /// federated sidebar path (`endpoint_agents::agent_rows`) called
    /// `agent_sidebar::agent_row` with `nested` hardcoded to `false`, and
    /// `aggregate_navigation::aggregate_agent_rows` did no parent grouping of
    /// its own, so a subagent pane rendered flat the moment a second machine
    /// connected - the exact defect observed live: `herdr agent list` reported
    /// the correct `parent_pane` token, but the sidebar drew it as a sibling.
    /// The second endpoint's agent reuses the parent's pane id on purpose:
    /// pane ids are only unique within one endpoint's own list, so this proves
    /// the parent lookup is scoped per endpoint rather than matching across
    /// machines by coincidence.
    #[test]
    fn fork_contract_subagent_panes_nest_under_their_parent_with_two_endpoints() {
        use crate::client::endpoint::{ClientEndpointId, ClientEndpointStatus, SavedSshEndpoint};
        use crate::protocol::{
            ClientShellAgent, ClientShellPane, ClientShellSnapshot, ClientShellTab,
            ClientShellWorkspace,
        };

        fn base_snapshot(boot_id: &str) -> ClientShellSnapshot {
            ClientShellSnapshot {
                boot_id: boot_id.into(),
                revision: 1,
                config_diagnostic: None,
                product_announcement: None,
                update_available: None,
                update_install_command: "herdr update".into(),
                server_keybindings_toml: None,
                latest_release_notes_available: false,
                integration_updates_available: false,
                worktree_directory: "/tmp/herdr-worktrees".into(),
                release_notes: None,
                focused_workspace_id: Some("ws_1".into()),
                focused_tab_id: Some("tab_1".into()),
                focused_pane_id: Some("pane_1".into()),
                tab_bar_right: Vec::new(),
                tab_bar_right_separator: " ".into(),
                agent_view_label: None,
                agent_order: Vec::new(),
                workspaces: vec![ClientShellWorkspace {
                    workspace_id: "ws_1".into(),
                    active_tab_id: "tab_1".into(),
                    new_workspace_cwd: "/repo".into(),
                    number: 1,
                    label: "client-shell".into(),
                    custom_label: false,
                    branch: Some("main".into()),
                    git_ahead_behind: None,
                    tokens: Vec::new(),
                    worktree: None,
                    focused: true,
                    agent_status: crate::api::schema::AgentStatus::Idle,
                }],
                tabs: vec![ClientShellTab {
                    tab_id: "tab_1".into(),
                    workspace_id: "ws_1".into(),
                    number: 1,
                    label: "1".into(),
                    custom_label: false,
                    zoomed: false,
                    focused: true,
                    agent_status: crate::api::schema::AgentStatus::Idle,
                }],
                panes: vec![ClientShellPane {
                    pane_id: "pane_1".into(),
                    workspace_id: "ws_1".into(),
                    tab_id: "tab_1".into(),
                    label: None,
                    cwd: Some("/repo".into()),
                    foreground_cwd: Some("/repo".into()),
                    focused: true,
                    right_click_passthrough: false,
                }],
                agents: Vec::new(),
                commands: Vec::new(),
            }
        }

        let agent = |pane_id: &str, name: &str, seq: u64, parent: Option<&str>| ClientShellAgent {
            pane_id: pane_id.into(),
            workspace_id: "ws_1".into(),
            tab_id: "tab_1".into(),
            name: Some(name.into()),
            display_agent: None,
            agent: Some("pi".into()),
            title: None,
            terminal_title: None,
            terminal_title_stripped: None,
            agent_status: crate::api::schema::AgentStatus::Idle,
            state_change_seq: seq,
            state_labels: Vec::new(),
            tokens: parent
                .map(|parent| vec![("parent_pane".into(), parent.into())])
                .unwrap_or_default(),
            state_age_seconds: None,
            idle_age_seconds: None,
            focused: pane_id == "pane_1",
        };

        // Endpoint A (local): a parent and its child, child listed first so a
        // stable sort with nothing else to break the tie would otherwise leave
        // it there - only the nesting pass moves it under the parent.
        let mut local = base_snapshot("boot-local");
        let mut child_pane = local.panes[0].clone();
        child_pane.pane_id = "pane_2".into();
        child_pane.focused = false;
        local.panes.push(child_pane);
        local.agents = vec![
            agent("pane_2", "child", 20, Some("pane_1")),
            agent("pane_1", "parent", 10, None),
        ];

        // Endpoint B (the saved SSH machine): one unrelated agent whose pane id
        // is the SAME string as endpoint A's parent ("pane_1").
        let mut remote = base_snapshot("boot-remote");
        remote.agents = vec![agent("pane_1", "other-machine-agent", 30, None)];

        let mut config = crate::config::Config::default();
        config.ui.agent_panel_sort = crate::config::AgentPanelSortConfig::Priority;
        config.ui.sidebar.agents.rows = vec![vec![crate::config::AgentSidebarToken::Agent]];
        let mut state = crate::client::shell::ClientShellState::new(
            crate::client::shell::ClientShellConfig::from_config(&config),
        );

        let profile = SavedSshEndpoint::new("ssh-joel", "ssh-joel", "main").expect("profile");
        let endpoint_id = ClientEndpointId::Ssh(profile.id.clone());
        state.set_endpoint_catalog(&[profile]);
        state.set_endpoint_status(&endpoint_id, ClientEndpointStatus::Online);
        state.set_snapshot(Box::new(local));
        state.set_endpoint_snapshot(&endpoint_id, Box::new(remote));

        let surface_buffer = ratatui::buffer::Buffer::with_lines(["LIVE", "PANE"]);
        state.set_pane_surface(crate::protocol::PaneSurfaceFrame {
            boot_id: "boot-local".into(),
            projection_revision: 1,
            surface_revision: 1,
            frame: crate::protocol::FrameData::from_ratatui_buffer_with_hyperlinks(
                &surface_buffer,
                Some(crate::protocol::CursorState {
                    x: 1,
                    y: 1,
                    visible: true,
                    shape: 2,
                }),
                &[],
            ),
            panes: vec![crate::protocol::PaneSurfacePane {
                pane_id: "pane_1".into(),
                content_revision: 0,
                rect: crate::protocol::SurfaceRect {
                    x: 0,
                    y: 0,
                    width: 4,
                    height: 2,
                },
                inner_rect: crate::protocol::SurfaceRect {
                    x: 0,
                    y: 0,
                    width: 4,
                    height: 2,
                },
                scrollbar_rect: None,
                scroll: None,
                focused: true,
                mouse_reporting: false,
                sgr_pixel_mouse: false,
                alternate_screen_active: false,
                pixel_width: 0,
                pixel_height: 0,
            }],
            splits: Vec::new(),
            popup: None,
            graphics: crate::protocol::SurfaceGraphicsScene::default(),
        });

        assert!(
            state.multi_endpoint_active(),
            "two endpoints must be connected for this test to exercise the federated path"
        );

        let frame = state.compose(106, 30).expect("agent sidebar frame");
        let lines = frame
            .cells
            .chunks(frame.width as usize)
            .map(|row| {
                row.iter()
                    .map(|cell| cell.symbol.as_str())
                    .collect::<String>()
            })
            .collect::<Vec<_>>();
        let row_of = |needle: &str| {
            lines
                .iter()
                .position(|line| line.contains(needle))
                .unwrap_or_else(|| panic!("{needle} missing from {lines:#?}"))
        };

        let other = row_of("other-machine-agent");
        let parent = row_of("parent");
        assert_eq!(
            row_of("└─ child"),
            parent + 1,
            "the local child must render directly under its own-endpoint parent, with the \
             child tree glyph: {lines:#?}"
        );
        assert!(
            !lines[other].contains("├─") && !lines[other].contains("└─"),
            "the other endpoint's unrelated agent (same pane id as the parent) must not render \
             nested: {lines:#?}"
        );
        assert!(
            other < parent,
            "drawn order must put each root where the priority sort placed it - the other \
             endpoint's more-recently-changed agent ahead of the local parent group: {lines:#?}"
        );

        // The client's own "most recently changed" recency tracking (set when a
        // snapshot is cached, see `ClientShellState::cache_endpoint_snapshot`) ranks
        // the unrelated remote agent above the local parent, so it is the first root;
        // the point of this assertion is not that root order, it is that the parent's
        // child stays glued to its own root wherever that root lands, and that this
        // order is the SAME one keyboard navigation steps through.
        let expected_order = vec![
            (endpoint_id.clone(), "pane_1".to_string()),
            (ClientEndpointId::Local, "pane_1".to_string()),
            (ClientEndpointId::Local, "pane_2".to_string()),
        ];
        assert_eq!(
            state.online_agent_order_for_test(),
            expected_order,
            "keyboard/aggregate navigation order must match the drawn rows"
        );
    }

    /// A minimal composed sidebar fixture: one workspace, one tab, one pane,
    /// no agents. Enough to render both sidebar headers and the workspace
    /// footer without the nesting test's extra agent rows getting in the way.
    fn minimal_sidebar_snapshot() -> crate::protocol::ClientShellSnapshot {
        use crate::protocol::{
            ClientShellPane, ClientShellSnapshot, ClientShellTab, ClientShellWorkspace,
        };
        ClientShellSnapshot {
            boot_id: "boot-1".into(),
            revision: 1,
            config_diagnostic: None,
            product_announcement: None,
            update_available: None,
            update_install_command: "herdr update".into(),
            server_keybindings_toml: None,
            latest_release_notes_available: false,
            integration_updates_available: false,
            worktree_directory: "/tmp/herdr-worktrees".into(),
            release_notes: None,
            focused_workspace_id: Some("ws_1".into()),
            focused_tab_id: Some("tab_1".into()),
            focused_pane_id: Some("pane_1".into()),
            tab_bar_right: Vec::new(),
            tab_bar_right_separator: " ".into(),
            agent_view_label: None,
            agent_order: Vec::new(),
            workspaces: vec![ClientShellWorkspace {
                workspace_id: "ws_1".into(),
                active_tab_id: "tab_1".into(),
                new_workspace_cwd: "/repo".into(),
                number: 1,
                label: "client-shell".into(),
                custom_label: false,
                branch: Some("main".into()),
                git_ahead_behind: None,
                tokens: Vec::new(),
                worktree: None,
                focused: true,
                agent_status: crate::api::schema::AgentStatus::Idle,
            }],
            tabs: vec![ClientShellTab {
                tab_id: "tab_1".into(),
                workspace_id: "ws_1".into(),
                number: 1,
                label: "1".into(),
                custom_label: false,
                zoomed: false,
                focused: true,
                agent_status: crate::api::schema::AgentStatus::Idle,
            }],
            panes: vec![ClientShellPane {
                pane_id: "pane_1".into(),
                workspace_id: "ws_1".into(),
                tab_id: "tab_1".into(),
                label: None,
                cwd: Some("/repo".into()),
                foreground_cwd: Some("/repo".into()),
                focused: true,
                right_click_passthrough: false,
            }],
            agents: Vec::new(),
            commands: Vec::new(),
        }
    }

    fn minimal_client_shell_state() -> crate::client::shell::ClientShellState {
        let mut state = crate::client::shell::ClientShellState::new(
            crate::client::shell::ClientShellConfig::from_config(&crate::config::Config::default()),
        );
        state.set_snapshot(Box::new(minimal_sidebar_snapshot()));

        let surface_buffer = ratatui::buffer::Buffer::with_lines(["LIVE", "PANE"]);
        state.set_pane_surface(crate::protocol::PaneSurfaceFrame {
            boot_id: "boot-1".into(),
            projection_revision: 1,
            surface_revision: 1,
            frame: crate::protocol::FrameData::from_ratatui_buffer_with_hyperlinks(
                &surface_buffer,
                Some(crate::protocol::CursorState {
                    x: 1,
                    y: 1,
                    visible: true,
                    shape: 2,
                }),
                &[],
            ),
            panes: vec![crate::protocol::PaneSurfacePane {
                pane_id: "pane_1".into(),
                content_revision: 0,
                rect: crate::protocol::SurfaceRect {
                    x: 0,
                    y: 0,
                    width: 4,
                    height: 2,
                },
                inner_rect: crate::protocol::SurfaceRect {
                    x: 0,
                    y: 0,
                    width: 4,
                    height: 2,
                },
                scrollbar_rect: None,
                scroll: None,
                focused: true,
                mouse_reporting: false,
                sgr_pixel_mouse: false,
                alternate_screen_active: false,
                pixel_width: 0,
                pixel_height: 0,
            }],
            splits: Vec::new(),
            popup: None,
            graphics: crate::protocol::SurfaceGraphicsScene::default(),
        });
        state
    }

    fn compose_minimal_sidebar_lines_from(
        state: &mut crate::client::shell::ClientShellState,
        cols: u16,
        rows: u16,
    ) -> Vec<String> {
        let frame = state.compose(cols, rows).expect("sidebar frame");
        frame
            .cells
            .chunks(frame.width as usize)
            .map(|row| {
                row.iter()
                    .map(|cell| cell.symbol.as_str())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
    }

    fn compose_minimal_sidebar_lines(cols: u16, rows: u16) -> Vec<String> {
        let mut state = minimal_client_shell_state();
        compose_minimal_sidebar_lines_from(&mut state, cols, rows)
    }

    /// Revert, 2026-09-28: Joel wants upstream's sidebar order back - spaces
    /// on top, agents at the bottom - in both the single-endpoint and the
    /// multi-endpoint (machines) sidebar. This reverts only the
    /// agents-above-spaces half of FORK.md F5; subagent nesting is untouched.
    /// Reads the actual composed frame and requires the " spaces" header row
    /// to come before the " agents" header row. If this goes red, the sidebar
    /// draws agents above spaces again.
    #[test]
    fn fork_contract_sidebar_renders_spaces_header_above_agents_header() {
        let lines = compose_minimal_sidebar_lines(106, 30);
        let row_of = |needle: &str| {
            lines
                .iter()
                .position(|line| line.contains(needle))
                .unwrap_or_else(|| panic!("{needle:?} missing from {lines:#?}"))
        };
        let agents_header = row_of(" agents");
        let spaces_header = row_of(" spaces");
        assert!(
            spaces_header < agents_header,
            "spaces header (row {spaces_header}) must render above agents header (row {agents_header}): {lines:#?}"
        );
    }

    /// FORK.md F4: the idle-aging settings section (`ClientSettingsSection::IdleStale`)
    /// is registered in the real settings overlay and offers all four
    /// `IDLE_STALE_CHOICES` thresholds. The review's verification found that
    /// deleting the section is caught today only by an unrelated upstream
    /// test that hardcodes a tab count, not by any fork assertion. Drives the
    /// real key path: `ClientShellState::handle_input_bytes` navigating
    /// settings sections with Tab, exactly as a user's terminal would, then
    /// reads the drawn choice list off the composed frame. If this goes red,
    /// either the section is gone from the settings screen or it no longer
    /// offers all four thresholds.
    #[test]
    fn fork_contract_idle_stale_settings_section_offers_all_four_thresholds() {
        let mut state = minimal_client_shell_state();
        state.open_settings_overlay();
        // Theme -> Indicators -> IdleStale: two real Tab keystrokes, the same
        // input `route_settings_key` classifies from a live terminal.
        state.handle_input_bytes(b"\t\t");

        let lines = compose_minimal_sidebar_lines_from(&mut state, 106, 30);
        for (label, _seconds) in crate::config::IDLE_STALE_CHOICES {
            assert!(
                lines.iter().any(|line| line.contains(label)),
                "idle-stale settings section must offer {label:?}: {lines:#?}"
            );
        }
    }

    // -----------------------------------------------------------------
    // FORK.md F6 - a moved pane's old public id survives a live handoff
    // -----------------------------------------------------------------

    /// FORK.md F6: `HandoffManifest.public_pane_id_aliases` is `#[serde(default)]`,
    /// mirroring `api_window_title` right above it, so a manifest an older
    /// server wrote (before this field existed) must still deserialise. If
    /// this goes red, an in-flight handoff between two herdr builds that
    /// straddle this change breaks instead of degrading to no aliases.
    #[test]
    fn fork_contract_a_manifest_written_before_public_pane_id_aliases_still_loads() {
        let snapshot = crate::persist::SessionSnapshot {
            version: 0,
            workspaces: Vec::new(),
            active: None,
            selected: 0,
            sidebar_width: None,
            sidebar_section_split: None,
            collapsed_space_keys: Default::default(),
        };
        let manifest =
            crate::server::handoff::manifest_for(snapshot, Vec::new(), None, None, None, None);
        let mut value = serde_json::to_value(&manifest).expect("manifest should serialize");
        value
            .as_object_mut()
            .expect("manifest should be a json object")
            .remove("public_pane_id_aliases");

        let older: crate::server::handoff::HandoffManifest =
            serde_json::from_value(value).expect("an older manifest should still load");

        assert!(older.public_pane_id_aliases.is_empty());
    }

    // -----------------------------------------------------------------
    // Fix, 2026-09-28 - a silently dropped agent state report names its
    // reason (docs/findings/2026-08-28-suppression-latch-drops-agent-reports.md,
    // 0039)
    // -----------------------------------------------------------------

    /// Finding 0039: `route_full_lifecycle_hook_report` and
    /// `set_hook_authority_at` (`src/terminal/state.rs`) drop reports from
    /// many branches and, before this fix, never said why:
    /// `pane.report_agent` still answered `ok` and `agent.explain` hardcoded
    /// `skipped_update_reason: null`. Uses `herdr:pi`/`pi`, not `herdr:jcode`,
    /// so this test survives jcode's retirement (`FORK.md` F1) - the same
    /// suppression-latch mechanism applies to every full-lifecycle source.
    ///
    /// Drives the exact 0039 shape: a hook authority is accepted, a process
    /// exit is then observed for the *same* agent, which suppresses the
    /// authority under `FullLifecycleHookSuppressionReason::ProcessExit`.
    /// Because the agent never actually left the foreground, `detected_agent`
    /// never changes, so `clear_full_lifecycle_hook_suppression_for_detected_agent`'s
    /// `previous_detected_agent == detected_agent` guard never fires and the
    /// latch never clears - every later report is stashed as a pending
    /// replacement and discarded forever. Also covers the simpler case: a
    /// report whose seq is not newer than the last one recorded for its
    /// source is dropped and named, independently of any suppression.
    ///
    /// If this goes red, a dropped report is silent again: `agent.explain`
    /// cannot tell an operator why a pane looks stuck.
    #[test]
    fn fork_contract_dropped_agent_report_names_its_reason() {
        // Simpler case first, on its own terminal: `herdr:pi` never anchors
        // (the process is never observed present), so the session-start
        // report records a seq baseline in `hook_report_sequences` and
        // returns `None` itself, and a later report whose seq is not newer
        // than that baseline is dropped by the literal `seq_not_newer`
        // branch in `route_full_lifecycle_hook_report`.
        let mut unanchored = crate::terminal::TerminalState::new(
            crate::terminal::TerminalId::alloc(),
            "/tmp".into(),
        );
        let session_a = crate::agent_resume::AgentSessionRef::id("session_a").unwrap();
        assert!(unanchored
            .set_agent_session_ref_for_session_start(
                "herdr:pi".into(),
                "pi".into(),
                Some(session_a.clone()),
                Some(10),
                Some("startup".into()),
            )
            .is_none());
        assert!(
            unanchored
                .set_hook_authority_with_session_ref(
                    "herdr:pi".into(),
                    "pi".into(),
                    crate::detect::AgentState::Working,
                    None,
                    Some(session_a),
                    Some(9), // not newer than the seq-10 baseline above
                )
                .is_none(),
            "a non-newer seq must be dropped"
        );
        assert_eq!(
            unanchored
                .last_dropped_report()
                .map(|dropped| dropped.reason.as_str()),
            Some("seq_not_newer"),
            "the drop must name itself seq_not_newer"
        );

        // The 0039 shape, on a fresh terminal: a hook authority is accepted
        // (process present via `set_detected_state`), then a process exit is
        // observed for the *same* agent, which suppresses the authority under
        // `FullLifecycleHookSuppressionReason::ProcessExit`. Because the
        // agent never actually left the foreground, `detected_agent` never
        // changes, so `clear_full_lifecycle_hook_suppression_for_detected_agent`'s
        // `previous_detected_agent == detected_agent` guard never fires and
        // the latch never clears - every later report is stashed as a
        // pending replacement and discarded forever.
        let mut terminal = crate::terminal::TerminalState::new(
            crate::terminal::TerminalId::alloc(),
            "/tmp".into(),
        );
        terminal.set_detected_state(
            Some(crate::detect::Agent::Pi),
            crate::detect::AgentState::Idle,
        );
        let session = crate::agent_resume::AgentSessionRef::id("session_b").unwrap();

        assert!(
            terminal
                .set_agent_session_ref_for_session_start(
                    "herdr:pi".into(),
                    "pi".into(),
                    Some(session.clone()),
                    Some(1),
                    Some("startup".into()),
                )
                .is_some(),
            "pi should anchor the session it starts with once the process is present"
        );
        assert!(
            terminal
                .set_hook_authority_with_session_ref(
                    "herdr:pi".into(),
                    "pi".into(),
                    crate::detect::AgentState::Working,
                    None,
                    Some(session.clone()),
                    Some(2),
                )
                .is_some(),
            "the first report on a fresh anchor must be accepted"
        );
        assert!(
            terminal.last_dropped_report().is_none(),
            "an accepted report must clear any previously recorded drop"
        );

        terminal.set_detected_state_with_visible_blocker(
            Some(crate::detect::Agent::Pi),
            crate::detect::AgentState::Idle,
            false,
            false,
            true, // process_exited
        );

        // A fresh, newer report during that suppression is stashed as a
        // pending replacement and still discarded - the exact 0039 bug.
        assert!(
            terminal
                .set_hook_authority_with_session_ref(
                    "herdr:pi".into(),
                    "pi".into(),
                    crate::detect::AgentState::Working,
                    None,
                    Some(session),
                    Some(3),
                )
                .is_none(),
            "a report during an unresolved ProcessExit suppression must be dropped"
        );
        assert_eq!(
            terminal
                .last_dropped_report()
                .map(|dropped| dropped.reason.as_str()),
            Some("suppressed_process_exit_pending"),
            "the 0039 shape must be named, not silently discarded"
        );
    }

    // -----------------------------------------------------------------
    // FORK.md F9 - a parent with a working subagent is not done
    // -----------------------------------------------------------------

    /// FORK.md F9, server half: a tab and a space whose coordinator finished
    /// (idle, unread) while a subagent it spawned (`parent_pane` token) still
    /// works must aggregate to Working, not Done. Without the link, the
    /// upstream rule stands: an unread result outranks work elsewhere.
    #[test]
    fn fork_contract_working_subagent_keeps_tab_and_space_working() {
        use crate::detect::AgentState;
        use std::collections::HashMap;

        let mut ws = crate::workspace::Workspace::test_new("fork-subagent-status");
        let parent = ws.tabs[0].root_pane;
        let child = ws.test_split(ratatui::layout::Direction::Horizontal);
        let parent_public = crate::workspace::public_pane_id_for_number(
            &ws.id,
            ws.public_pane_number(parent).expect("parent number"),
        );
        let terminal = |ws: &crate::workspace::Workspace, pane, state| {
            let mut terminal = crate::terminal::TerminalState::new(
                ws.terminal_id(pane).expect("terminal").clone(),
                "/tmp".into(),
            );
            terminal.state = state;
            terminal
        };
        let parent_terminal = terminal(&ws, parent, AgentState::Idle);
        let child_terminal = terminal(&ws, child, AgentState::Working);
        ws.tabs[0].panes.get_mut(&parent).expect("parent pane").seen = false;

        let mut terminals = HashMap::new();
        terminals.insert(parent_terminal.id.clone(), parent_terminal);
        let child_id = child_terminal.id.clone();
        terminals.insert(child_id.clone(), child_terminal);
        assert_eq!(
            ws.tab_aggregate_state(0, &terminals).state,
            AgentState::Idle,
            "unlinked panes keep upstream's rule: unread done outranks working"
        );

        terminals
            .get_mut(&child_id)
            .expect("child terminal")
            .metadata_tokens
            .patch(
                HashMap::from([("parent_pane".to_string(), Some(parent_public))]),
                None,
                Instant::now(),
            );
        assert_eq!(
            ws.tab_aggregate_state(0, &terminals).state,
            AgentState::Working,
            "a tab whose parent is done but whose subagent works is not done"
        );
        assert_eq!(
            ws.aggregate_state(&terminals).state,
            AgentState::Working,
            "the space follows the same rule"
        );
    }

    /// FORK.md F9, client half: the client re-projects tab and space status
    /// from its agent list (seen/unseen is client-side), so the same rule must
    /// hold there or the tab bar shows done while the subagent runs.
    #[test]
    fn fork_contract_client_projection_keeps_tab_working_while_subagent_runs() {
        use crate::api::schema::AgentStatus;
        use crate::protocol::{
            ClientShellAgent, ClientShellSnapshot, ClientShellTab, ClientShellWorkspace,
        };

        let agent = |pane_id: &str, status, parent: Option<&str>| ClientShellAgent {
            pane_id: pane_id.into(),
            workspace_id: "ws_1".into(),
            tab_id: "tab_1".into(),
            name: None,
            display_agent: None,
            agent: Some("pi".into()),
            title: None,
            terminal_title: None,
            terminal_title_stripped: None,
            agent_status: status,
            state_change_seq: 1,
            state_labels: Vec::new(),
            tokens: parent
                .map(|parent| vec![("parent_pane".into(), parent.into())])
                .unwrap_or_default(),
            state_age_seconds: None,
            idle_age_seconds: None,
            focused: false,
        };
        let snapshot = |agents| ClientShellSnapshot {
            boot_id: "boot-1".into(),
            revision: 1,
            config_diagnostic: None,
            product_announcement: None,
            update_available: None,
            update_install_command: "herdr update".into(),
            server_keybindings_toml: None,
            latest_release_notes_available: false,
            integration_updates_available: false,
            worktree_directory: "/tmp/herdr-worktrees".into(),
            release_notes: None,
            focused_workspace_id: None,
            focused_tab_id: None,
            focused_pane_id: None,
            tab_bar_right: Vec::new(),
            tab_bar_right_separator: " ".into(),
            agent_view_label: None,
            agent_order: Vec::new(),
            workspaces: vec![ClientShellWorkspace {
                workspace_id: "ws_1".into(),
                active_tab_id: "tab_1".into(),
                new_workspace_cwd: "/repo".into(),
                number: 1,
                label: "ws".into(),
                custom_label: false,
                branch: None,
                git_ahead_behind: None,
                tokens: Vec::new(),
                worktree: None,
                focused: true,
                agent_status: AgentStatus::Unknown,
            }],
            tabs: vec![ClientShellTab {
                tab_id: "tab_1".into(),
                workspace_id: "ws_1".into(),
                number: 1,
                label: "1".into(),
                custom_label: false,
                zoomed: false,
                focused: true,
                agent_status: AgentStatus::Unknown,
            }],
            panes: Vec::new(),
            agents,
            commands: Vec::new(),
        };

        let mut unlinked = snapshot(vec![
            agent("pane_1", AgentStatus::Done, None),
            agent("pane_2", AgentStatus::Working, None),
        ]);
        crate::client::shell::project_aggregate_status(&mut unlinked);
        assert_eq!(unlinked.tabs[0].agent_status, AgentStatus::Done);

        let mut linked = snapshot(vec![
            agent("pane_1", AgentStatus::Done, None),
            agent("pane_2", AgentStatus::Working, Some("pane_1")),
        ]);
        crate::client::shell::project_aggregate_status(&mut linked);
        assert_eq!(linked.tabs[0].agent_status, AgentStatus::Working);
        assert_eq!(linked.workspaces[0].agent_status, AgentStatus::Working);

        let mut blocked = snapshot(vec![
            agent("pane_1", AgentStatus::Blocked, None),
            agent("pane_2", AgentStatus::Working, Some("pane_1")),
        ]);
        crate::client::shell::project_aggregate_status(&mut blocked);
        assert_eq!(
            blocked.tabs[0].agent_status,
            AgentStatus::Blocked,
            "a parent waiting on input still wins"
        );
    }

    /// One idle workspace carrying the given wait tokens (FORK.md F10).
    fn waiting_workspace(
        id: &str,
        label: &str,
        tokens: &[(&str, &str)],
    ) -> crate::protocol::ClientShellWorkspace {
        let mut workspace = minimal_sidebar_snapshot().workspaces.remove(0);
        workspace.workspace_id = id.into();
        workspace.label = label.into();
        workspace.custom_label = true;
        workspace.branch = None;
        workspace.focused = false;
        workspace.tokens = tokens
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect();
        workspace
    }

    const WAITS_ON_ME: &[(&str, &str)] = &[("waiting", "me"), ("waiting_why", "send the note?")];

    fn row_containing(lines: &[String], needle: &str) -> usize {
        let rows = lines
            .iter()
            .enumerate()
            .filter(|(_, line)| line.contains(needle))
            .map(|(row, _)| row)
            .collect::<Vec<_>>();
        assert_eq!(rows.len(), 1, "{needle:?} must be drawn once: {lines:#?}");
        rows[0]
    }

    fn mouse(
        kind: crossterm::event::MouseEventKind,
        column: u16,
        row: usize,
    ) -> Vec<crate::raw_input::RawInputEvent> {
        vec![crate::raw_input::RawInputEvent::Mouse(
            crossterm::event::MouseEvent {
                kind,
                column,
                row: row as u16,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
        )]
    }

    /// FORK.md F10: a workspace waiting on the user moves to a group on top; one
    /// waiting on somebody else stays in place with its reason underneath; a
    /// working agent hides the wait without deleting it.
    #[test]
    fn fork_contract_waiting_workspaces_group_on_top_or_show_their_reason() {
        let mut snapshot = minimal_sidebar_snapshot();
        snapshot.workspaces.extend([
            waiting_workspace(
                "ws_2",
                "outbrink",
                &[
                    ("waiting", "other"),
                    ("waiting_for", "Saul"),
                    ("waiting_why", "exact error"),
                ],
            ),
            waiting_workspace("ws_3", "send-note", WAITS_ON_ME),
        ]);
        let mut state = minimal_client_shell_state();
        state.set_snapshot(Box::new(snapshot.clone()));
        let lines = compose_minimal_sidebar_lines_from(&mut state, 106, 40);
        let header = row_containing(&lines, "waiting on you (1)");
        assert_eq!(row_containing(&lines, "? send-note"), header + 1);
        assert!(row_containing(&lines, "client-shell") > header + 1);
        let other = row_containing(&lines, "… outbrink");
        assert!(lines[other + 1].contains("Saul: exact error"), "{lines:#?}");

        snapshot.workspaces[2].agent_status = crate::api::schema::AgentStatus::Working;
        state.set_snapshot(Box::new(snapshot));
        let lines = compose_minimal_sidebar_lines_from(&mut state, 106, 40);
        assert!(!lines.iter().any(|line| line.contains("waiting on you")));
        assert!(row_containing(&lines, "send-note") > row_containing(&lines, "outbrink"));
    }

    /// FORK.md F10: a worktree child that moves up leaves a closed tree behind,
    /// and is still listed on top when its group is folded.
    #[test]
    fn fork_contract_waiting_worktree_child_leaves_its_group() {
        let worktree = |linked| {
            Some(crate::protocol::ClientShellWorktree {
                key: "repo".into(),
                label: "repo".into(),
                is_linked_worktree: linked,
            })
        };
        let mut snapshot = minimal_sidebar_snapshot();
        let mut parent = waiting_workspace("ws_2", "parent-repo", &[]);
        parent.worktree = worktree(false);
        let mut first = waiting_workspace("ws_3", "first-child", &[]);
        first.worktree = worktree(true);
        let mut second = waiting_workspace("ws_4", "second-child", WAITS_ON_ME);
        second.worktree = worktree(true);
        snapshot.workspaces.extend([parent, first, second]);
        let mut state = minimal_client_shell_state();
        state.set_snapshot(Box::new(snapshot));
        let lines = compose_minimal_sidebar_lines_from(&mut state, 106, 40);
        assert_eq!(
            row_containing(&lines, "? second-child"),
            row_containing(&lines, "waiting on you (1)") + 1
        );
        row_containing(&lines, "└─ ○ first-child");
    }

    /// FORK.md F10: an agent stopped on a prompt needs the user now, whatever
    /// else the workspace was waiting for.
    #[test]
    fn fork_contract_waiting_never_hides_a_blocked_agent() {
        let mut snapshot = minimal_sidebar_snapshot();
        let other = &[("waiting", "other"), ("waiting_for", "Saul")];
        snapshot.workspaces.extend([
            waiting_workspace("ws_2", "outbrink", other),
            waiting_workspace("ws_3", "send-note", WAITS_ON_ME),
        ]);
        for workspace in &mut snapshot.workspaces[1..] {
            workspace.agent_status = crate::api::schema::AgentStatus::Blocked;
        }
        let mut state = minimal_client_shell_state();
        state.set_snapshot(Box::new(snapshot));
        let lines = compose_minimal_sidebar_lines_from(&mut state, 106, 40);
        assert!(!lines
            .iter()
            .any(|line| line.contains('…') || line.contains("Saul")));
        let mine = row_containing(&lines, "send-note");
        assert_eq!(mine, row_containing(&lines, "waiting on you (1)") + 1);
        assert!(!lines[mine].contains('?'), "{lines:#?}");
    }

    /// FORK.md F10: a waiting worktree parent keeps its row, its fold toggle and
    /// its drag handle in the list, also while folded; a waiting last child
    /// still leaves a place to drop at the end.
    #[test]
    fn fork_contract_waiting_worktree_group_folds_and_reorders() {
        use crossterm::event::{MouseButton, MouseEventKind};
        let member = |id: &str, label: &str, tokens: &[(&str, &str)], linked| {
            let mut workspace = waiting_workspace(id, label, tokens);
            workspace.worktree = Some(crate::protocol::ClientShellWorktree {
                key: "repo".into(),
                label: "repo".into(),
                is_linked_worktree: linked,
            });
            workspace
        };
        let state_with = |parent: &[(&str, &str)], child: &[(&str, &str)]| {
            let mut snapshot = minimal_sidebar_snapshot();
            snapshot.workspaces.extend([
                member("ws_2", "parent-repo", parent, false),
                member("ws_3", "first-child", &[], true),
                member("ws_4", "second-child", child, true),
            ]);
            let mut state = minimal_client_shell_state();
            state.set_snapshot(Box::new(snapshot));
            state
        };
        let drag = |state: &mut crate::client::shell::ClientShellState, from: usize, to: usize| {
            let mut outcome =
                state.handle_raw_events(mouse(MouseEventKind::Down(MouseButton::Left), 5, from));
            for event in [
                MouseEventKind::Drag(MouseButton::Left),
                MouseEventKind::Up(MouseButton::Left),
            ] {
                let next = state.handle_raw_events(mouse(event, 5, to));
                outcome.actions.extend(next.actions);
            }
            format!("{:?}", outcome.actions)
        };

        let mut state = state_with(&[], WAITS_ON_ME);
        let lines = compose_minimal_sidebar_lines_from(&mut state, 106, 40);
        let from = row_containing(&lines, "client-shell");
        let end = row_containing(&lines, "first-child") + 1;
        let moved = drag(&mut state, from, end);
        assert!(moved.contains("WorkspaceMove"), "{moved}");

        let mut state = state_with(WAITS_ON_ME, &[]);
        let lines = compose_minimal_sidebar_lines_from(&mut state, 106, 40);
        let rows = |lines: &[String]| {
            (0..lines.len())
                .filter(|row| lines[*row].contains("parent-repo"))
                .collect::<Vec<_>>()
        };
        let parents = rows(&lines);
        assert_eq!(parents.len(), 2, "{lines:#?}");
        let top = row_containing(&lines, "client-shell");
        assert_eq!(drag(&mut state, parents[0], top).matches("Move").count(), 0);
        let moved = drag(&mut state, parents[1], top);
        assert!(moved.contains("WorkspaceMove"), "{moved}");

        let mut state = state_with(WAITS_ON_ME, &[]);
        let lines = compose_minimal_sidebar_lines_from(&mut state, 106, 40);
        let parent = rows(&lines)[1];
        let toggle = lines[parent]
            .chars()
            .position(|c| c == '▾')
            .expect("toggle");
        state.handle_raw_events(mouse(
            MouseEventKind::Down(MouseButton::Left),
            toggle as u16,
            parent,
        ));
        let lines = compose_minimal_sidebar_lines_from(&mut state, 106, 40);
        assert!(!lines.iter().any(|line| line.contains("first-child")));
        let parents = rows(&lines);
        assert_eq!(parents.len(), 2, "{lines:#?}");
        assert!(lines[parents[1]].contains('▸'), "{lines:#?}");
    }

    /// FORK.md F10: with several machines the group collects every machine's
    /// waits, names the machine, and a click goes to the machine that owns it.
    #[test]
    fn fork_contract_waiting_group_spans_machines_and_routes_clicks() {
        use crate::client::endpoint::{ClientEndpointId, ClientEndpointStatus, SavedSshEndpoint};
        use crossterm::event::{MouseButton, MouseEventKind};

        let profile = SavedSshEndpoint::new("ssh-joel", "ssh-joel", "main").expect("profile");
        let remote_id = ClientEndpointId::Ssh(profile.id.clone());
        let mut state = minimal_client_shell_state();
        state.set_endpoint_catalog(&[profile]);
        state.set_endpoint_status(&remote_id, ClientEndpointStatus::Online);
        let mut remote = minimal_sidebar_snapshot();
        remote.boot_id = "boot-remote".into();
        remote.workspaces[0].label = "remote-shell".into();
        remote
            .workspaces
            .push(waiting_workspace("ws_2", "send-note", WAITS_ON_ME));
        state.set_endpoint_snapshot(&remote_id, Box::new(remote));

        let lines = compose_minimal_sidebar_lines_from(&mut state, 106, 40);
        let row = row_containing(&lines, "? send-note");
        assert_eq!(row, row_containing(&lines, "waiting on you (1)") + 1);
        assert!(lines[row].contains("ssh-joel"), "{lines:#?}");
        assert!(row < row_containing(&lines, "▾ Local"));

        state.handle_raw_events(mouse(MouseEventKind::Down(MouseButton::Left), 5, row));
        let outcome = state.handle_raw_events(mouse(MouseEventKind::Up(MouseButton::Left), 5, row));
        assert!(
            outcome.actions.iter().any(|action| matches!(
                action,
                crate::client::shell::ClientShellAction::ActivateEndpoint {
                    endpoint_id,
                    target: Some(crate::client::shell::ClientEndpointFocusTarget::Workspace(id)),
                } if endpoint_id == &remote_id && id == "ws_2"
            )),
            "the click must open the workspace on its own machine"
        );
    }

    /// FORK.md F10: the menu goes through the client command lane, which refuses any method
    /// the server does not advertise.
    #[test]
    fn fork_contract_server_advertises_the_wait_method_to_clients() {
        assert!(
            crate::server::client_commands::supports_client_shell_method_name(
                "workspace.report_metadata"
            )
        );
    }

    /// FORK.md F10: the workspace right-click menu sets and clears a wait as the
    /// user, which is what lets it win over agents on the server.
    #[test]
    fn fork_contract_workspace_menu_sets_and_clears_a_wait() {
        use crossterm::event::{MouseButton, MouseEventKind};

        fn sent_tokens(
            outcome: crate::client::shell::ClientShellInput,
        ) -> std::collections::HashMap<String, Option<String>> {
            outcome
                .actions
                .into_iter()
                .find_map(|action| match action {
                    crate::client::shell::ClientShellAction::Endpoint { request, .. } => {
                        match request.method {
                            crate::api::schema::Method::WorkspaceReportMetadata(params) => {
                                assert_eq!(params.source, "user:menu");
                                assert_eq!(params.workspace_id, "ws_1");
                                Some(params.tokens)
                            }
                            _ => None,
                        }
                    }
                    _ => None,
                })
                .expect("the menu must report a wait")
        }
        fn choose(
            state: &mut crate::client::shell::ClientShellState,
            item: &str,
        ) -> crate::client::shell::ClientShellInput {
            let lines = compose_minimal_sidebar_lines_from(state, 106, 40);
            let row = lines
                .iter()
                .position(|line| line.contains("client-shell"))
                .expect("workspace row");
            state.handle_raw_events(mouse(MouseEventKind::Down(MouseButton::Right), 5, row));
            let lines = compose_minimal_sidebar_lines_from(state, 106, 40);
            let row = row_containing(&lines, item);
            state.handle_raw_events(mouse(MouseEventKind::Down(MouseButton::Left), 8, row))
        }

        let mut state = minimal_client_shell_state();
        let tokens = sent_tokens(choose(&mut state, "Waiting on me"));
        assert_eq!(tokens["waiting"].as_deref(), Some("me"));

        choose(&mut state, "Waiting on someone...");
        state.handle_input_bytes(b"Saul: the exact error");
        let tokens = sent_tokens(state.handle_input_bytes(b"\r"));
        assert_eq!(tokens["waiting"].as_deref(), Some("other"));
        assert_eq!(tokens["waiting_for"].as_deref(), Some("Saul"));
        assert_eq!(tokens["waiting_why"].as_deref(), Some("the exact error"));

        choose(&mut state, "Waiting for a date...");
        state.handle_input_bytes(b"29 Dec");
        let tokens = sent_tokens(state.handle_input_bytes(b"\r"));
        assert_eq!(tokens["waiting"].as_deref(), Some("date"));
        assert_eq!(tokens["waiting_for"].as_deref(), Some("29 Dec"));

        let mut snapshot = minimal_sidebar_snapshot();
        snapshot.workspaces[0].tokens = vec![("waiting".into(), "me".into())];
        state.set_snapshot(Box::new(snapshot));
        let tokens = sent_tokens(choose(&mut state, "Clear waiting"));
        assert_eq!(tokens["waiting"], None);
    }

    fn report_wait(
        app: &mut crate::app::App,
        source: &str,
        tokens: &[(&str, Option<&str>)],
    ) -> String {
        let workspace_id = app.state.workspaces[0].id.clone();
        app.handle_api_request(crate::api::schema::Request {
            id: "req".into(),
            method: crate::api::schema::Method::WorkspaceReportMetadata(
                crate::api::schema::WorkspaceReportMetadataParams {
                    workspace_id,
                    source: source.into(),
                    tokens: tokens
                        .iter()
                        .map(|(key, value)| ((*key).into(), value.map(str::to_owned)))
                        .collect(),
                    seq: None,
                    ttl_ms: None,
                },
            ),
        })
    }

    fn wait_tokens(app: &crate::app::App) -> std::collections::HashMap<String, String> {
        app.state.workspaces[0].metadata_tokens.values()
    }

    fn wait_test_app() -> crate::app::App {
        let (_api_tx, api_rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = crate::app::App::new(
            &crate::config::Config::default(),
            crate::app::AppPolicy::TEST,
            None,
            api_rx,
            crate::api::EventHub::default(),
        );
        app.state.workspaces = vec![crate::workspace::Workspace::test_new("one")];
        app
    }

    /// FORK.md F10: the user's own choice wins until the user changes or clears
    /// it, and a new wait never keeps the previous one's name or reason.
    #[test]
    fn fork_contract_manual_wait_wins_over_agents() {
        let mut app = wait_test_app();
        let agent = "pi:wait";
        report_wait(
            &mut app,
            agent,
            &[
                ("waiting", Some("other")),
                ("waiting_for", Some("Saul")),
                ("waiting_why", Some("exact error")),
            ],
        );
        report_wait(&mut app, "user:menu", &[("waiting", Some("me"))]);
        let tokens = wait_tokens(&app);
        assert_eq!(tokens["waiting"], "me");
        assert_eq!(tokens["waiting_by"], "manual");
        assert!(!tokens.contains_key("waiting_for") && !tokens.contains_key("waiting_why"));

        for patch in [
            [("waiting", Some("date"))],
            [("waiting", None)],
            [("waiting_why", Some("x"))],
        ] {
            let refused = report_wait(&mut app, agent, &patch);
            assert!(refused.contains("wait_set_by_user"), "{refused}");
            assert_eq!(wait_tokens(&app), tokens);
        }
        report_wait(&mut app, agent, &[("summary", Some("unrelated"))]);
        assert_eq!(wait_tokens(&app)["summary"], "unrelated");

        report_wait(&mut app, "user:menu", &[("waiting", None)]);
        assert!(!wait_tokens(&app)
            .keys()
            .any(|key| key.starts_with("waiting")));
        report_wait(
            &mut app,
            agent,
            &[("waiting", Some("me")), ("waiting_by", Some("manual"))],
        );
        assert_eq!(wait_tokens(&app)["waiting_by"], "agent");
        let refused = report_wait(&mut app, agent, &[("waiting", Some("nonsense"))]);
        assert!(refused.contains("invalid_wait"), "{refused}");

        // A reason whose wait is gone can still be cleared, and is never saved.
        app.state.workspaces[0].metadata_tokens = crate::workspace_wait::restored_tokens(
            &std::collections::HashMap::from([("waiting_why".to_owned(), "left over".to_owned())]),
        );
        assert!(
            crate::workspace_wait::persistent_tokens(&app.state.workspaces[0].metadata_tokens)
                .is_empty()
        );
        let cleared = report_wait(&mut app, agent, &[("waiting_why", None)]);
        assert!(!cleared.contains("error"), "{cleared}");
        assert!(!wait_tokens(&app)
            .keys()
            .any(|key| key.starts_with("waiting")));
    }

    /// FORK.md F10: waits survive a restart; every other metadata token stays
    /// runtime-only, as upstream has it.
    #[tokio::test]
    async fn fork_contract_waits_survive_a_restart() {
        let mut app = wait_test_app();
        app.state.workspaces[0].identity_cwd = std::env::temp_dir();
        report_wait(
            &mut app,
            "user:menu",
            &[("waiting", Some("date")), ("waiting_for", Some("29 Dec"))],
        );
        report_wait(&mut app, "x", &[("summary", Some("runtime only"))]);
        let snapshot = crate::persist::capture(
            &app.state.workspaces,
            &app.state.terminals,
            &app.terminal_runtimes,
            Some(0),
            0,
        );
        let snapshot: crate::persist::SessionSnapshot =
            serde_json::from_str(&serde_json::to_string(&snapshot).unwrap()).unwrap();
        let (events, _event_rx) = tokio::sync::mpsc::channel(4);
        let (workspaces, _terminals, _runtimes) = crate::persist::restore(
            &snapshot,
            None,
            24,
            80,
            0,
            "/bin/sh",
            crate::config::ShellModeConfig::NonLogin,
            false,
            events,
            std::sync::Arc::new(tokio::sync::Notify::new()),
            std::sync::Arc::new(crate::render_signal::RenderSignal::new()),
        );
        assert_eq!(
            workspaces[0].metadata_tokens.values(),
            std::collections::HashMap::from([
                ("waiting".to_owned(), "date".to_owned()),
                ("waiting_for".to_owned(), "29 Dec".to_owned()),
                ("waiting_by".to_owned(), "manual".to_owned()),
            ])
        );
    }
}
