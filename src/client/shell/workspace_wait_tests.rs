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

fn minimal_client_shell_state() -> super::super::ClientShellState {
    let mut state = super::super::ClientShellState::new(
        super::super::ClientShellConfig::from_config(&crate::config::Config::default()),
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
    state: &mut super::super::ClientShellState,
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

/// One idle workspace carrying the given wait tokens.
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

/// Opens a workspace, as the server reports it.
fn focus(snapshot: &mut crate::protocol::ClientShellSnapshot, id: &str) {
    snapshot.focused_workspace_id = Some(id.into());
    for workspace in &mut snapshot.workspaces {
        workspace.focused = workspace.workspace_id == id;
    }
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

/// a workspace waiting on the user moves to a group on top; one
/// waiting on somebody else stays in place with its reason underneath; a
/// working agent hides the wait without deleting it.
#[test]
fn waiting_workspaces_group_on_top_or_show_their_reason() {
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
    row_containing(&lines, "… outbrink");
    assert!(
        !lines
            .iter()
            .any(|line| line.contains("exact error") || line.contains("send the note?")),
        "only the open workspace says why: {lines:#?}"
    );
    focus(&mut snapshot, "ws_2");
    state.set_snapshot(Box::new(snapshot.clone()));
    let lines = compose_minimal_sidebar_lines_from(&mut state, 106, 40);
    let other = row_containing(&lines, "… outbrink");
    assert!(lines[other + 1].contains("Saul: exact error"), "{lines:#?}");
    assert!(!lines.iter().any(|line| line.contains("send the note?")));

    snapshot.workspaces[2].agent_status = crate::api::schema::AgentStatus::Working;
    state.set_snapshot(Box::new(snapshot));
    let lines = compose_minimal_sidebar_lines_from(&mut state, 106, 40);
    assert!(!lines.iter().any(|line| line.contains("waiting on you")));
    assert!(row_containing(&lines, "send-note") > row_containing(&lines, "outbrink"));
}

/// a worktree child that moves up leaves a closed tree behind,
/// and is still listed on top when its group is folded.
#[test]
fn waiting_worktree_child_leaves_its_group() {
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

/// an agent stopped on a prompt needs the user now, whatever
/// else the workspace was waiting for.
#[test]
fn waiting_never_hides_a_blocked_agent() {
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

/// a waiting worktree parent keeps its row, its fold toggle and
/// its drag handle in the list, also while folded; a waiting last child
/// still leaves a place to drop at the end.
#[test]
fn waiting_worktree_group_folds_and_reorders() {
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
    let drag = |state: &mut super::super::ClientShellState, from: usize, to: usize| {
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

/// with several machines the group collects every machine's
/// waits, names the machine, and a click goes to the machine that owns it.
#[test]
fn waiting_group_spans_machines_and_routes_clicks() {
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
    let mut local = minimal_sidebar_snapshot();
    local
        .workspaces
        .push(waiting_workspace("ws_9", "here", WAITS_ON_ME));
    state.set_snapshot(Box::new(local));

    let lines = compose_minimal_sidebar_lines_from(&mut state, 106, 40);
    let row = row_containing(&lines, "? send-note");
    let here = row_containing(&lines, "? here");
    assert_eq!(here, row_containing(&lines, "waiting on you (2)") + 1);
    assert!(here < row, "{lines:#?}");
    assert!(
        !lines[here].contains("Local"),
        "only another machine is named: {lines:#?}"
    );
    assert!(lines[row].contains("ssh-joel"), "{lines:#?}");
    assert!(row < row_containing(&lines, "▾ Local"));

    state.handle_raw_events(mouse(MouseEventKind::Down(MouseButton::Left), 5, row));
    let outcome = state.handle_raw_events(mouse(MouseEventKind::Up(MouseButton::Left), 5, row));
    assert!(
        outcome.actions.iter().any(|action| matches!(
            action,
            super::super::ClientShellAction::ActivateEndpoint {
                endpoint_id,
                target: Some(super::super::ClientEndpointFocusTarget::Workspace(id)),
            } if endpoint_id == &remote_id && id == "ws_2"
        )),
        "the click must open the workspace on its own machine"
    );
}

/// The reason sits under the name in the list on top and in place, on two
/// lines at most, and says nothing else.
#[test]
fn waiting_reason_wraps_to_two_lines_under_the_name() {
    let long = "old sessions: fix first, delete now, or keep every one of them";
    let mut snapshot = minimal_sidebar_snapshot();
    snapshot.workspaces.extend([
        waiting_workspace(
            "ws_2",
            "memory",
            &[("waiting", "me"), ("waiting_why", long)],
        ),
        waiting_workspace(
            "ws_3",
            "book-meeting",
            &[
                ("waiting", "other"),
                ("waiting_for", "Dina, Kelson, Maria, Patricia"),
            ],
        ),
        waiting_workspace(
            "ws_4",
            "single-word",
            &[
                ("waiting", "date"),
                ("waiting_for", "abcdefghijklmnopqrstuvwxyz0123456789"),
            ],
        ),
    ]);
    let mut state = minimal_client_shell_state();
    let mut open = |id: &str| {
        focus(&mut snapshot, id);
        state.set_snapshot(Box::new(snapshot.clone()));
        compose_minimal_sidebar_lines_from(&mut state, 106, 40)
    };
    let text = |lines: &[String], row: usize| {
        lines[row]
            .split('│')
            .next()
            .unwrap_or_default()
            .trim()
            .to_owned()
    };

    let lines = open("ws_2");
    let mine = row_containing(&lines, "? memory");
    assert!(
        text(&lines, mine + 1).starts_with("old sessions"),
        "{lines:#?}"
    );
    assert!(
        text(&lines, mine + 2).ends_with('…'),
        "a third line is cut: {lines:#?}"
    );
    assert!(
        long.starts_with(&format!(
            "{} {}",
            text(&lines, mine + 1),
            text(&lines, mine + 2).trim_end_matches('…').trim_end()
        )),
        "no word is lost at the break: {lines:#?}"
    );
    assert_eq!(text(&lines, mine + 3), "", "{lines:#?}");

    let lines = open("ws_3");
    let other = row_containing(&lines, "… book-meeting");
    assert_eq!(
        format!("{} {}", text(&lines, other + 1), text(&lines, other + 2)),
        "Dina, Kelson, Maria, Patricia"
    );
    let lines = open("ws_4");
    let date = row_containing(&lines, "@ single-word");
    assert!(text(&lines, date + 1).starts_with("abcdef"), "{lines:#?}");
    assert!(!text(&lines, date + 2).is_empty(), "{lines:#?}");
}

/// `(pane, parent pane, status)` of each agent, and the wait: what the
/// workspace shows. A subagent carries `parent_pane`, a session does not.
#[test]
fn workspace_status_tells_subagents_from_sessions() {
    use crate::api::schema::AgentStatus::{self, Blocked, Done, Idle, Working};
    use crate::client::shell::{status_icon, workspace_wait::workspace_indicator};
    use crate::config::StatusIndicatorStyle;
    type Agents<'a> = &'a [(&'a str, Option<&'a str>, AgentStatus)];
    type Case<'a> = (
        &'a str,
        Agents<'a>,
        &'a [(&'a str, &'a str)],
        AgentStatus,
        bool,
    );
    const ON_SAUL: &[(&str, &str)] = &[("waiting", "other"), ("waiting_for", "Saul")];
    let main_done: Agents = &[("a", None, Done), ("s", Some("a"), Working)];
    let main_seen: Agents = &[("a", None, Idle), ("s", Some("a"), Working)];
    let two_sessions: Agents = &[("a", None, Done), ("b", None, Working)];
    let two_seen: Agents = &[("a", None, Idle), ("b", None, Working)];
    let sub_done: Agents = &[("a", None, Working), ("s", Some("a"), Done)];
    let nested: Agents = &[
        ("a", None, Done),
        ("s", Some("a"), Done),
        ("t", Some("s"), Working),
    ];
    let one_finished: Agents = &[
        ("a", None, Done),
        ("b", None, Idle),
        ("s", Some("b"), Working),
    ];
    let sub_stuck: Agents = &[("a", None, Done), ("s", Some("a"), Blocked)];
    let all_done: Agents = &[("a", None, Done), ("s", Some("a"), Done)];
    // The last column is true for "?", false for the plain status mark.
    let cases: &[Case] = &[
        ("only subagents work", main_done, &[], Working, false),
        ("the same, looked at", main_seen, &[], Working, false),
        (
            "needs me, subagents work",
            main_done,
            WAITS_ON_ME,
            Done,
            true,
        ),
        ("needs me, looked at", main_seen, WAITS_ON_ME, Idle, true),
        (
            "on Saul, subagents work",
            main_done,
            ON_SAUL,
            Working,
            false,
        ),
        ("one session finished", two_sessions, &[], Done, false),
        ("finished, needs me", two_sessions, WAITS_ON_ME, Done, false),
        ("looked at, needs me", two_seen, WAITS_ON_ME, Done, false),
        ("nothing new, other works", two_seen, &[], Working, false),
        (
            "main works",
            &[("a", None, Working)],
            WAITS_ON_ME,
            Working,
            false,
        ),
        (
            "a finished subagent is no news",
            sub_done,
            &[],
            Working,
            false,
        ),
        ("a subagent of a subagent", nested, &[], Working, false),
        ("another main's subagents", one_finished, &[], Done, false),
        ("a stuck subagent", sub_stuck, &[], Blocked, false),
        (
            "main is gone",
            &[("s", Some("x"), Working)],
            &[],
            Working,
            false,
        ),
        ("all done", all_done, &[], Done, false),
    ];
    let palette = crate::app::state::Palette::catppuccin();
    let style = StatusIndicatorStyle::default();
    let mut wrong = Vec::new();
    for (name, agents, tokens, expected, asks) in cases {
        let mut snapshot = minimal_sidebar_snapshot();
        snapshot.workspaces = vec![waiting_workspace("ws_1", "here", tokens)];
        snapshot.agents = agents
            .iter()
            .map(|(pane, parent, status)| crate::protocol::ClientShellAgent {
                pane_id: (*pane).into(),
                workspace_id: "ws_1".into(),
                tab_id: "tab".into(),
                name: None,
                display_agent: None,
                agent: Some("pi".into()),
                title: None,
                terminal_title: None,
                terminal_title_stripped: None,
                agent_status: *status,
                state_change_seq: 1,
                state_labels: Vec::new(),
                tokens: parent
                    .iter()
                    .map(|parent| ("parent_pane".to_owned(), (*parent).to_owned()))
                    .collect(),
                focused: false,
            })
            .collect();
        super::super::endpoint_agent_state::project_aggregate_status(&mut snapshot);
        let workspace = &snapshot.workspaces[0];
        let status = workspace.agent_status;
        let mark = workspace_indicator(&snapshot, workspace, status, style, &palette).0;
        let expected_mark = if *asks {
            "?"
        } else {
            status_icon(*expected, style)
        };
        if (status, mark) != (*expected, expected_mark) {
            wrong.push(format!(
                "{name}: {status:?} {mark}, not {expected:?} {expected_mark}"
            ));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A finished session that only has to be closed is listed with what waits on
/// the user, under everything that needs an answer on any machine.
#[test]
fn sessions_to_close_come_after_what_needs_an_answer() {
    use crate::client::endpoint::{ClientEndpointId, ClientEndpointStatus, SavedSshEndpoint};
    const TO_CLOSE: &[(&str, &str)] = &[("waiting", "close"), ("waiting_why", "reply close")];

    let mut local = minimal_sidebar_snapshot();
    local.workspaces.extend([
        waiting_workspace("ws_2", "finished", TO_CLOSE),
        waiting_workspace("ws_3", "here", WAITS_ON_ME),
    ]);
    let mut state = minimal_client_shell_state();
    state.set_snapshot(Box::new(local.clone()));
    let lines = compose_minimal_sidebar_lines_from(&mut state, 106, 40);
    let header = row_containing(&lines, "waiting on you (2)");
    let finished = row_containing(&lines, "■ finished");
    assert_eq!(row_containing(&lines, "? here"), header + 1);
    assert!(finished > header + 1, "{lines:#?}");

    let profile = SavedSshEndpoint::new("ssh-joel", "ssh-joel", "main").expect("profile");
    let remote_id = ClientEndpointId::Ssh(profile.id.clone());
    let mut state = minimal_client_shell_state();
    state.set_endpoint_catalog(&[profile]);
    state.set_endpoint_status(&remote_id, ClientEndpointStatus::Online);
    let mut remote = minimal_sidebar_snapshot();
    remote.boot_id = "boot-remote".into();
    remote
        .workspaces
        .push(waiting_workspace("ws_2", "far", WAITS_ON_ME));
    state.set_endpoint_snapshot(&remote_id, Box::new(remote));
    state.set_snapshot(Box::new(local));
    let lines = compose_minimal_sidebar_lines_from(&mut state, 106, 40);
    row_containing(&lines, "waiting on you (3)");
    assert!(
        row_containing(&lines, "? far") < row_containing(&lines, "■ finished"),
        "{lines:#?}"
    );
}

/// Every machine has a workspace of its own open, but only the one on screen
/// says why it waits. While the user walks the list, it is the row he is on.
#[test]
fn only_the_selected_workspace_says_why() {
    use crate::client::endpoint::{ClientEndpointId, ClientEndpointStatus, SavedSshEndpoint};

    let profile = SavedSshEndpoint::new("ssh-joel", "ssh-joel", "main").expect("profile");
    let remote_id = ClientEndpointId::Ssh(profile.id.clone());
    let mut state = minimal_client_shell_state();
    state.set_endpoint_catalog(&[profile]);
    state.set_endpoint_status(&remote_id, ClientEndpointStatus::Online);
    let mut remote = minimal_sidebar_snapshot();
    remote.boot_id = "boot-remote".into();
    remote.workspaces.push(waiting_workspace(
        "ws_2",
        "far",
        &[("waiting", "me"), ("waiting_why", "far reason")],
    ));
    focus(&mut remote, "ws_2");
    state.set_endpoint_snapshot(&remote_id, Box::new(remote));
    let mut local = minimal_sidebar_snapshot();
    local.workspaces.push(waiting_workspace(
        "ws_9",
        "here",
        &[("waiting", "me"), ("waiting_why", "here reason")],
    ));
    focus(&mut local, "ws_9");
    state.set_snapshot(Box::new(local));

    let lines = compose_minimal_sidebar_lines_from(&mut state, 106, 40);
    let here = row_containing(&lines, "? here");
    assert!(lines[here + 1].contains("here reason"), "{lines:#?}");
    assert_eq!(row_containing(&lines, "? far"), here + 2, "{lines:#?}");
    assert!(!lines.iter().any(|line| line.contains("far reason")));

    state.mode = super::super::ClientShellMode::Navigate;
    state.navigate_workspace_id = state.navigation_target(&remote_id, "ws_2");
    let lines = compose_minimal_sidebar_lines_from(&mut state, 106, 40);
    let far = row_containing(&lines, "? far");
    assert!(lines[far + 1].contains("far reason"), "{lines:#?}");
    assert!(!lines.iter().any(|line| line.contains("here reason")));
}
